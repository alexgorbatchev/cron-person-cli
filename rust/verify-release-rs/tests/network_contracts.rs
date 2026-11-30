//! Source-derived network contracts, separate from every retained oracle corpus.
//! These tests use owned loopback sockets and explicit proxy configuration.
use cron_person_verify_release::{
    compat,
    transport::{Client, Failure, Phase},
};
use std::error::Error;
use std::io::{self, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

struct Server {
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    task: Option<JoinHandle<io::Result<()>>>,
}
impl Server {
    fn new(handler: impl FnOnce(TcpStream) -> io::Result<()> + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("owned listener");
        let address = listener.local_addr().expect("listener address");
        listener
            .set_nonblocking(true)
            .expect("nonblocking listener");
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = stop.clone();
        let task = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match listener.accept() {
                    Ok((socket, _)) => {
                        socket.set_nonblocking(false)?;
                        socket.set_read_timeout(Some(Duration::from_secs(2)))?;
                        socket.set_write_timeout(Some(Duration::from_secs(2)))?;
                        return handler(socket);
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        if stopping.load(Ordering::Acquire) {
                            return Ok(());
                        }
                        if Instant::now() >= deadline {
                            return Err(io::Error::new(
                                io::ErrorKind::TimedOut,
                                "fixture was never used",
                            ));
                        }
                        thread::sleep(Duration::from_millis(2));
                    }
                    Err(error) => return Err(error),
                }
            }
        });
        Self {
            address,
            stop,
            task: Some(task),
        }
    }
    fn url(&self) -> String {
        format!("http://{}", self.address)
    }
    fn finish(mut self) {
        self.task
            .take()
            .expect("fixture task")
            .join()
            .expect("fixture thread panicked")
            .expect("fixture I/O");
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(task) = self.task.take() {
            let result = task.join();
            if !thread::panicking() {
                result
                    .expect("fixture cleanup panicked")
                    .expect("fixture cleanup I/O");
            }
        }
    }
}
fn request(socket: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while !bytes.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        socket.read_exact(&mut byte)?;
        bytes.push(byte[0]);
        if bytes.len() > 16384 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "fixture request too large",
            ));
        }
    }
    Ok(bytes)
}
fn raw(bytes: Vec<u8>) -> Server {
    Server::new(move |mut socket| {
        request(&mut socket)?;
        socket.write_all(&bytes)?;
        socket.shutdown(Shutdown::Write)
    })
}
fn error(result: Result<cron_person_verify_release::transport::Response, Failure>) -> Failure {
    match result {
        Err(error) => error,
        Ok(_) => panic!("expected transport failure"),
    }
}
fn get(
    client: &Client,
    url: &str,
) -> Result<cron_person_verify_release::transport::Response, Failure> {
    client.get(url, None, None, client.timeout)
}

fn closed_port() -> (SocketAddr, TcpStream, TcpStream) {
    // Keep an established connection alive after closing its listener, as in
    // Go's TestDialClosedPortFailFast. A bound-only socket can swallow SYNs.
    let listener = TcpListener::bind("127.0.0.1:0").expect("owned listener");
    let address = listener.local_addr().expect("listener address");
    let outgoing = TcpStream::connect_timeout(&address, Duration::from_secs(1))
        .expect("reserve connected port");
    let (incoming, _) = listener.accept().expect("owned connection");
    drop(listener);
    (address, outgoing, incoming)
}

