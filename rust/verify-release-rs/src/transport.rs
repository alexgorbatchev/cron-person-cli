//! Blocking adapter over maintained HTTP/TLS implementations. Keep raw URI paths
//! and header bytes: URL normalization and header-to-str conversions change Go inputs.
use crate::compat::Diagnostic;
use crate::proxy::{Config as ProxyConfig, Proxy};
use bytes::Bytes;
use http::{HeaderMap, HeaderValue, Request, StatusCode, Uri};
use http_body_util::{BodyExt, Empty};
use hyper::body::Incoming;
use hyper::rt::{Read as HyperRead, ReadBuf, ReadBufCursor, Write as HyperWrite};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::Client as HyperClient;
use hyper_util::client::legacy::connect::{
    Connected, Connection, capture_connection,
    dns::{GaiResolver, Name},
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use std::future::Future;
use std::io::{self, Read};
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::runtime::Runtime;
use tokio::time::Instant;
use tower_service::Service;

type BoxError = Box<dyn std::error::Error + Send + Sync>;
type BoxFuture<T> = Pin<Box<dyn Future<Output = Result<T, BoxError>> + Send>>;
type CaptureSlot = Arc<Mutex<Option<Trace>>>;
type RequestAttempts = Arc<Mutex<Vec<CaptureSlot>>>;
tokio::task_local! {
    // The connector captures this before Hyper can move a losing pool dial to
    // its executor. Concurrent requests therefore keep separate attempt slots.
    static REQUEST_ATTEMPTS: RequestAttempts;
}

/// Stages retain their actual causes until the Go diagnostic boundary.
#[derive(Clone, Debug)]
pub enum Phase {
    Request,
    Syscall(&'static str),
    Connect(SocketAddr),
    ConnectTimeout(SocketAddr),
    Resolve(String),
    Tls,
    TlsTimeout,
    Read,
    Write,
    Socks,
    ProxyConnect,
    ConnectTunnel,
    Headers,
    HeaderTimeout,
    Body,
    BodyTimeout,
    Gzip,
    Proxy,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
}
impl Endpoint {
    fn uri(uri: &Uri) -> Self {
        Self {
            host: uri
                .host()
                .unwrap_or_default()
                .trim_matches(['[', ']'])
                .into(),
            port: uri
                .port_u16()
                .unwrap_or(if uri.scheme_str() == Some("https") {
                    443
                } else {
                    80
                }),
        }
    }
}
impl std::fmt::Display for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}
#[derive(Clone, Debug)]
pub struct ConnectionContext {
    pub requested: Endpoint,
    pub proxy: Option<Endpoint>,
    pub resolved: Vec<SocketAddr>,
    pub attempted: Vec<SocketAddr>,
    pub peer: Option<SocketAddr>,
    pub local: Option<SocketAddr>,
}
impl ConnectionContext {
    fn new(uri: &Uri) -> Self {
        Self {
            requested: Endpoint::uri(uri),
            proxy: None,
            resolved: Vec::new(),
            attempted: Vec::new(),
            peer: None,
            local: None,
        }
    }
}
#[derive(Debug)]
pub struct Failure {
    pub phase: Phase,
    pub connection: Option<Box<ConnectionContext>>,
    source: BoxError,
}
impl Failure {
    fn new(phase: Phase, source: impl Into<BoxError>) -> Self {
        Self {
            phase,
            connection: None,
            source: source.into(),
        }
    }
    fn at(phase: Phase, context: &ConnectionContext, source: impl Into<BoxError>) -> Self {
        Self {
            phase,
            connection: Some(Box::new(context.clone())),
            source: source.into(),
        }
    }
    pub fn diagnostic(&self) -> Diagnostic {
        match self.phase {
            Phase::HeaderTimeout => return "context deadline exceeded (Client.Timeout exceeded while awaiting headers)".into(),
            Phase::BodyTimeout => return "context deadline exceeded (Client.Timeout or context cancellation while reading body)".into(),
            Phase::TlsTimeout => return "net/http: TLS handshake timeout".into(),
            _ => (),
        }
        let mut cause: &(dyn std::error::Error + 'static) = &*self.source;
        let mut nested = None;
        let mut raw_io = false;
        loop {
            if let Some(failure) = cause.downcast_ref::<Self>() {
                nested = Some(failure.diagnostic());
                break;
            }
            if let Some(evidence) = cause.downcast_ref::<EvidenceError>() {
                nested = Some(evidence.diagnostic.clone());
                break;
            }
            if let Some(diagnostic) = cause.downcast_ref::<Diagnostic>() {
                nested = Some(diagnostic.clone());
                break;
            }
            if let Some(error) = cause.downcast_ref::<crate::gzip_diagnostic::GzipError>()
                && let Some(diagnostic) = error.diagnostic()
            {
                nested = Some(diagnostic.to_string().into());
                break;
            }
            if cause.downcast_ref::<Deadline>().is_some() {
                nested = Some("i/o timeout".into());
                break;
            }
            if cause.downcast_ref::<Expired>().is_some() {
                nested = Some("i/o timeout".into());
                break;
            }
            if let Some(error) = cause.downcast_ref::<io::Error>() {
                if error.raw_os_error().is_some() {
                    raw_io = true;
                    nested = Some(crate::compat::io_text(error));
                    break;
                }
                if error.kind() == io::ErrorKind::UnexpectedEof {
                    nested = Some("unexpected EOF".into());
                    break;
                }
                // io::Error::source skips its own boxed payload. Inspect get_ref
                // so typed Failures/Diagnostics never disappear through that hop.
                if let Some(inner) = error.get_ref() {
                    cause = inner;
                    continue;
                }
            }
            if let Some(error) = cause.downcast_ref::<hyper::Error>()
                && error.is_incomplete_message()
            {
                nested = Some("unexpected EOF".into());
                break;
            }
            match cause.source() {
                Some(next) => cause = next,
                None => break,
            }
        }
        let mut text = nested.unwrap_or_else(|| cause.to_string().into());
        if raw_io && let Phase::Syscall(operation) = self.phase {
            text = text.context(format!("{operation}: "));
        }
        if let Some(c) = &self.connection {
            text = match &self.phase {
                Phase::Connect(peer) => {
                    if raw_io {
                        let syscall = if cfg!(windows) {
                            "connectex"
                        } else {
                            "connect"
                        };
                        text = text.context(format!("{syscall}: "));
                    }
                    text.context(format!("dial tcp {peer}: "))
                }
                Phase::ConnectTimeout(peer) => text.context(format!("dial tcp {peer}: ")),
                Phase::Resolve(host) => text.context(format!("dial tcp: lookup {host}: ")),
                Phase::ProxyConnect => text.context("proxyconnect tcp: "),
                Phase::Socks => text.context(format!(
                    "socks connect tcp {}->{}: ",
                    c.peer.map(|p| p.to_string()).unwrap_or_else(|| c
                        .proxy
                        .as_ref()
                        .unwrap_or(&c.requested)
                        .to_string()),
                    c.requested
                )),
                Phase::Read | Phase::Write => {
                    let op = if matches!(self.phase, Phase::Read) {
                        "read"
                    } else {
                        "write"
                    };
                    if raw_io {
                        let syscall = if cfg!(windows) {
                            if matches!(self.phase, Phase::Read) {
                                "wsarecv"
                            } else {
                                "wsasend"
                            }
                        } else {
                            op
                        };
                        text = text.context(format!("{syscall}: "));
                    }
                    match (c.local, c.peer) {
                        (Some(local), Some(peer)) => {
                            text.context(format!("{op} tcp {local}->{peer}: "))
                        }
                        _ => text,
                    }
                }
                _ => text,
            };
        }
        text
    }
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.diagnostic(), f)
    }
}
impl std::error::Error for Failure {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&*self.source)
    }
}

