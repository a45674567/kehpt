//! Bounded HTTP/1 for local services. Only an authenticated TLS listener
//! may bind outside the loopback interface.
use anyhow::{Result, ensure};
use axum::{
    body::Body,
    http::{Request, Response},
};
use hyper::{body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::{net::TcpListener, sync::Semaphore};
use tokio_io_timeout::TimeoutStream;
use tokio_rustls::TlsAcceptor;

fn bound(s: &str) -> Option<u64> {
    if s.is_empty() || s.len() > 20 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(u64::try_from(s.parse::<u128>().ok()?).unwrap_or(u64::MAX))
}

pub fn interval(range: &str, size: u64) -> Option<(u64, u64)> {
    let (lo, hi) = range.strip_prefix("bytes=")?.split_once('-')?;
    let (start, stop) = if lo.is_empty() {
        (size.saturating_sub(bound(hi)?), size)
    } else {
        (
            bound(lo)?,
            if hi.is_empty() {
                size
            } else {
                bound(hi)?.saturating_add(1).min(size)
            },
        )
    };
    (start < stop).then_some((start, stop))
}

pub async fn accept<F, Fut>(listener: TcpListener, limit: usize, handler: F) -> Result<()>
where
    F: Fn(Request<Incoming>) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Response<Body>> + Send + 'static,
{
    listen(listener, limit, None, false, handler).await
}

pub async fn listen<F, Fut>(
    listener: TcpListener,
    limit: usize,
    tls: Option<TlsAcceptor>,
    reuse: bool,
    handler: F,
) -> Result<()>
where
    F: Fn(Request<Incoming>) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Response<Body>> + Send + 'static,
{
    ensure!(
        listener.local_addr()?.ip().is_loopback() || tls.is_some(),
        "Private sync requires TLS"
    );
    let slots = Arc::new(Semaphore::new(limit));
    let handler = Arc::new(handler);
    loop {
        let permit = Arc::clone(&slots).acquire_owned().await?;
        let (socket, _) = listener.accept().await?;
        let handler = Arc::clone(&handler);
        let tls = tls.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let timeout = Duration::from_secs(20);
            let _ = socket.set_nodelay(true);
            if let Some(tls) = tls {
                if let Ok(Ok(stream)) = tokio::time::timeout(timeout, tls.accept(socket)).await {
                    connection(stream, handler, reuse).await;
                }
            } else {
                connection(socket, handler, reuse).await;
            }
        });
    }
}

async fn connection<S, F, Fut>(stream: S, handler: Arc<F>, reuse: bool)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    F: Fn(Request<Incoming>) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Response<Body>> + Send + 'static,
{
    let timeout = Duration::from_secs(20);
    let mut socket = TimeoutStream::new(stream);
    socket.set_read_timeout(Some(timeout));
    socket.set_write_timeout(Some(timeout));
    let io = TokioIo::new(Box::pin(socket));
    let service = service_fn(move |req| {
        let handler = Arc::clone(&handler);
        async move { Ok::<_, Infallible>(handler(req).await) }
    });
    let _ = http1::Builder::new()
        .keep_alive(reuse)
        .timer(TokioTimer::new())
        .header_read_timeout(timeout)
        .serve_connection(io, service)
        .await;
}