fn connect_syscall() -> &'static str {
    if cfg!(windows) {
        "connectex"
    } else {
        "connect"
    }
}
fn find<'a>(cause: &'a (dyn Error + 'static), phase: fn(&Phase) -> bool) -> Option<&'a Failure> {
    if let Some(failure) = cause.downcast_ref::<Failure>()
        && phase(&failure.phase)
    {
        return Some(failure);
    }
    if let Some(error) = cause.downcast_ref::<io::Error>()
        && let Some(inner) = error.get_ref()
    {
        return find(inner, phase);
    }
    cause.source().and_then(|source| find(source, phase))
}

#[test]
fn tls_handshake_deadline_keeps_the_actual_timer_and_connection() {
    let server = Server::new(|mut socket| {
        socket.set_read_timeout(Some(Duration::from_secs(12)))?;
        let mut header = [0; 5];
        socket.read_exact(&mut header)?;
        assert_eq!(header[0], 22, "actual TLS handshake record");
        let length = usize::from(u16::from_be_bytes([header[3], header[4]]));
        let mut hello = vec![0; length];
        socket.read_exact(&mut hello)?;
        assert_eq!(hello.first(), Some(&1), "actual ClientHello");
        let mut remaining = Vec::new();
        socket.take(65536).read_to_end(&mut remaining)?;
        Ok(())
    });
    let client = Client::fixture(None, Duration::from_secs(12)).expect("client");
    let failure = error(get(&client, &server.url().replace("http://", "https://")));
    assert_eq!(
        failure.diagnostic().as_bytes(),
        b"net/http: TLS handshake timeout"
    );
    let tls =
        find(&failure, |phase| matches!(phase, Phase::TlsTimeout)).expect("TLS timeout cause");
    let context = tls.connection.as_ref().expect("typed connection context");
    assert_eq!(context.peer, Some(server.address));
    assert_eq!(context.requested.port, server.address.port());
    assert!(tls.source().is_some(), "timer evidence is retained");
    server.finish();
}

#[test]
fn malformed_response_errors_use_actual_bytes_and_keep_parser_causes() {
    for (response, diagnostic) in [
        (
            b"THIS IS NOT HTTP\r\n\r\n".as_slice(),
            "malformed HTTP status code \"IS\"",
        ),
        (b"garbage\r\n\r\n", "malformed HTTP response \"garbage\""),
        (
            b"HTTX/1.1 200 OK\r\n\r\n",
            "malformed HTTP version \"HTTX/1.1\"",
        ),
        (
            b"HTTP/1.1 200 OK\r\nbroken\r\n\r\n",
            "malformed MIME header: missing colon: \"broken\"",
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\nx",
            "http: message cannot contain multiple Content-Length headers; got [\"1\" \"2\"]",
        ),
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: -1\r\n\r\n",
            "bad Content-Length \"-1\"",
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: identity\r\n\r\n",
            "unsupported transfer encoding: \"identity\"",
        ),
    ] {
        let server = raw(response.to_vec());
        let client = Client::fixture(None, Duration::from_secs(1)).expect("client");
        let failure = error(get(&client, &server.url()));
        assert_eq!(
            failure.diagnostic().as_bytes(),
            format!("net/http: HTTP/1.x transport connection broken: {diagnostic}").as_bytes()
        );
        if diagnostic.starts_with("malformed HTTP") {
            assert!(
                failure.source().and_then(|cause| cause.source()).is_some(),
                "maintained parser cause retained"
            );
        }
        let context = failure
            .connection
            .as_ref()
            .expect("header connection context");
        assert_eq!(context.peer, Some(server.address));
        assert!(context.local.expect("local address").ip().is_loopback());
        assert_eq!(context.requested.port, server.address.port());
        server.finish();
    }
}

#[test]
fn partial_bodies_survive_fixed_and_chunked_errors() {
    for (response, expected) in [
        (
            b"HTTP/1.1 200 OK\r\nContent-Length: 99\r\n\r\npartial".as_slice(),
            "unexpected EOF",
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n9\r\npartial",
            "unexpected EOF",
        ),
        (
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nz\r\n",
            "invalid byte in chunk length",
        ),
    ] {
        let server = raw(response.to_vec());
        let client = Client::fixture(None, Duration::from_secs(1)).expect("client");
        let mut response = get(&client, &server.url()).expect("response headers");
        let mut bytes = Vec::new();
        let failure = response
            .read_to_end(&mut bytes)
            .expect_err("body framing error");
        assert_eq!(compat::io_text(&failure).as_bytes(), expected.as_bytes());
        if expected == "unexpected EOF" {
            assert_eq!(bytes, b"partial");
        }
        assert!(find(&failure, |phase| matches!(phase, Phase::Body)).is_some());
        server.finish();
    }
}

#[test]
fn gzip_checksum_errors_preserve_decompressed_prefix() {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(b"payload").expect("gzip fixture");
    let mut encoded = encoder.finish().expect("gzip fixture finish");
    let crc = encoded.len() - 8;
    encoded[crc] ^= 1;
    let mut wire = format!(
        "HTTP/1.1 200 OK\r\nContent-Encoding: gzip\r\nContent-Length: {}\r\n\r\n",
        encoded.len()
    )
    .into_bytes();
    wire.extend_from_slice(&encoded);
    let server = raw(wire);
    let client = Client::fixture(None, Duration::from_secs(1)).expect("client");
    let mut response = get(&client, &server.url()).expect("headers");
    assert!(response.headers().get("Content-Encoding").is_none());
    let mut body = Vec::new();
    let failure = response.read_to_end(&mut body).expect_err("gzip CRC");
    assert_eq!(body, b"payload");
    assert_eq!(
        compat::io_text(&failure).as_bytes(),
        b"gzip: invalid checksum"
    );
    assert!(find(&failure, |phase| matches!(phase, Phase::Gzip)).is_some());
    server.finish();
}