fn has_socket_cause(mut cause: &(dyn std::error::Error + 'static)) -> bool {
    loop {
        if let Some(failure) = cause.downcast_ref::<Failure>()
            && matches!(failure.phase, Phase::Read | Phase::Write)
        {
            return true;
        }
        if let Some(error) = cause.downcast_ref::<io::Error>()
            && let Some(inner) = error.get_ref()
        {
            cause = inner;
            continue;
        }
        match cause.source() {
            Some(source) => cause = source,
            None => return false,
        }
    }
}
fn source_context(mut cause: &(dyn std::error::Error + 'static)) -> Option<Box<ConnectionContext>> {
    loop {
        if let Some(failure) = cause.downcast_ref::<Failure>()
            && let Some(context) = &failure.connection
        {
            return Some(context.clone());
        }
        if let Some(error) = cause.downcast_ref::<io::Error>()
            && let Some(inner) = error.get_ref()
        {
            cause = inner;
            continue;
        }
        cause = cause.source()?;
    }
}
// An observed wire diagnostic keeps the maintained parser's original cause.
#[derive(Debug)]
struct EvidenceError {
    diagnostic: Diagnostic,
    source: BoxError,
}
impl std::fmt::Display for EvidenceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.diagnostic, f)
    }
}
impl std::error::Error for EvidenceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&*self.source)
    }
}
fn quoted_error(prefix: &str, bytes: &[u8]) -> Diagnostic {
    format!("{prefix} {}", crate::compat::quote(bytes)).into()
}
fn trim_ows(mut bytes: &[u8]) -> &[u8] {
    while bytes.first().is_some_and(|b| matches!(b, b' ' | b'\t')) {
        bytes = &bytes[1..];
    }
    while bytes.last().is_some_and(|b| matches!(b, b' ' | b'\t')) {
        bytes = &bytes[..bytes.len() - 1];
    }
    bytes
}
// Error order follows ReadResponse, ReadMIMEHeader, parseTransferEncoding and
// fixLength in Go 1.26. Incomplete lines remain the protocol reader's concern.
fn go_header_error(bytes: &[u8]) -> Option<Diagnostic> {
    let mut lines = bytes.split_inclusive(|b| *b == b'\n');
    let first = lines.next()?;
    if !first.ends_with(b"\n") {
        return None;
    }
    let first = &first[..first.len() - 1];
    let first = first.strip_suffix(b"\r").unwrap_or(first);
    let Some(space) = first.iter().position(|b| *b == b' ') else {
        return Some(quoted_error("malformed HTTP response", first));
    };
    let proto = &first[..space];
    let mut status = &first[space + 1..];
    while status.first() == Some(&b' ') {
        status = &status[1..];
    }
    let code = status.split(|b| *b == b' ').next().unwrap_or_default();
    if code.len() != 3
        || !(code.iter().all(u8::is_ascii_digit)
            || code[0] == b'+' && code[1..].iter().all(u8::is_ascii_digit))
    {
        return Some(quoted_error("malformed HTTP status code", code));
    }
    if proto.len() != 8
        || !proto.starts_with(b"HTTP/")
        || !proto[5].is_ascii_digit()
        || proto[6] != b'.'
        || !proto[7].is_ascii_digit()
    {
        return Some(quoted_error("malformed HTTP version", proto));
    }
    let mut headers: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut complete = false;
    for line in lines {
        if !line.ends_with(b"\n") {
            break;
        }
        let line = &line[..line.len() - 1];
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            complete = true;
            break;
        }
        if matches!(line[0], b' ' | b'\t') {
            let Some((_, value)) = headers.last_mut() else {
                return Some(quoted_error("malformed MIME header initial line:", line));
            };
            value.push(b' ');
            value.extend_from_slice(trim_ows(line));
            continue;
        }
        let Some(colon) = line.iter().position(|b| *b == b':') else {
            return Some(quoted_error("malformed MIME header: missing colon:", line));
        };
        let key = &line[..colon];
        let value = trim_ows(&line[colon + 1..]);
        if key.is_empty()
            || key
                .iter()
                .any(|b| !b.is_ascii_alphanumeric() && *b != 96 && !b"!#$%&'*+-.^_|~ ".contains(b))
            || value.iter().any(|b| (*b < 32 && *b != b'\t') || *b == 127)
        {
            return Some(quoted_error("malformed MIME header line:", line));
        }
        headers.push((key.to_ascii_lowercase(), value.to_vec()));
    }
    if !complete {
        return None;
    }
    let values = |name: &[u8]| {
        headers
            .iter()
            .filter(|(k, _)| k == name)
            .map(|(_, v)| v.as_slice())
            .collect::<Vec<_>>()
    };
    let encodings = values(b"transfer-encoding");
    if proto[5] >= b'1' && (proto[5] > b'1' || proto[7] >= b'1') && !encodings.is_empty() {
        if encodings.len() > 1 {
            let values = encodings
                .iter()
                .map(|v| crate::compat::quote(v))
                .collect::<Vec<_>>()
                .join(" ");
            return Some(format!("too many transfer encodings: [{values}]").into());
        }
        if !encodings[0].eq_ignore_ascii_case(b"chunked") {
            return Some(quoted_error("unsupported transfer encoding:", encodings[0]));
        }
    }
    let lengths = values(b"content-length");
    if lengths.windows(2).any(|p| p[0] != p[1]) {
        let values = lengths
            .iter()
            .map(|v| crate::compat::quote(v))
            .collect::<Vec<_>>()
            .join(" ");
        return Some(
            format!("http: message cannot contain multiple Content-Length headers; got [{values}]")
                .into(),
        );
    }
    if let Some(value) = lengths.first() {
        if value.is_empty() {
            return Some("invalid empty Content-Length \"\"".into());
        }
        if !value.iter().all(u8::is_ascii_digit)
            || std::str::from_utf8(value)
                .ok()
                .and_then(|s| s.parse::<i64>().ok())
                .is_none()
        {
            return Some(quoted_error("bad Content-Length", value));
        }
    }
    None
}
// Go's chunk reader has byte-specific errors hidden behind Hyper's public
// body error. This bounded scan is used only when the maintained reader fails.
fn go_chunk_error(bytes: &[u8]) -> Option<Diagnostic> {
    let end = bytes.windows(4).position(|b| b == b"\r\n\r\n")? + 4;
    let header = &bytes[..end];
    if !header.split(|b| *b == b'\n').any(|line| {
        line.iter().position(|b| *b == b':').is_some_and(|colon| {
            let (key, value) = (&line[..colon], &line[colon + 1..]);
            key.eq_ignore_ascii_case(b"transfer-encoding")
                && trim_ows(value.strip_suffix(b"\r").unwrap_or(value))
                    .eq_ignore_ascii_case(b"chunked")
        })
    }) {
        return None;
    }
    let mut body = &bytes[end..];
    loop {
        let Some(nl) = body.iter().position(|b| *b == b'\n') else {
            return Some("unexpected EOF".into());
        };
        let line = &body[..=nl];
        body = &body[nl + 1..];
        if line.len() > 4096 {
            return Some("header line too long".into());
        }
        match line.iter().position(|b| *b == b'\r') {
            None => return Some("chunked line ends with bare LF".into()),
            Some(cr) if cr != line.len() - 2 => return Some("invalid CR in chunked line".into()),
            _ => (),
        }
        let mut size = &line[..line.len() - 2];
        while size.last().is_some_and(|b| matches!(b, b' ' | b'\t')) {
            size = &size[..size.len() - 1];
        }
        let size = size.split(|b| *b == b';').next().unwrap_or_default();
        if size.is_empty() {
            return Some("empty hex number for chunk length".into());
        }
        for (index, byte) in size.iter().enumerate() {
            if !byte.is_ascii_hexdigit() {
                return Some("invalid byte in chunk length".into());
            }
            if index == 16 {
                return Some("http chunk length too large".into());
            }
        }
        let size = u64::from_str_radix(std::str::from_utf8(size).ok()?, 16).ok()?;
        if size == 0 {
            if body.starts_with(b"\r\n") {
                return None;
            }
            if body.len() < 2 {
                return Some("http: unexpected EOF reading trailer".into());
            }
            if !body.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                return Some("http: suspiciously long trailer after chunked body".into());
            }
            return None;
        }
        if size > body.len() as u64 {
            return Some("unexpected EOF".into());
        }
        body = &body[size as usize..];
        if body.len() < 2 {
            return Some("unexpected EOF".into());
        }
        if &body[..2] != b"\r\n" {
            return Some("malformed chunked encoding".into());
        }
        body = &body[2..];
    }
}

