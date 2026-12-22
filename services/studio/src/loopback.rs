//! Shared, bounded HTTP/1 transport for local Studio services.
use anyhow::Result;
use axum::{
    body::Body,
    http::{Request, Response},
};
use hyper::{body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{convert::Infallible, sync::Arc, time::Duration};
use tokio::{net::TcpListener, sync::Semaphore};
use tokio_io_timeout::TimeoutStream;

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
    let slots = Arc::new(Semaphore::new(limit));
    let handler = Arc::new(handler);
    loop {
        let permit = Arc::clone(&slots).acquire_owned().await?;
        let (socket, _) = listener.accept().await?;
        let handler = Arc::clone(&handler);
        tokio::spawn(async move {
            let _permit = permit;
            let timeout = Duration::from_secs(20);
            let mut socket = TimeoutStream::new(socket);
            socket.set_read_timeout(Some(timeout));
            socket.set_write_timeout(Some(timeout));
            let io = TokioIo::new(Box::pin(socket));
            let service = service_fn(move |req| {
                let handler = Arc::clone(&handler);
                async move { Ok::<_, Infallible>(handler(req).await) }
            });
            let _ = http1::Builder::new()
                .keep_alive(false)
                .timer(TokioTimer::new())
                .header_read_timeout(timeout)
                .serve_connection(io, service)
                .await;
        });
    }
}