#[test]
fn folded_headers_use_the_maintained_parser() {
    let server =
        raw(b"HTTP/1.1 200 OK\r\nX-Note: one\r\n two\r\nContent-Length: 1\r\n\r\nx".to_vec());
    let client = Client::fixture(None, Duration::from_secs(1)).expect("client");
    let mut response = get(&client, &server.url()).expect("folded header accepted by Go");
    assert_eq!(response.headers()["X-Note"].as_bytes(), b"one two");
    let mut bytes = Vec::new();
    response.read_to_end(&mut bytes).expect("body");
    assert_eq!(bytes, b"x");
    server.finish();
}

#[test]
fn pooled_requests_replace_wire_evidence() {
    let server = Server::new(|mut socket| {
        request(&mut socket)?;
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\nx")?;
        request(&mut socket)?;
        socket.write_all(b"BROKEN\r\n\r\n")?;
        socket.shutdown(Shutdown::Write)
    });
    let client = Client::fixture(None, Duration::from_secs(1)).expect("client");
    let mut response = get(&client, &server.url()).expect("first response");
    let mut body = Vec::new();
    response.read_to_end(&mut body).expect("first body");
    drop(response);
    let failure = error(get(&client, &server.url()));
    assert_eq!(
        failure.diagnostic().as_bytes(),
        b"net/http: HTTP/1.x transport connection broken: malformed HTTP response \"BROKEN\""
    );
    server.finish();
}

#[test]
fn client_deadline_keeps_pending_tls_connection_context() {
    let server = Server::new(|mut socket| {
        let mut record = [0; 5];
        socket.read_exact(&mut record)?;
        assert_eq!(record[0], 22, "actual TLS handshake");
        let mut rest = Vec::new();
        socket.take(65536).read_to_end(&mut rest)?;
        Ok(())
    });
    let client = Client::fixture(None, Duration::from_millis(150)).expect("client");
    let failure = error(get(&client, &server.url().replace("http://", "https://")));
    assert!(matches!(failure.phase, Phase::HeaderTimeout));
    let context = failure.connection.as_ref().expect("pending TLS context");
    assert_eq!(context.peer, Some(server.address));
    assert!(context.local.is_some());
    assert_eq!(context.resolved, [server.address]);
    assert_eq!(context.attempted, [server.address]);
    assert_eq!(context.requested.port, server.address.port());
    assert!(context.proxy.is_none());
    server.finish();
}

#[cfg(feature = "characterization")]
#[test]
fn client_deadline_keeps_pending_proxy_tunnel_context() {
    let server = Server::new(|mut socket| {
        assert!(request(&mut socket)?.starts_with(b"CONNECT api.verifier.test:443 "));
        let mut rest = Vec::new();
        socket.take(65536).read_to_end(&mut rest)?;
        Ok(())
    });
    let client =
        Client::fixture_with_proxy(None, Duration::from_millis(150), "", &server.url(), "")
            .expect("client");
    let failure = error(get(&client, "https://api.verifier.test/"));
    assert!(matches!(failure.phase, Phase::HeaderTimeout));
    let context = failure
        .connection
        .as_ref()
        .expect("pending CONNECT context");
    assert_eq!(context.peer, Some(server.address));
    assert!(context.local.is_some());
    assert_eq!(context.requested.host, "api.verifier.test");
    assert_eq!(context.requested.port, 443);
    assert_eq!(
        context.proxy.as_ref().expect("proxy").port,
        server.address.port()
    );
    assert_eq!(context.attempted, [server.address]);
    server.finish();
}