#[derive(Clone, Debug)]
struct Trace(Arc<Mutex<Wire>>);
#[derive(Debug)]
struct Wire {
    context: ConnectionContext,
    bytes: Vec<u8>,
    writing: bool,
    truncated: bool,
    tls_epoch: u64,
    tunnel_task: Option<tokio::task::JoinHandle<Result<(), hyper::Error>>>,
}
impl Trace {
    fn new(context: ConnectionContext) -> Self {
        Self(Arc::new(Mutex::new(Wire {
            context,
            bytes: Vec::new(),
            writing: false,
            truncated: false,
            tls_epoch: 0,
            tunnel_task: None,
        })))
    }
    fn context(&self) -> ConnectionContext {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .context
            .clone()
    }
    fn update_context(&self, context: &ConnectionContext) {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).context = context.clone();
    }
    fn record(&self, bytes: &[u8]) {
        let mut wire = self.0.lock().unwrap_or_else(|p| p.into_inner());
        wire.writing = false;
        // Go's default MaxResponseHeaderBytes is 10 MiB. Capture is bounded
        // independently; it is diagnostic evidence, never the response body.
        let remaining = (10 * 1024 * 1024usize).saturating_sub(wire.bytes.len());
        wire.truncated |= bytes.len() > remaining;
        wire.bytes
            .extend_from_slice(&bytes[..bytes.len().min(remaining)]);
    }
    fn writing(&self) {
        let mut wire = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if !wire.writing {
            wire.bytes.clear();
            wire.truncated = false;
            wire.writing = true;
        }
    }
    fn header_failure(&self) -> Option<Diagnostic> {
        go_header_error(&self.0.lock().unwrap_or_else(|p| p.into_inner()).bytes)
    }
    fn ended_header_failure(&self) -> Diagnostic {
        let wire = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if wire.bytes.is_empty() {
            return "EOF".into();
        }
        let mut bytes = wire.bytes.clone();
        if !bytes.ends_with(b"\n") {
            bytes.push(b'\n');
        }
        go_header_error(&bytes).unwrap_or_else(|| "unexpected EOF".into())
    }
    fn chunk_failure(&self) -> Option<Diagnostic> {
        let wire = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if wire.truncated {
            None
        } else {
            go_chunk_error(&wire.bytes)
        }
    }
    fn tls_epoch(&self) -> u64 {
        let mut wire = self.0.lock().unwrap_or_else(|p| p.into_inner());
        wire.tls_epoch += 1;
        wire.tls_epoch
    }
    fn retarget(&self, requested: &Uri, proxy: &Uri) {
        let mut wire = self.0.lock().unwrap_or_else(|p| p.into_inner());
        wire.context.requested = Endpoint::uri(requested);
        wire.context.proxy = Some(Endpoint::uri(proxy));
    }
}

#[derive(Clone)]
struct Dialer {
    address: Option<SocketAddr>,
    captured: CaptureSlot,
}
impl Service<Uri> for Dialer {
    type Response = Stream;
    type Error = BoxError;
    type Future = BoxFuture<Stream>;
    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
    fn call(&mut self, uri: Uri) -> Self::Future {
        let fixture = self.address;
        let captured = self.captured.clone();
        Box::pin(async move {
            // Go's default Dialer budget includes name resolution, then divides
            // the remaining time between each family's pending addresses.
            let deadline = Instant::now() + Duration::from_secs(30);
            let mut context = ConnectionContext::new(&uri);
            let trace = Trace::new(context.clone());
            *captured.lock().unwrap_or_else(|p| p.into_inner()) = Some(trace.clone());
            let endpoint = &context.requested;
            let addresses = if fixture.is_some()
                && matches!(
                    endpoint.host.as_str(),
                    "api.verifier.test"
                        | "child.api.verifier.test"
                        | "elsewhere.verifier.test"
                        | "notapi.verifier.test"
                ) {
                vec![fixture.ok_or("missing fixture address")?]
            } else if let Ok(ip) = endpoint.host.parse::<IpAddr>() {
                vec![SocketAddr::new(ip, endpoint.port)]
            } else {
                let name: Name = endpoint
                    .host
                    .parse()
                    .map_err(|e| Failure::at(Phase::Resolve(endpoint.host.clone()), &context, e))?;
                tokio::time::timeout_at(deadline, GaiResolver::new().call(name))
                    .await
                    .map_err(|e| {
                        Failure::at(
                            Phase::Resolve(endpoint.host.clone()),
                            &context,
                            Deadline { elapsed: e },
                        )
                    })?
                    .map_err(|e| Failure::at(Phase::Resolve(endpoint.host.clone()), &context, e))?
                    .map(|address| SocketAddr::new(address.ip(), endpoint.port))
                    .collect()
            };
            context.resolved = addresses.clone();
            trace.update_context(&context);
            let attempts = Arc::new(Mutex::new(Vec::new()));
            let (stream, mut context) =
                dial_addresses(context, addresses, attempts, deadline, trace.clone()).await?;
            context.peer = Some(stream.peer_addr()?);
            context.local = Some(stream.local_addr()?);
            trace.update_context(&context);
            stream.set_nodelay(true)?;
            Ok(Stream::wrap(
                TokioIo::new(stream),
                false,
                trace,
                if uri.scheme_str() == Some("https") {
                    Capture::Tls
                } else {
                    Capture::None
                },
            ))
        })
    }
}
#[cfg(unix)]
async fn connect_tcp(peer: SocketAddr) -> Result<tokio::net::TcpStream, Failure> {
    let domain = if peer.is_ipv4() {
        socket2::Domain::IPV4
    } else {
        socket2::Domain::IPV6
    };
    let kind = socket2::Type::STREAM;
    #[cfg(target_os = "linux")]
    let kind = kind.nonblocking().cloexec();
    let socket = socket2::Socket::new_raw(domain, kind, Some(socket2::Protocol::TCP))
        .map_err(|error| Failure::new(Phase::Syscall("socket"), error))?;
    #[cfg(not(target_os = "linux"))]
    {
        socket
            .set_cloexec(true)
            .map_err(|error| Failure::new(Phase::Syscall("fcntl"), error))?;
        socket
            .set_nonblocking(true)
            .map_err(|error| Failure::new(Phase::Syscall("setnonblock"), error))?;
    }
    #[cfg(target_os = "macos")]
    socket
        .set_nosigpipe(true)
        .map_err(|error| Failure::new(Phase::Syscall("setsockopt"), error))?;
    tokio::net::TcpSocket::from_std_stream(socket.into())
        .connect(peer)
        .await
        .map_err(|error| Failure::new(Phase::Syscall("connect"), error))
}

