//! Native dashboard handler and bounded loopback HTTP/1 server.
use crate::{assets, document};
use axum::{
    Router,
    body::Body,
    extract::State,
    http::{Request, Response},
    routing::any,
};
use filelock_rs::filelock;
use http_body_util::BodyExt;
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    service::TowerToHyperService,
};
use std::{
    fs::{self, OpenOptions},
    future::Future,
    io::{self, Write},
    net::SocketAddr,
    path::Path,
    sync::Arc,
    time::Duration,
};
use store_rs::store::{DirStatus, Store};
use tokio::{
    net::TcpListener,
    sync::{Mutex, watch},
    task::JoinSet,
};

pub(crate) const LIMIT: usize = 1 << 20;
pub(crate) type Reply = Response<Body>;
// SAFETY: unsafe-inline is the original CSP string; this declaration contains no unsafe Rust.
pub(crate) const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; frame-ancestors 'none'";

/// One token and mutation lock per dashboard process.
pub struct Dashboard {
    store: Store,
    token: String,
    mutations: Mutex<()>,
}
impl Dashboard {
    pub fn new(store: Store, token: String) -> Self {
        Self {
            store,
            token,
            mutations: Mutex::new(()),
        }
    }
    pub fn router(self: Arc<Self>) -> Router {
        Router::new().fallback(any(handle)).with_state(self)
    }

    fn api(&self, method: &str, path: &str, query: &str, body: &[u8]) -> Result<Reply, Vec<u8>> {
        if path == "/api/directories" && method == "GET" {
            return self
                .store
                .list()
                .map_err(store_error)
                .and_then(|records| document::encode(&records));
        }
        if path != "/api/document" {
            return Ok(error(404, b"not found"));
        }
        if method == "GET" {
            let dir = document::query_dir(query);
            absolute(&dir)?;
            let info = self.store.inspect(&dir).map_err(store_error)?;
            let data = info.snapshot.unwrap_or_default();
            return document::encode(&document::Document {
                dir,
                content: config_rs::port::json::text(&data).0,
                revision: store_rs::store::compute_hash(&data),
                status: info.status.as_str().into(),
            });
        }
        if !matches!(method, "PUT" | "POST" | "DELETE") {
            return Ok(error(405, b"method not allowed"));
        }
        let doc = document::decode(body)?;
        absolute(&doc.dir)?;
        let dir = Path::new(&doc.dir);
        let path = dir.join(".cronrc");
        let info = self.store.inspect(dir).map_err(store_error)?;
        if store_rs::store::compute_hash(info.snapshot.as_deref().unwrap_or_default())
            != doc.revision
        {
            return Ok(error(409, b"file changed; reload before saving"));
        }
        match method {
            "POST" => match doc.status.as_str() {
                "allowed" => {
                    self.store.allow(dir).map_err(store_error)?;
                }
                "denied" => self.store.deny(dir).map_err(store_error)?,
                _ => return Err(b"expected allowed or denied status".to_vec()),
            },
            "DELETE" => {
                regular(&path)?;
                self.store.deny(dir).map_err(store_error)?;
                at(fs::remove_file(&path), "remove", &path)?;
            }
            _ => {
                cronrc_rs::port::native::parse(doc.content.as_bytes(), &path)
                    .map_err(String::into_bytes)?;
                if matches!(info.status, DirStatus::MissingCronrc | DirStatus::Orphan) {
                    let mut options = OpenOptions::new();
                    options.create_new(true).write(true);
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::OpenOptionsExt;
                        options.mode(0o600);
                    }
                    let file = at(options.open(&path), "open", &path)?;
                    write_close(file, &path, doc.content.as_bytes())?;
                } else {
                    let mode = regular(&path)?.permissions();
                    let file = at(
                        tempfile::Builder::new()
                            .prefix(".cronrc-dashboard-")
                            .tempfile_in(dir),
                        "open",
                        dir,
                    )?;
                    let (file, temporary) = file.into_parts();
                    write_close(file, &temporary, doc.content.as_bytes())?;
                    at(fs::set_permissions(&temporary, mode), "chmod", &temporary)?;
                    fs::rename(&temporary, &path).map_err(|e| rename_at(&temporary, &path, e))?;
                }
            }
        }
        Ok(response(
            200,
            "application/json",
            b"{\"ok\":true}\n".to_vec(),
        ))
    }
}
fn absolute(dir: &str) -> Result<(), Vec<u8>> {
    if Path::new(dir).is_absolute() {
        Ok(())
    } else {
        Err(b"directory must be absolute".to_vec())
    }
}
fn regular(path: &Path) -> Result<fs::Metadata, Vec<u8>> {
    let info = at(fs::symlink_metadata(path), "lstat", path)?;
    if info.is_file() {
        Ok(info)
    } else {
        Err(b"cronrc must be a regular file".to_vec())
    }
}
fn close(file: fs::File, path: &Path) -> Result<(), Vec<u8>> {
    let mut file = filelock::LockFile::from_file(file, path);
    file.close().map_err(lock_error)
}
fn write_close(mut file: fs::File, path: &Path, bytes: &[u8]) -> Result<(), Vec<u8>> {
    let written = at(file.write_all(bytes), "write", path);
    let closed = close(file, path);
    match (written, closed) {
        (Err(write), Err(close)) => Err([write, b"\n".to_vec(), close].concat()),
        (Err(error), _) | (_, Err(error)) => Err(error),
        _ => Ok(()),
    }
}
fn store_error(error: store_rs::store::Error) -> Vec<u8> {
    error.error_bytes()
}