#[cfg(feature = "characterization")]
#[test]
fn connect_authority_includes_default_port_and_preserves_explicit_ipv6_ports() {
    for (url, authority) in [
        ("https://api.verifier.test/", "api.verifier.test:443"),
        ("https://api.verifier.test:9443/", "api.verifier.test:9443"),
        ("https://[2001:db8::1]/", "[2001:db8::1]:443"),
        ("https://[2001:db8::1]:9443/", "[2001:db8::1]:9443"),
    ] {
        let server = Server::new(move |mut socket| {
            let bytes = request(&mut socket)?;
            assert!(bytes.starts_with(format!("CONNECT {authority} HTTP/1.1\r\n").as_bytes()));
            let expected = format!("host: {authority}");
            assert!(
                bytes
                    .split(|b| *b == b'\n')
                    .any(|line| line.eq_ignore_ascii_case(format!("{expected}\r").as_bytes()))
            );
            socket.write_all(
                b"HTTP/1.1 407 Access denied\r\nX-Key : value\r\nContent-Length: 0\r\n\r\n",
            )?;
            socket.shutdown(Shutdown::Write)
        });
        let client =
            Client::fixture_with_proxy(None, Duration::from_secs(1), "", &server.url(), "")
                .expect("client");
        assert_eq!(
            error(get(&client, url)).diagnostic().as_bytes(),
            b"Access denied"
        );
        server.finish();
    }
}

#[test]
fn response_header_name_accepts_go_trailing_whitespace() {
    let server = raw(b"HTTP/1.1 200 OK\r\nX-Key : value\r\nContent-Length: 1\r\n\r\nx".to_vec());
    let client = Client::fixture(None, Duration::from_secs(1)).expect("client");
    let mut response = get(&client, &server.url()).expect("Go-compatible response headers");
    let mut body = Vec::new();
    response.read_to_end(&mut body).expect("response body");
    assert_eq!(body, b"x");
    server.finish();
}

#[test]
fn client_deadline_distinguishes_headers_and_partial_body() {
    for body_started in [false, true] {
        let server = Server::new(move |mut socket| {
            request(&mut socket)?;
            if body_started {
                socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 20\r\n\r\npartial")?;
            }
            thread::sleep(Duration::from_millis(350));
            Ok(())
        });
        let client = Client::fixture(None, Duration::from_millis(80)).expect("client");
        if body_started {
            let mut response = get(&client, &server.url()).expect("headers before deadline");
            let mut bytes = Vec::new();
            let failure = response.read_to_end(&mut bytes).expect_err("body deadline");
            assert_eq!(bytes, b"partial");
            assert_eq!(compat::io_text(&failure).as_bytes(),b"context deadline exceeded (Client.Timeout or context cancellation while reading body)");
        } else {
            let failure = error(get(&client, &server.url()));
            assert!(matches!(failure.phase, Phase::HeaderTimeout));
            assert_eq!(
                failure.diagnostic().as_bytes(),
                b"context deadline exceeded (Client.Timeout exceeded while awaiting headers)"
            );
        }
        server.finish();
    }
}

#[test]
fn http_response_on_tls_socket_is_not_a_generic_tls_error() {
    let server = Server::new(|mut socket| {
        let mut hello = [0u8; 1024];
        let count = socket.read(&mut hello)?;
        assert!(count > 0 && hello[0] == 22, "TLS ClientHello");
        socket.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n")?;
        socket.shutdown(Shutdown::Write)
    });
    let client = Client::fixture(None, Duration::from_secs(1)).expect("client");
    let failure = error(get(&client, &server.url().replace("http://", "https://")));
    assert_eq!(
        failure.diagnostic().as_bytes(),
        b"http: server gave HTTP response to HTTPS client"
    );
    server.finish();
}

#[test]
fn refused_connection_keeps_requested_resolved_attempted_and_os_cause() {
    let (address, _outgoing, _incoming) = closed_port();
    let client = Client::fixture(None, Duration::from_secs(1)).expect("client");
    let failure = error(get(&client, &format!("http://{address}")));
    let dial =
        find(&failure, |phase| matches!(phase, Phase::Connect(_))).expect("typed dial failure");
    let context = dial.connection.as_ref().expect("dial context");
    assert_eq!(context.resolved, [address]);
    assert_eq!(context.attempted, [address]);
    assert_eq!(context.requested.host, "127.0.0.1");
    let syscall =
        find(dial, |phase| matches!(phase, Phase::Syscall(_))).expect("typed socket operation");
    assert!(matches!(syscall.phase, Phase::Syscall(name) if name == connect_syscall()));
    let os_error = syscall
        .source()
        .unwrap()
        .downcast_ref::<io::Error>()
        .unwrap();
    assert!(os_error.raw_os_error().is_some());
    assert_eq!(
        failure.diagnostic().as_bytes(),
        format!(
            "dial tcp {address}: {}: {}",
            connect_syscall(),
            compat::io_text(os_error)
        )
        .as_bytes()
    );
}