#[cfg(windows)]
async fn connect_tcp(peer: SocketAddr) -> Result<tokio::net::TcpStream, Failure> {
    use std::mem::{size_of, size_of_val};
    use std::os::windows::io::AsRawSocket;
    use std::sync::OnceLock;
    use windows_sys::Wdk::System::SystemServices::RtlGetVersion;
    use windows_sys::Win32::Networking::WinSock::{
        SIO_TCP_INITIAL_RTO, TCP_INITIAL_RTO_PARAMETERS, WSAIoctl,
    };
    use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;

    let domain = if peer.is_ipv4() {
        socket2::Domain::IPV4
    } else {
        socket2::Domain::IPV6
    };
    // Keep socket creation and nonblocking setup separate: their failures must
    // not acquire the later ConnectEx operation's diagnostic label.
    let socket = socket2::Socket::new(domain, socket2::Type::STREAM, Some(socket2::Protocol::TCP))
        .map_err(|error| Failure::new(Phase::Syscall("socket"), error))?;
    socket
        .set_nonblocking(true)
        .map_err(|error| Failure::new(Phase::Syscall("ioctlsocket"), error))?;
    let socket = tokio::net::TcpSocket::from_std_stream(socket.into());
    if peer.ip().is_loopback() {
        // Go's Windows dialer uses the administrator's RTT and disables SYN
        // retries on modern Windows, so closed loopback ports fail promptly.
        static NO_SYN_RETRANSMISSIONS: OnceLock<bool> = OnceLock::new();
        let modern = *NO_SYN_RETRANSMISSIONS.get_or_init(|| {
            let mut version = OSVERSIONINFOW {
                dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
                ..Default::default()
            };
            // SAFETY: version is an initialized, correctly sized output buffer.
            (unsafe { RtlGetVersion(&mut version) >= 0 })
                && version.dwMajorVersion >= 10
                && version.dwBuildNumber >= 16299
        });
        let params = TCP_INITIAL_RTO_PARAMETERS {
            Rtt: u16::MAX,
            // The SDK constant is exported as u16, but this API field and
            // Go's TCP_INITIAL_RTO_NO_SYN_RETRANSMISSIONS are the byte 254.
            MaxSynRetransmissions: if modern { !1u8 } else { 1 },
        };
        let mut returned = 0;
        // SAFETY: the owned socket stays live, input/output buffers have their
        // declared sizes, and null OVERLAPPED requests synchronous completion.
        // Like Go, this optimization is best effort and never fails the dial.
        unsafe {
            WSAIoctl(
                socket.as_raw_socket() as _,
                SIO_TCP_INITIAL_RTO,
                std::ptr::from_ref(&params).cast(),
                size_of_val(&params) as u32,
                std::ptr::null_mut(),
                0,
                &mut returned,
                std::ptr::null_mut(),
                None,
            );
        }
    }
    socket
        .connect(peer)
        .await
        .map_err(|error| Failure::new(Phase::Syscall("connectex"), error))
}

// Go's Dialer races address families after 300ms and returns the primary
// family's first error if both fail. Dropping either future closes its sockets.
async fn dial_addresses(
    context: ConnectionContext,
    addresses: Vec<SocketAddr>,
    attempts: Arc<Mutex<Vec<SocketAddr>>>,
    deadline: Instant,
    trace: Trace,
) -> Result<(tokio::net::TcpStream, ConnectionContext), Failure> {
    if addresses.is_empty() {
        return Err(Failure::at(
            Phase::Resolve(context.requested.host.clone()),
            &context,
            Diagnostic::from("no suitable address found"),
        ));
    }
    let first_v4 = addresses[0].is_ipv4();
    let (primary, fallback): (Vec<_>, Vec<_>) =
        addresses.into_iter().partition(|a| a.is_ipv4() == first_v4);
    async fn serial(
        mut context: ConnectionContext,
        addresses: Vec<SocketAddr>,
        attempts: Arc<Mutex<Vec<SocketAddr>>>,
        deadline: Instant,
        trace: Trace,
    ) -> Result<(tokio::net::TcpStream, ConnectionContext), Failure> {
        let mut first = None;
        let count = addresses.len();
        for (index, peer) in addresses.into_iter().enumerate() {
            let now = Instant::now();
            if now >= deadline {
                return Err(Failure::at(
                    Phase::ConnectTimeout(peer),
                    &context,
                    Expired {
                        deadline,
                        observed: now,
                    },
                ));
            }
            let remaining = deadline - now;
            let per_address = (remaining / u32::try_from(count - index).unwrap_or(u32::MAX))
                .max(Duration::from_secs(2))
                .min(remaining);
            attempts
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(peer);
            context.attempted = attempts.lock().unwrap_or_else(|p| p.into_inner()).clone();
            trace.update_context(&context);
            match tokio::time::timeout_at(now + per_address, connect_tcp(peer)).await {
                Ok(Ok(stream)) => {
                    context.attempted = attempts.lock().unwrap_or_else(|p| p.into_inner()).clone();
                    return Ok((stream, context));
                }
                Ok(Err(error)) => {
                    if first.is_none() {
                        first = Some(Failure::at(Phase::Connect(peer), &context, error));
                    }
                }
                Err(error) => {
                    if first.is_none() {
                        first = Some(Failure::at(
                            Phase::ConnectTimeout(peer),
                            &context,
                            Deadline { elapsed: error },
                        ));
                    }
                }
            }
        }
        let mut error = first.expect("nonempty address family");
        if let Some(saved) = &mut error.connection {
            saved.attempted = attempts.lock().unwrap_or_else(|p| p.into_inner()).clone();
        }
        Err(error)
    }
    let mut primary = Box::pin(serial(
        context.clone(),
        primary,
        attempts.clone(),
        deadline,
        trace.clone(),
    ));
    if fallback.is_empty() {
        return primary.await;
    }
    let mut delay = Box::pin(tokio::time::sleep(Duration::from_millis(300)));
    let mut fallback = Box::pin(serial(context, fallback, attempts.clone(), deadline, trace));
    let mut primary_error = None;
    let mut fallback_done = false;
    let mut start_fallback = false;
    std::future::poll_fn(move |cx| {
        if primary_error.is_none() {
            match primary.as_mut().poll(cx) {
                Poll::Ready(Ok(stream)) => return Poll::Ready(Ok(stream)),
                Poll::Ready(Err(error)) => {
                    primary_error = Some(error);
                    start_fallback = true;
                }
                Poll::Pending => (),
            }
        }
        if !start_fallback && delay.as_mut().poll(cx).is_ready() {
            start_fallback = true;
        }
        if start_fallback && !fallback_done {
            match fallback.as_mut().poll(cx) {
                Poll::Ready(Ok(stream)) => return Poll::Ready(Ok(stream)),
                Poll::Ready(Err(_)) => fallback_done = true,
                Poll::Pending => (),
            }
        }
        if fallback_done && let Some(mut error) = primary_error.take() {
            if let Some(context) = &mut error.connection {
                context.attempted = attempts.lock().unwrap_or_else(|p| p.into_inner()).clone();
            }
            return Poll::Ready(Err(error));
        }
        Poll::Pending
    })
    .await
}

