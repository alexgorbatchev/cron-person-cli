use super::*;

fn poison<T>(mutex: &Mutex<T>) {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = mutex.lock().unwrap();
        panic!("owned failure injection while holding diagnostic state");
    }));
    assert!(result.is_err());
    assert!(mutex.is_poisoned());
}

#[test]
fn diagnostic_capture_recovers_poisoned_state_and_resets_each_request() {
    let requested: Uri = "https://[::1]/asset".parse().unwrap();
    let proxy: Uri = "http://localhost:8080".parse().unwrap();
    let trace = Trace::new(ConnectionContext::new(&requested));
    poison(&trace.0);
    assert_eq!(trace.context().requested.to_string(), "[::1]:443");
    let mut context = trace.context();
    context.peer = Some("127.0.0.1:8080".parse().unwrap());
    trace.update_context(&context);
    trace.record(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
    assert!(trace.header_failure().is_none());
    assert!(trace.chunk_failure().is_none());
    trace.writing();
    trace.writing();
    assert_eq!(trace.ended_header_failure().as_bytes(), b"EOF");
    trace.record(b"HTTP/1.1 200 OK\r\nX-Test:");
    assert_eq!(trace.ended_header_failure().as_bytes(), b"unexpected EOF");
    trace.writing();
    trace.record(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nZ\r\n");
    assert!(trace.chunk_failure().is_some());
    trace.record(&vec![b'x'; 10 * 1024 * 1024]);
    assert!(
        trace.chunk_failure().is_none(),
        "truncated evidence must not invent a chunk error"
    );
    trace.writing();
    trace.record(b"HTTP/1.1 nope\r\n");
    assert!(trace.header_failure().is_some());
    assert_eq!(trace.tls_epoch(), 1);
    assert_eq!(trace.tls_epoch(), 2);
    trace.retarget(&requested, &proxy);
    let recovered = trace.context();
    assert_eq!(recovered.peer, context.peer);
    assert_eq!(recovered.proxy.unwrap().to_string(), "localhost:8080");
    assert_eq!(recovered.requested.to_string(), "[::1]:443");
}

#[test]
fn cancelled_request_uses_latest_actual_attempt_even_after_state_poisoning() {
    let requested: Uri = "https://example.test/asset".parse().unwrap();
    let proxy = Proxy::parse("http://127.0.0.1:8080").unwrap();
    let mut context = ConnectionContext::new(&proxy.uri);
    context.peer = Some("127.0.0.1:8080".parse().unwrap());
    context.local = Some("127.0.0.1:23456".parse().unwrap());
    let slot = Arc::new(Mutex::new(Some(Trace::new(context))));
    poison(&slot);
    let attempts = Arc::new(Mutex::new(vec![slot, Arc::new(Mutex::new(None))]));
    poison(&attempts);
    let actual = pending_context(&attempts, &requested, Some(&proxy));
    assert_eq!(actual.requested.to_string(), "example.test:443");
    assert_eq!(actual.proxy.unwrap().to_string(), "127.0.0.1:8080");
    assert_eq!(actual.local.unwrap().port(), 23456);
    let empty = Arc::new(Mutex::new(Vec::new()));
    let actual = pending_context(&empty, &requested, None);
    assert!(actual.peer.is_none());
    assert_eq!(actual.requested.to_string(), "example.test:443");
}

#[test]
fn typed_causes_survive_wrapping_and_proxy_retargeting() {
    let requested: Uri = "https://example.test/asset".parse().unwrap();
    let proxy: Uri = "http://[::1]:8080".parse().unwrap();
    let context = ConnectionContext::new(&requested);
    let cause = EvidenceError {
        diagnostic: "actual wire evidence".into(),
        source: io::Error::other("parser cause").into(),
    };
    assert_eq!(cause.to_string(), "actual wire evidence");
    let error = Failure::at(Phase::Headers, &context, io::Error::other(cause));
    assert_eq!(error.diagnostic().as_bytes(), b"actual wire evidence");
    assert!(std::error::Error::source(&error).is_some());
    let error = retarget_error(Box::new(error), &requested, &proxy);
    let context = source_context(&*error).unwrap();
    assert_eq!(context.proxy.unwrap().to_string(), "[::1]:8080");
    let socks = Failure::at(
        Phase::Socks,
        &ConnectionContext::new(&requested),
        io::Error::other("denied"),
    );
    assert_eq!(
        socks.diagnostic().as_bytes(),
        b"socks connect tcp example.test:443->example.test:443: denied"
    );
}

#[test]
fn elapsed_deadlines_preserve_their_real_cause() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    runtime.block_on(async {
        let elapsed = tokio::time::timeout(Duration::ZERO, std::future::pending::<()>())
            .await
            .unwrap_err();
        let deadline = Deadline { elapsed };
        assert_eq!(deadline.to_string(), "i/o timeout");
        assert!(std::error::Error::source(&deadline).is_some());
        assert_eq!(
            Failure::new(Phase::Headers, deadline)
                .diagnostic()
                .as_bytes(),
            b"i/o timeout"
        );
        let expired = Expired {
            deadline: Instant::now(),
            observed: Instant::now(),
        };
        assert!(expired.to_string().starts_with("deadline "));
        assert_eq!(
            Failure::new(Phase::TlsTimeout, expired).to_string(),
            "net/http: TLS handshake timeout"
        );
    });
}

#[test]
fn connectors_are_ready_without_dialing_and_stream_errors_keep_socket_context() {
    let uri: Uri = "http://example.test/".parse().unwrap();
    let mut cx = Context::from_waker(std::task::Waker::noop());
    let mut dial = Dialer {
        address: None,
        captured: Arc::new(Mutex::new(None)),
    };
    assert!(matches!(dial.poll_ready(&mut cx), Poll::Ready(Ok(()))));
    let mut proxy = ProxyDialer::new(dial.clone(), uri.clone(), uri.clone());
    assert!(matches!(proxy.poll_ready(&mut cx), Poll::Ready(Ok(()))));
    let mut route = Route {
        direct: dial,
        proxies: Arc::new(ProxyConfig::default()),
    };
    assert!(matches!(route.poll_ready(&mut cx), Poll::Ready(Ok(()))));
    let mut observed = ObservedConnector(route);
    assert!(matches!(observed.poll_ready(&mut cx), Poll::Ready(Ok(()))));
    let trace = Trace::new(ConnectionContext::new(&uri));
    poison(&trace.0);
    let (client, _server) = tokio::io::duplex(128);
    let mut stream = Stream::wrap(TokioIo::new(client), false, trace, Capture::Http);
    let error = stream.io_failure(Phase::Read, io::Error::other("read failed"));
    assert!(has_socket_cause(&error));
    assert!(source_context(&error).is_some());
    assert_eq!(
        stream.io_failure(Phase::Read, error).to_string(),
        "read failed"
    );
    assert!(matches!(
        HyperWrite::poll_write(Pin::new(&mut stream), &mut cx, b"GET / HTTP/1.1\r\n\r\n"),
        Poll::Ready(Ok(18))
    ));
    assert!(matches!(
        HyperWrite::poll_flush(Pin::new(&mut stream), &mut cx),
        Poll::Ready(Ok(()))
    ));
    assert!(matches!(
        HyperWrite::poll_shutdown(Pin::new(&mut stream), &mut cx),
        Poll::Ready(Ok(()))
    ));
}