#[cfg(feature = "characterization")]
#[test]
fn socks_negotiation_preserves_actual_proxy_peer_and_raw_credentials() {
    for (reply, expected) in [
        (vec![], "EOF"),
        (vec![5], "unexpected EOF"),
        (vec![4, 0], "unexpected protocol version 4"),
        (vec![5, 255], "no acceptable authentication methods"),
    ] {
        let server = Server::new(move |mut socket| {
            let mut greeting = [0; 4];
            socket.read_exact(&mut greeting)?;
            assert_eq!(greeting, [5, 2, 0, 2]);
            socket.write_all(&reply)?;
            socket.shutdown(Shutdown::Write)
        });
        let proxy = format!("socks5://u%ff:p%ff@{}", server.address);
        let client = Client::fixture_with_proxy(None, Duration::from_secs(1), &proxy, "", "")
            .expect("client");
        let failure = error(get(&client, "http://api.verifier.test/"));
        assert_eq!(
            failure.diagnostic().as_bytes(),
            format!(
                "socks connect tcp {}->api.verifier.test:80: {expected}",
                server.address
            )
            .as_bytes()
        );
        let socks = find(&failure, |phase| matches!(phase, Phase::Socks)).expect("SOCKS phase");
        let context = socks.connection.as_ref().unwrap();
        assert_eq!(context.peer, Some(server.address));
        assert_eq!(context.proxy.as_ref().unwrap().port, server.address.port());
        server.finish();
    }
    let server = Server::new(|mut socket| {
        let mut greeting = [0; 4];
        socket.read_exact(&mut greeting)?;
        socket.write_all(&[5, 2])?;
        let mut auth = [0; 7];
        socket.read_exact(&mut auth)?;
        assert_eq!(auth, [1, 2, b'u', 255, 2, b'p', 255]);
        socket.write_all(&[1, 1])?;
        socket.shutdown(Shutdown::Write)
    });
    let client = Client::fixture_with_proxy(
        None,
        Duration::from_secs(1),
        &format!("socks5h://u%ff:p%ff@{}", server.address),
        "",
        "",
    )
    .unwrap();
    assert_eq!(
        error(get(&client, "http://api.verifier.test/"))
            .diagnostic()
            .as_bytes(),
        format!(
            "socks connect tcp {}->api.verifier.test:80: username/password authentication failed",
            server.address
        )
        .as_bytes()
    );
    server.finish();
}

#[cfg(feature = "characterization")]
#[test]
fn connect_error_does_not_receive_a_proxy_dial_wrapper() {
    for (wire, expected) in [
        (
            b"HTTP/1.1 407 raw-\xff\r\n\r\n".as_slice(),
            b"raw-\xff".as_slice(),
        ),
        (b"HTTP/1.1 407\r\n\r\n", b"unknown status code"),
        (
            b"THIS IS NOT HTTP\r\n\r\n",
            b"malformed HTTP status code \"IS\"",
        ),
    ] {
        let wire = wire.to_vec();
        let server = Server::new(move |mut socket| {
            let bytes = request(&mut socket)?;
            assert!(bytes.starts_with(b"CONNECT api.verifier.test:443 HTTP/1.1\r\n"));
            socket.write_all(&wire)?;
            socket.shutdown(Shutdown::Write)
        });
        let client =
            Client::fixture_with_proxy(None, Duration::from_secs(1), "", &server.url(), "")
                .unwrap();
        let failure = error(get(&client, "https://api.verifier.test/"));
        assert_eq!(failure.diagnostic().as_bytes(), expected);
        assert!(find(&failure, |phase| matches!(phase, Phase::ConnectTunnel)).is_some());
        server.finish();
    }
}

#[cfg(feature = "characterization")]
#[test]
fn only_proxy_tcp_dial_receives_proxyconnect_wrapper() {
    let (address, _outgoing, _incoming) = closed_port();
    for scheme in ["http", "socks5", "socks5h"] {
        let client = Client::fixture_with_proxy(
            None,
            Duration::from_secs(1),
            &format!("{scheme}://{address}"),
            "",
            "",
        )
        .unwrap();
        let failure = error(get(&client, "http://api.verifier.test/"));
        assert!(
            failure.diagnostic().as_bytes().starts_with(
                format!(
                    "proxyconnect tcp: dial tcp {address}: {}: ",
                    connect_syscall()
                )
                .as_bytes()
            )
        );
        let proxy =
            find(&failure, |phase| matches!(phase, Phase::ProxyConnect)).expect("proxy dial phase");
        let context = proxy.connection.as_ref().unwrap();
        assert_eq!(context.requested.host, "api.verifier.test");
        assert_eq!(context.proxy.as_ref().unwrap().port, address.port());
    }
}