#[derive(Clone, Copy)]
enum Capture {
    None,
    Tls,
    Http,
}
trait Io: HyperRead + HyperWrite + Unpin + Send {}
impl<T: HyperRead + HyperWrite + Unpin + Send> Io for T {}
struct Stream {
    inner: Box<dyn Io>,
    proxy: bool,
    trace: Trace,
    mode: Capture,
    handshake: Option<(u64, Pin<Box<tokio::time::Sleep>>)>,
    epoch: u64,
}
impl Stream {
    fn wrap(inner: impl Io + 'static, proxy: bool, trace: Trace, mode: Capture) -> Self {
        let epoch = trace.tls_epoch();
        {
            let mut wire = trace.0.lock().unwrap_or_else(|p| p.into_inner());
            wire.bytes.clear();
            wire.truncated = false;
            wire.writing = false;
        }
        let handshake = matches!(mode, Capture::Tls)
            .then(|| (epoch, Box::pin(tokio::time::sleep(Duration::from_secs(10)))));
        Self {
            inner: Box::new(inner),
            proxy,
            trace,
            mode,
            handshake,
            epoch,
        }
    }
    fn handshake_timeout(&mut self, cx: &mut Context<'_>) -> io::Result<()> {
        if let Some((epoch, sleep)) = &mut self.handshake {
            if self
                .trace
                .0
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .tls_epoch
                != *epoch
            {
                self.handshake = None;
            } else if sleep.as_mut().poll(cx).is_ready() {
                return Err(io::Error::other(Failure::at(
                    Phase::TlsTimeout,
                    &self.trace.context(),
                    Expired {
                        deadline: sleep.deadline(),
                        observed: Instant::now(),
                    },
                )));
            }
        }
        Ok(())
    }
    fn io_failure(&self, phase: Phase, error: io::Error) -> io::Error {
        if error.get_ref().is_some_and(|cause| cause.is::<Failure>()) {
            error
        } else {
            io::Error::other(Failure::at(phase, &self.trace.context(), error))
        }
    }
}
struct ConnectionTask {
    trace: Trace,
}
impl ConnectionTask {
    fn new(trace: Trace, task: tokio::task::JoinHandle<Result<(), hyper::Error>>) -> Self {
        trace
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .tunnel_task = Some(task);
        Self { trace }
    }
    async fn finish(self) {
        let task = self
            .trace
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .tunnel_task
            .take();
        if let Some(task) = task {
            task.abort();
            // Awaiting cancellation also waits for the driver's socket to drop.
            // Merely aborting leaves it alive while this current-thread runtime
            // is idle between blocking API calls.
            let _ = task.await;
        }
    }
}
impl Drop for ConnectionTask {
    fn drop(&mut self) {
        if let Some(task) = &self
            .trace
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .tunnel_task
        {
            task.abort();
        }
    }
}
impl HyperRead for Stream {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        mut buf: ReadBufCursor<'_>,
    ) -> Poll<io::Result<()>> {
        if let Err(error) = self.handshake_timeout(cx) {
            return Poll::Ready(Err(error));
        }
        if buf.remaining() == 0 {
            return Poll::Ready(Ok(()));
        }
        let mut bytes = [0u8; 8192];
        let count = bytes.len().min(buf.remaining());
        let mut read = ReadBuf::new(&mut bytes[..count]);
        match Pin::new(&mut *self.inner).poll_read(cx, read.unfilled()) {
            Poll::Ready(Ok(())) => {
                let received = read.filled();
                let active = self
                    .trace
                    .0
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .tls_epoch
                    == self.epoch;
                match self.mode {
                    Capture::Http if active => self.trace.record(received),
                    Capture::Tls if active && self.handshake.is_some() => {
                        self.trace.record(received);
                        let wire = self.trace.0.lock().unwrap_or_else(|p| p.into_inner());
                        let diagnostic = match wire.bytes.first_chunk::<5>() {
                            Some(b"HTTP/") => {
                                Some("http: server gave HTTP response to HTTPS client")
                            }
                            // Go expects an alert or handshake record with a plausible version.
                            Some([kind, major, ..])
                                if *kind != 0x80
                                    && (!matches!(kind, 21 | 22) || *major >= 0x10) =>
                            {
                                Some("tls: first record does not look like a TLS handshake")
                            }
                            _ => None,
                        };
                        if let Some(diagnostic) = diagnostic {
                            return Poll::Ready(Err(io::Error::other(Failure::at(
                                Phase::Tls,
                                &wire.context,
                                Diagnostic::from(diagnostic),
                            ))));
                        }
                    }
                    Capture::None | Capture::Tls | Capture::Http => (),
                }
                buf.put_slice(received);
                Poll::Ready(Ok(()))
            }
            Poll::Ready(Err(error)) => Poll::Ready(Err(self.io_failure(Phase::Read, error))),
            Poll::Pending => Poll::Pending,
        }
    }
}

impl HyperWrite for Stream {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if let Err(error) = self.handshake_timeout(cx) {
            return Poll::Ready(Err(error));
        }
        // Only the plaintext HTTP layer resets response evidence. TLS may
        // exchange records after a response has started.
        if matches!(self.mode, Capture::Http)
            && self
                .trace
                .0
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .tls_epoch
                == self.epoch
        {
            self.trace.writing();
        }
        match Pin::new(&mut *self.inner).poll_write(cx, buf) {
            Poll::Ready(Err(error)) => Poll::Ready(Err(self.io_failure(Phase::Write, error))),
            other => other,
        }
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        if let Err(error) = self.handshake_timeout(cx) {
            return Poll::Ready(Err(error));
        }
        match Pin::new(&mut *self.inner).poll_flush(cx) {
            Poll::Ready(Err(error)) => Poll::Ready(Err(self.io_failure(Phase::Write, error))),
            other => other,
        }
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut *self.inner).poll_shutdown(cx)
    }
}
impl Connection for Stream {
    fn connected(&self) -> Connected {
        Connected::new().proxy(self.proxy).extra(self.trace.clone())
    }
}

// A distinct timeout cause avoids turning operating-system errors into text.
#[derive(Debug)]
struct Deadline {
    elapsed: tokio::time::error::Elapsed,
}
impl std::fmt::Display for Deadline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("i/o timeout")
    }
}
impl std::error::Error for Deadline {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.elapsed)
    }
}
// Sleep timers have no Elapsed value. Preserve their actual instants instead
// of inventing a resolver, socket or TLS library error as the source.
#[derive(Debug)]
struct Expired {
    deadline: Instant,
    observed: Instant,
}
impl std::fmt::Display for Expired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "deadline {:?} expired at {:?}",
            self.deadline, self.observed
        )
    }
}
impl std::error::Error for Expired {}
// Go's io.ReadFull distinguishes EOF before any bytes from a partial reply.
// Tokio's read_exact reports UnexpectedEof in both cases.
async fn read_full<T: AsyncRead + Unpin>(stream: &mut T, buf: &mut [u8]) -> Result<(), BoxError> {
    let mut count = 0;
    while count < buf.len() {
        let n = stream.read(&mut buf[count..]).await?;
        if n == 0 {
            return Err(Diagnostic::from(if count == 0 { "EOF" } else { "unexpected EOF" }).into());
        }
        count += n;
    }
    Ok(())
}
// Small source-derived SOCKS5 adapter: Go sends hostnames to the proxy for
// both socks5 and socks5h. Tokio owns socket I/O, deadlines and cancellation.
async fn socks<T: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut T,
    proxy: &Proxy,
    destination: &Uri,
) -> Result<(), BoxError> {
    stream
        .write_all(if proxy.credentials.is_some() {
            &[5, 2, 0, 2]
        } else {
            &[5, 1, 0]
        })
        .await?;
    let mut response = [0u8; 2];
    read_full(stream, &mut response).await?;
    if response[0] != 5 {
        return Err(format!("unexpected protocol version {}", response[0]).into());
    }
    if response[1] == 255 {
        return Err("no acceptable authentication methods".into());
    }
    if let Some((user, pass)) = &proxy.credentials {
        match response[1] {
            0 => (),
            2 => {
                if user.is_empty() || user.len() > 255 || pass.len() > 255 {
                    return Err("invalid username/password".into());
                }
                let mut auth = vec![1, user.len() as u8];
                auth.extend_from_slice(user);
                auth.push(pass.len() as u8);
                auth.extend_from_slice(pass);
                stream.write_all(&auth).await?;
                read_full(stream, &mut response).await?;
                if response[0] != 1 {
                    return Err("invalid username/password version".into());
                }
                if response[1] != 0 {
                    return Err("username/password authentication failed".into());
                }
            }
            n => return Err(format!("unsupported authentication method {n}").into()),
        }
    }
    let host = destination
        .host()
        .unwrap_or_default()
        .trim_matches(['[', ']']);
    let mut request = vec![5, 1, 0];
    match host.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(ip)) => {
            request.push(1);
            request.extend_from_slice(&ip.octets());
        }
        Ok(std::net::IpAddr::V6(ip)) => {
            if let Some(ip) = ip.to_ipv4_mapped() {
                request.push(1);
                request.extend_from_slice(&ip.octets());
            } else {
                request.push(4);
                request.extend_from_slice(&ip.octets());
            }
        }
        Err(_) => {
            let host = idna::domain_to_ascii(host).unwrap_or_else(|_| host.into());
            if host.len() > 255 {
                return Err("FQDN too long".into());
            }
            request.extend_from_slice(&[3, host.len() as u8]);
            request.extend_from_slice(host.as_bytes());
        }
    }
    request.extend_from_slice(
        &destination
            .port_u16()
            .unwrap_or(if destination.scheme_str() == Some("https") {
                443
            } else {
                80
            })
            .to_be_bytes(),
    );
    stream.write_all(&request).await?;
    let mut reply = [0u8; 4];
    read_full(stream, &mut reply).await?;
    if reply[0] != 5 {
        return Err(format!("unexpected protocol version {}", reply[0]).into());
    }
    if reply[1] != 0 {
        let message: String = match reply[1] {
            1 => "general SOCKS server failure".into(),
            2 => "connection not allowed by ruleset".into(),
            3 => "network unreachable".into(),
            4 => "host unreachable".into(),
            5 => "connection refused".into(),
            6 => "TTL expired".into(),
            7 => "command not supported".into(),
            8 => "address type not supported".into(),
            n => format!("unknown code: {n}"),
        };
        return Err(format!("unknown error {message}").into());
    }
    if reply[2] != 0 {
        return Err("non-zero reserved field".into());
    }
    let length = match reply[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut length = [0];
            read_full(stream, &mut length).await?;
            usize::from(length[0])
        }
        n => return Err(format!("unknown address type {n}").into()),
    };
    read_full(stream, &mut vec![0u8; length + 2]).await?;
    Ok(())
}