#[cfg(test)]
#[path = "../tests/support/errors.rs"]
mod tests;
fn lock_error(error: filelock::Error) -> Vec<u8> {
    error.error_bytes()
}
fn at<T>(result: io::Result<T>, op: &'static str, path: &Path) -> Result<T, Vec<u8>> {
    result.map_err(|error| io_at(op, path, error))
}
fn io_at(op: &'static str, path: &Path, error: io::Error) -> Vec<u8> {
    filelock::Error::Path {
        operation: op,
        path: path.into(),
        error: Box::new(filelock::Error::Os(error)),
    }
    .error_bytes()
}
fn rename_at(from: &Path, to: &Path, error: io::Error) -> Vec<u8> {
    [
        b"rename ",
        from.as_os_str().as_encoded_bytes(),
        b" ",
        to.as_os_str().as_encoded_bytes(),
        b": ",
        &filelock::Error::Os(error).error_bytes(),
    ]
    .concat()
}
pub(crate) fn response(code: u16, content_type: &str, bytes: Vec<u8>) -> Reply {
    let mut response = Response::new(Body::from(bytes));
    // INFALLIBLE: all status codes and MIME types are static HTTP literals.
    *response.status_mut() = axum::http::StatusCode::from_u16(code).expect("valid status");
    response.headers_mut().insert(
        "content-type",
        content_type.parse().expect("valid MIME type"),
    );
    response
}
pub(crate) fn error(code: u16, message: &[u8]) -> Reply {
    response(code, "text/plain; charset=utf-8", [message, b"\n"].concat())
}
pub(crate) fn header<'a>(request: &'a Request<Body>, name: &str) -> &'a str {
    request
        .headers()
        .get(name)
        .and_then(|s| s.to_str().ok())
        .unwrap_or("")
}
async fn body(request: Request<Body>) -> Result<Vec<u8>, Vec<u8>> {
    let mut incoming = request.into_body();
    let mut bytes = Vec::new();
    while let Some(frame) = incoming.frame().await {
        let frame = frame.map_err(|e| e.to_string().into_bytes())?;
        if let Some(data) = frame.data_ref() {
            bytes.extend_from_slice(&data[..data.len().min(LIMIT + 1 - bytes.len())]);
            if document::complete(&bytes[..bytes.len().min(LIMIT)]) {
                return Ok(bytes[..bytes.len().min(LIMIT)].to_vec());
            }
            if bytes.len() > LIMIT {
                return Err(b"http: request body too large".to_vec());
            }
        }
    }
    Ok(bytes)
}
async fn handle(State(state): State<Arc<Dashboard>>, request: Request<Body>) -> Reply {
    let method = request.method().to_string();
    let path = request.uri().path().to_owned();
    let query = request.uri().query().unwrap_or("").to_owned();
    let mut reply = if let Some(redirect) = assets::canonical(&path, &query, &method) {
        redirect
    } else if !path.starts_with("/api/") {
        assets::serve(&request)
    } else {
        let mut reply = if header(&request, "x-dashboard-token") != state.token {
            error(401, b"unauthorized")
        } else if !header(&request, "origin").is_empty()
            && header(&request, "origin") != format!("http://{}", header(&request, "host"))
        {
            error(403, b"foreign origin")
        } else {
            let _serial = state.mutations.lock().await;
            let bytes = if path == "/api/document"
                && matches!(method.as_str(), "PUT" | "POST" | "DELETE")
            {
                body(request).await
            } else {
                Ok(Vec::new())
            };
            match bytes {
                Err(message) => error(400, &message),
                Ok(bytes) => {
                    let state = Arc::clone(&state);
                    match tokio::task::spawn_blocking(move || {
                        state.api(&method, &path, &query, &bytes)
                    })
                    .await
                    {
                        Ok(Ok(reply)) => reply,
                        Ok(Err(message)) => error(400, &message),
                        Err(_) => error(500, b"internal server error"),
                    }
                }
            }
        };
        reply.headers_mut().insert(
            "cache-control",
            axum::http::HeaderValue::from_static("no-store"),
        );
        reply
    };
    reply.headers_mut().insert(
        "x-content-type-options",
        axum::http::HeaderValue::from_static("nosniff"),
    );
    reply.headers_mut().insert(
        "referrer-policy",
        axum::http::HeaderValue::from_static("no-referrer"),
    );
    reply.headers_mut().insert(
        "content-security-policy",
        axum::http::HeaderValue::from_static(CSP),
    );
    reply
}