// Only the TCP dial receives Go's "proxyconnect tcp" wrapper. TLS, SOCKS
// negotiation and CONNECT response parsing have different error boundaries.
#[derive(Clone)]
struct ProxyDialer {
    dial: Dialer,
    requested: Uri,
    proxy: Uri,
}
impl ProxyDialer {
    fn new(dial: Dialer, requested: Uri, proxy: Uri) -> Self {
        Self {
            dial,
            requested,
            proxy,
        }
    }
}
impl Service<Uri> for ProxyDialer {
    type Response = Stream;
    type Error = BoxError;
    type Future = BoxFuture<Stream>;
    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
    fn call(&mut self, uri: Uri) -> Self::Future {
        let future = self.dial.call(uri.clone());
        let requested = self.requested.clone();
        let proxy = self.proxy.clone();
        Box::pin(async move {
            let stream = future.await.map_err(|error| {
                let context = error
                    .downcast_ref::<Failure>()
                    .and_then(|f| f.connection.clone())
                    .unwrap_or_else(|| Box::new(ConnectionContext::new(&uri)));
                let mut context = context;
                context.requested = Endpoint::uri(&requested);
                context.proxy = Some(Endpoint::uri(&proxy));
                Box::new(Failure::at(Phase::ProxyConnect, &context, error)) as BoxError
            })?;
            stream.trace.retarget(&requested, &proxy);
            Ok(stream)
        })
    }
}
fn retarget_error(mut error: BoxError, uri: &Uri, proxy: &Uri) -> BoxError {
    if let Some(failure) = error.downcast_mut::<Failure>()
        && let Some(context) = &mut failure.connection
    {
        context.requested = Endpoint::uri(uri);
        context.proxy = Some(Endpoint::uri(proxy));
    }
    error
}
fn connection_trace(connection: &Connected) -> Option<Trace> {
    let mut extensions = http::Extensions::new();
    connection.get_extras(&mut extensions);
    extensions.get::<Trace>().cloned()
}
fn pending_context(
    attempts: &RequestAttempts,
    uri: &Uri,
    proxy: Option<&Proxy>,
) -> ConnectionContext {
    let slots = attempts.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let mut context = slots
        .iter()
        .rev()
        .find_map(|slot| {
            slot.lock()
                .unwrap_or_else(|p| p.into_inner())
                .as_ref()
                .map(Trace::context)
        })
        .unwrap_or_else(|| ConnectionContext::new(uri));
    // A proxy TCP dial initially names the proxy. Preserve the requested
    // endpoint even when cancellation precedes ProxyDialer's successful return.
    context.requested = Endpoint::uri(uri);
    context.proxy = proxy.map(|p| Endpoint::uri(&p.uri));
    context
}
#[derive(Clone)]
struct Route {
    direct: Dialer,
    proxies: Arc<ProxyConfig>,
}
impl Service<Uri> for Route {
    type Response = Stream;
    type Error = BoxError;
    type Future = BoxFuture<Stream>;
    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
    fn call(&mut self, uri: Uri) -> Self::Future {
        let mut route = self.clone();
        Box::pin(async move {
            let Some(proxy) = route
                .proxies
                .select(&uri)
                .map_err(|e| Failure::new(Phase::Proxy, e))?
                .cloned()
            else {
                return route.direct.call(uri).await;
            };
            if matches!(proxy.scheme.as_str(), "socks5" | "socks5h") {
                let stream = ProxyDialer::new(route.direct, uri.clone(), proxy.uri.clone())
                    .call(proxy.uri.clone())
                    .await
                    .map_err(|e| retarget_error(e, &uri, &proxy.uri))?;
                let trace = stream.trace.clone();
                trace.retarget(&uri, &proxy.uri);
                let mut socket = TokioIo::new(stream);
                socks(&mut socket, &proxy, &uri)
                    .await
                    .map_err(|e| Failure::at(Phase::Socks, &trace.context(), e))?;
                return Ok(Stream::wrap(
                    socket.into_inner(),
                    false,
                    trace,
                    if uri.scheme_str() == Some("https") {
                        Capture::Tls
                    } else {
                        Capture::None
                    },
                ));
            }
            if !matches!(proxy.scheme.as_str(), "http" | "https") {
                return Err(Failure::new(
                    Phase::Proxy,
                    format!("proxy: unknown scheme: {}", proxy.scheme),
                )
                .into());
            }
            let socket = tls_connector(ProxyDialer::new(
                route.direct.clone(),
                uri.clone(),
                proxy.uri.clone(),
            ))?
            .call(proxy.uri.clone())
            .await
            .map_err(|e| retarget_error(e, &uri, &proxy.uri))?;
            let trace =
                connection_trace(&socket.connected()).ok_or("missing connection metadata")?;
            trace.retarget(&uri, &proxy.uri);
            trace.tls_epoch(); // proxy TLS has completed
            if uri.scheme_str() != Some("https") {
                return Ok(Stream::wrap(socket, true, trace, Capture::None));
            }
            let socket = Stream::wrap(socket, false, trace.clone(), Capture::Http);
            let (mut sender, connection) = hyper::client::conn::http1::Builder::new()
                .allow_obsolete_multiline_headers_in_responses(true)
                .allow_spaces_after_header_name_in_responses(true)
                .handshake(socket)
                .await?;
            let task = ConnectionTask::new(trace.clone(), tokio::spawn(connection.with_upgrades()));
            let authority = Endpoint::uri(&uri).to_string();
            let mut request = Request::builder()
                .method(http::Method::CONNECT)
                .uri(authority.as_str())
                .header(http::header::HOST, authority.as_str())
                .header(http::header::USER_AGENT, "Go-http-client/1.1");
            if let Some(auth) = proxy.basic_auth() {
                request = request.header("Proxy-Authorization", auth);
            }
            let mut response = sender
                .send_request(request.body(Empty::<Bytes>::new())?)
                .await
                .map_err(|error| {
                    let failure = Failure::new(Phase::ConnectTunnel, error);
                    let diagnostic = trace.header_failure().unwrap_or_else(|| {
                        let diagnostic = failure.diagnostic();
                        if diagnostic.as_bytes() == b"unexpected EOF" {
                            let diagnostic = trace.ended_header_failure();
                            if diagnostic.as_bytes() == b"EOF" {
                                "unexpected EOF".into()
                            } else {
                                diagnostic
                            }
                        } else {
                            diagnostic
                        }
                    });
                    Failure::at(
                        Phase::ConnectTunnel,
                        &trace.context(),
                        EvidenceError {
                            diagnostic,
                            source: Box::new(failure),
                        },
                    )
                })?;
            if response.status() != StatusCode::OK {
                let wire = trace.0.lock().unwrap_or_else(|p| p.into_inner());
                let status = wire.bytes.split(|b| *b == b'\n').next().unwrap_or_default();
                let status = status.strip_suffix(b"\r").unwrap_or(status);
                let status = status
                    .iter()
                    .position(|b| *b == b' ')
                    .map(|at| &status[at + 1..])
                    .unwrap_or_default();
                let status = status.trim_ascii_start();
                let reason = status
                    .iter()
                    .position(|b| *b == b' ')
                    .map(|at| &status[at + 1..])
                    .unwrap_or(b"unknown status code");
                let reason = Diagnostic::parts([reason]);
                drop(wire);
                return Err(Failure::at(Phase::ConnectTunnel, &trace.context(), reason).into());
            }
            let stream = hyper::upgrade::on(&mut response).await?;
            // The upgrade owns the socket; abort only the completed HTTP driver.
            task.finish().await;
            Ok(Stream::wrap(stream, false, trace, Capture::Tls))
        })
    }
}
#[derive(Clone)]
struct ObservedConnector(Route);
impl Service<Uri> for ObservedConnector {
    type Response = Stream;
    type Error = BoxError;
    type Future = BoxFuture<Stream>;
    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        Poll::Ready(Ok(()))
    }
    fn call(&mut self, uri: Uri) -> Self::Future {
        let mut route = self.0.clone();
        // Each connection future owns its capture slot. Concurrent dials to the
        // same endpoint cannot overwrite certificate-error connection metadata.
        let captured = Arc::new(Mutex::new(None::<Trace>));
        let _ = REQUEST_ATTEMPTS.try_with(|attempts| {
            attempts
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(captured.clone());
        });
        route.direct.captured = captured.clone();
        Box::pin(async move {
            let socket = tls_connector(route)?
                .call(uri.clone())
                .await
                .map_err(|error| {
                    if error.is::<Failure>() {
                        return error;
                    }
                    let context = captured
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .as_ref()
                        .map(Trace::context)
                        .unwrap_or_else(|| ConnectionContext::new(&uri));
                    Box::new(Failure::at(Phase::Tls, &context, error)) as BoxError
                })?;
            let connected = socket.connected();
            let proxy = connected.is_proxied();
            let trace = connection_trace(&connected).ok_or("missing connection metadata")?;
            trace.tls_epoch(); // destination TLS has completed
            Ok(Stream::wrap(socket, proxy, trace, Capture::Http))
        })
    }
}

fn tls_connector<T>(connector: T) -> Result<HttpsConnector<T>, Diagnostic> {
    Ok(HttpsConnectorBuilder::new()
        .with_provider_and_platform_verifier(rustls::crypto::ring::default_provider())
        .map_err(|e| Diagnostic::from(e.to_string()))?
        .https_or_http()
        .enable_http1()
        .wrap_connector(connector))
}

// getaddrinfo runs in Tokio's blocking pool and cannot be cancelled. A normal
// Runtime drop waits indefinitely for it, defeating an already reported client
// deadline. Async work is cancelled on shutdown; the OS resolver may finish in
// the background, just as Go's uncancellable system lookup may outlive its call.
struct RuntimeOwner(Option<Runtime>);
impl RuntimeOwner {
    fn block_on<F: Future>(&self, future: F) -> F::Output {
        self.0
            .as_ref()
            .expect("runtime present until drop")
            .block_on(future)
    }
}
impl Drop for RuntimeOwner {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

pub struct Client {
    runtime: Arc<RuntimeOwner>,
    inner: HyperClient<ObservedConnector, Empty<Bytes>>,
    proxies: Arc<ProxyConfig>,
    pub timeout: Duration,
}
impl Client {
    pub fn production() -> Result<Self, Diagnostic> {
        Self::new(None, Duration::from_secs(300), ProxyConfig::environment())
    }
    pub fn fixture(address: Option<SocketAddr>, timeout: Duration) -> Result<Self, Diagnostic> {
        Self::new(address, timeout, ProxyConfig::default())
    }
    /// Explicit proxy configuration for hermetic characterization; no process
    /// environment is read or changed.
    #[cfg(feature = "characterization")]
    pub fn fixture_with_proxy(
        address: Option<SocketAddr>,
        timeout: Duration,
        http: &str,
        https: &str,
        no: &str,
    ) -> Result<Self, Diagnostic> {
        Self::new(address, timeout, ProxyConfig::new(http, https, no, false))
    }
    /// Characterization changes DNS routing and timeout only; proxy policy is real.
    #[cfg(feature = "characterization")]
    pub fn fixture_production(
        address: Option<SocketAddr>,
        timeout: Duration,
    ) -> Result<Self, Diagnostic> {
        Self::new(address, timeout, ProxyConfig::environment())
    }
    fn new(
        address: Option<SocketAddr>,
        timeout: Duration,
        proxies: ProxyConfig,
    ) -> Result<Self, Diagnostic> {
        let runtime = Arc::new(RuntimeOwner(Some(
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())?,
        )));
        let direct = Dialer {
            address,
            captured: Arc::new(Mutex::new(None)),
        };
        let proxies = Arc::new(proxies);
        let route = Route {
            direct,
            proxies: proxies.clone(),
        };
        // Validate TLS configuration at construction, as before. The public
        // hyper-rustls API cannot replace a cloned connector's inner service;
        // each dial creates its own maintained connector to capture TLS errors.
        let _ = tls_connector(route.clone())?;
        let inner = HyperClient::builder(TokioExecutor::new())
            .http1_allow_obsolete_multiline_headers_in_responses(true)
            .http1_allow_spaces_after_header_name_in_responses(true)
            .build(ObservedConnector(route));
        Ok(Self {
            runtime,
            inner,
            proxies,
            timeout,
        })
    }
    pub fn get(
        &self,
        url: &str,
        authorization: Option<&HeaderValue>,
        referer: Option<&str>,
        remaining: Duration,
    ) -> Result<Response, Failure> {
        let uri: Uri = url
            .parse()
            .map_err(|e: http::uri::InvalidUri| Failure::new(Phase::Request, e))?;
        let proxy = self
            .proxies
            .select(&uri)
            .map_err(|e| Failure::new(Phase::Proxy, e))?;
        let mut request = Request::builder()
            .uri(uri.clone())
            .header("User-Agent", "Go-http-client/1.1")
            .header("Accept-Encoding", "gzip");
        if let Some(value) = authorization {
            request = request.header("Authorization", value);
        }
        if let Some(value) = referer {
            request = request.header("Referer", value);
        }
        if uri.scheme_str() == Some("http")
            && let Some(proxy) = proxy
            && matches!(proxy.scheme.as_str(), "http" | "https")
            && let Some(auth) = proxy.basic_auth()
        {
            request = request.header("Proxy-Authorization", auth);
        }
        let mut request = request
            .body(Empty::new())
            .map_err(|e| Failure::new(Phase::Request, e))?;
        let captured = capture_connection(&mut request);
        let attempts = Arc::new(Mutex::new(Vec::new()));
        let deadline = Instant::now() + remaining;
        let result = self
            .runtime
            .block_on(REQUEST_ATTEMPTS.scope(attempts.clone(), async {
                let result = tokio::time::timeout_at(deadline, self.inner.request(request)).await;
                if !matches!(&result, Ok(Ok(_))) {
                    let traces: Vec<_> = attempts
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .iter()
                        .filter_map(|slot| slot.lock().unwrap_or_else(|p| p.into_inner()).clone())
                        .collect();
                    for trace in traces {
                        ConnectionTask { trace }.finish().await;
                    }
                }
                result
            }));
        let trace = captured
            .connection_metadata()
            .as_ref()
            .and_then(connection_trace);
        let result = result.map_err(|error| {
            let context = trace
                .as_ref()
                .map(Trace::context)
                .unwrap_or_else(|| pending_context(&attempts, &uri, proxy));
            Failure::at(Phase::HeaderTimeout, &context, error)
        })?;
        let response = result.map_err(|error| {
            let context = source_context(&error);
            let mut failure = Failure::new(Phase::Headers, error);
            failure.connection = context;
            if let Some(trace) = &trace {
                failure.connection = Some(Box::new(trace.context()));
                if let Some(diagnostic) = trace.header_failure() {
                    failure.source = Box::new(EvidenceError {
                        diagnostic: diagnostic
                            .context("net/http: HTTP/1.x transport connection broken: "),
                        source: failure.source,
                    });
                } else if failure.diagnostic().as_bytes() == b"unexpected EOF" {
                    failure.source = Box::new(EvidenceError {
                        diagnostic: {
                            let diagnostic = trace.ended_header_failure();
                            if diagnostic.as_bytes() == b"EOF" {
                                diagnostic
                            } else {
                                diagnostic
                                    .context("net/http: HTTP/1.x transport connection broken: ")
                            }
                        },
                        source: failure.source,
                    });
                }
            }
            failure
        })?;
        if let Some(trace) = &trace
            && let Some(diagnostic) = trace.header_failure()
        {
            if let Some(connection) = captured.connection_metadata().as_ref() {
                connection.poison();
            }
            return Err(Failure::at(
                Phase::Headers,
                &trace.context(),
                diagnostic.context("net/http: HTTP/1.x transport connection broken: "),
            ));
        }
        let (mut parts, body) = response.into_parts();
        let reason = parts
            .extensions
            .get::<hyper::ext::ReasonPhrase>()
            .map(|v| v.as_bytes())
            .unwrap_or_else(|| parts.status.canonical_reason().unwrap_or("").as_bytes());
        let status_text = [parts.status.as_str().as_bytes(), b" ", reason].concat();
        let gzip = parts
            .headers
            .get("Content-Encoding")
            .is_some_and(|v| v.as_bytes().eq_ignore_ascii_case(b"gzip"));
        let reader = BodyReader {
            runtime: self.runtime.clone(),
            body,
            pending: Bytes::new(),
            trace,
            deadline,
        };
        let body: Box<dyn Read> = if gzip {
            parts.headers.remove("Content-Encoding");
            parts.headers.remove("Content-Length");
            Box::new(GzipReader(crate::gzip_diagnostic::GzipReader::new(reader)))
        } else {
            Box::new(reader)
        };
        Ok(Response {
            status: parts.status,
            status_text,
            headers: parts.headers,
            body,
        })
    }
}