/// A loopback listener owns all connection tasks and a five-second shutdown bound.
pub struct Server {
    listener: TcpListener,
    dashboard: Arc<Dashboard>,
    url: String,
}
impl Server {
    pub async fn bind(store: Store, port: u16) -> io::Result<Self> {
        let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
        let mut random = [0; 20];
        getrandom::fill(&mut random).map_err(io::Error::other)?;
        let token = data_encoding::BASE32_NOPAD.encode(&random);
        let url = format!("http://{}/#{token}", listener.local_addr()?);
        Ok(Self {
            listener,
            dashboard: Arc::new(Dashboard::new(store, token)),
            url,
        })
    }
    pub fn url(&self) -> &str {
        &self.url
    }
    pub fn write_url(&self, output: &mut impl Write) -> io::Result<()> {
        writeln!(output, "url: {}", self.url)?;
        output.flush()
    }
    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }
    pub async fn serve(self, shutdown: impl Future<Output = ()>) -> io::Result<()> {
        let router = self.dashboard.router();
        let mut tasks = JoinSet::new();
        let (stop, _) = watch::channel(false);
        tokio::pin!(shutdown);
        let result = loop {
            tokio::select! {
                () = &mut shutdown => break Ok(()),
                accepted = self.listener.accept() => {
                    let (stream, _) = match accepted { Ok(pair) => pair, Err(error) => break Err(error) };
                    let service = TowerToHyperService::new(router.clone()); let mut stopping = stop.subscribe();
                    tasks.spawn(async move {
                        let mut builder = hyper::server::conn::http1::Builder::new();
                        builder.timer(TokioTimer::new()).header_read_timeout(Duration::from_secs(5));
                        let connection = builder.serve_connection(TokioIo::new(stream), service); tokio::pin!(connection);
                        tokio::select! { _ = &mut connection => (), _ = stopping.changed() => { connection.as_mut().graceful_shutdown(); let _ = connection.await; } }
                    });
                }
                Some(_) = tasks.join_next(), if !tasks.is_empty() => (),
            }
        };
        drop(self.listener);
        let _ = stop.send(true);
        if tokio::time::timeout(Duration::from_secs(5), async {
            while tasks.join_next().await.is_some() {}
        })
        .await
        .is_err()
        {
            tasks.abort_all();
            while tasks.join_next().await.is_some() {}
        }
        result
    }
}