pub struct Response {
    status: StatusCode,
    status_text: Vec<u8>,
    headers: HeaderMap,
    body: Box<dyn Read>,
}
impl Response {
    pub fn status(&self) -> StatusCode {
        self.status
    }
    pub fn status_text(&self) -> &[u8] {
        &self.status_text
    }
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }
}
impl Read for Response {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.body.read(buf)
    }
}
struct BodyReader {
    runtime: Arc<RuntimeOwner>,
    body: Incoming,
    pending: Bytes,
    trace: Option<Trace>,
    deadline: Instant,
}
struct GzipReader<R: Read>(crate::gzip_diagnostic::GzipReader<R>);
impl<R: Read> Read for GzipReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0
            .read(buf)
            .map_err(|e| io::Error::other(Failure::new(Phase::Gzip, e)))
    }
}
impl Read for BodyReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        loop {
            if !self.pending.is_empty() {
                let count = buf.len().min(self.pending.len());
                buf[..count].copy_from_slice(&self.pending[..count]);
                self.pending = self.pending.slice(count..);
                return Ok(count);
            }
            let frame = self
                .runtime
                .block_on(async { tokio::time::timeout_at(self.deadline, self.body.frame()).await })
                .map_err(|e| {
                    io::Error::other(match &self.trace {
                        Some(trace) => Failure::at(Phase::BodyTimeout, &trace.context(), e),
                        None => Failure::new(Phase::BodyTimeout, e),
                    })
                })?;
            let Some(frame) = frame else {
                return Ok(0);
            };
            if let Ok(data) = frame
                .map_err(|error| {
                    let mut failure = Failure::new(Phase::Body, error);
                    if let Some(trace) = &self.trace {
                        failure.connection = Some(Box::new(trace.context()));
                        if !has_socket_cause(&failure)
                            && let Some(diagnostic) = trace.chunk_failure()
                        {
                            failure = Failure::at(
                                Phase::Body,
                                &trace.context(),
                                EvidenceError {
                                    diagnostic,
                                    source: Box::new(failure),
                                },
                            );
                        }
                    }
                    io::Error::other(failure)
                })?
                .into_data()
            {
                self.pending = data;
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/support/transport.rs"]
mod recovery_tests;

#[cfg(test)]
mod socket_diagnostics {
    use super::*;

    fn context() -> ConnectionContext {
        let mut context = ConnectionContext::new(&"http://127.0.0.1:80".parse().unwrap());
        context.local = Some("127.0.0.1:12345".parse().unwrap());
        context.peer = Some("127.0.0.1:80".parse().unwrap());
        context
    }

    #[test]
    fn failed_socket_operation_survives_outer_connection_context() {
        #[cfg(unix)]
        let code = libc::EMFILE;
        #[cfg(windows)]
        let code = windows_sys::Win32::Networking::WinSock::WSAEMFILE;
        for operation in [
            "socket",
            "fcntl",
            "setnonblock",
            "setsockopt",
            "ioctlsocket",
            "connect",
            "connectex",
        ] {
            let error = io::Error::from_raw_os_error(code);
            let expected = format!(
                "dial tcp 127.0.0.1:80: {operation}: {}",
                crate::compat::io_text(&error)
            );
            let inner = Failure::new(Phase::Syscall(operation), error);
            let outer = Failure::at(
                Phase::Connect("127.0.0.1:80".parse().unwrap()),
                &context(),
                io::Error::other(inner),
            );
            assert_eq!(outer.diagnostic().as_bytes(), expected.as_bytes());
            let wrapper = outer.source.downcast_ref::<io::Error>().unwrap();
            let inner = wrapper
                .get_ref()
                .unwrap()
                .downcast_ref::<Failure>()
                .unwrap();
            assert_eq!(
                inner
                    .source
                    .downcast_ref::<io::Error>()
                    .unwrap()
                    .raw_os_error(),
                Some(code)
            );
        }
    }

    #[test]
    fn raw_socket_syscalls_are_rendered_once_through_nested_io_errors() {
        #[cfg(unix)]
        let code = libc::ECONNRESET;
        #[cfg(windows)]
        let code = windows_sys::Win32::Networking::WinSock::WSAECONNRESET;
        for (phase, operation, syscall) in [
            (
                Phase::Read,
                "read",
                if cfg!(windows) { "wsarecv" } else { "read" },
            ),
            (
                Phase::Write,
                "write",
                if cfg!(windows) { "wsasend" } else { "write" },
            ),
        ] {
            let error = io::Error::from_raw_os_error(code);
            let expected = format!(
                "{operation} tcp 127.0.0.1:12345->127.0.0.1:80: {syscall}: {}",
                crate::compat::io_text(&error)
            );
            let inner = Failure::at(phase, &context(), error);
            let outer = Failure::at(Phase::Headers, &context(), io::Error::other(inner));
            assert_eq!(outer.diagnostic().as_bytes(), expected.as_bytes());
        }
    }

    #[test]
    fn synthetic_socket_causes_do_not_acquire_raw_syscall_labels() {
        for (kind, message, expected) in [
            (io::ErrorKind::TimedOut, "i/o timeout", "i/o timeout"),
            (io::ErrorKind::UnexpectedEof, "short read", "unexpected EOF"),
        ] {
            let failure = Failure::at(Phase::Read, &context(), io::Error::new(kind, message));
            assert_eq!(
                failure.diagnostic().as_bytes(),
                format!("read tcp 127.0.0.1:12345->127.0.0.1:80: {expected}").as_bytes()
            );
        }
        let failure = Failure::at(
            Phase::Connect("127.0.0.1:80".parse().unwrap()),
            &context(),
            io::Error::new(io::ErrorKind::TimedOut, "i/o timeout"),
        );
        assert_eq!(
            failure.diagnostic().as_bytes(),
            b"dial tcp 127.0.0.1:80: i/o timeout"
        );
    }
}
