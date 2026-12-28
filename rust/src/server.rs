//! Bounded HTTP/1.1 connection handling with graceful shutdown.

use std::{future::Future, io, sync::Arc, time::Duration};

use axum::{Router, body::Body};
use hyper::{Request, body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    server::graceful::GracefulShutdown,
};
use tokio::{net::TcpListener, sync::Semaphore, time};
use tower::ServiceExt;

use crate::proxy::PeerAddr;

/// Limits idle keep-alive time as well as slow request heads.
const HEADER_TIMEOUT: Duration = Duration::from_secs(10);
/// Kept below the 10 seconds that Docker waits before killing a container.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(8);
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(100);

/// Accepts connections until `shutdown` resolves, then lets active requests finish.
///
/// At most `max_connections` are open at once; further clients wait in the listen
/// backlog until a slot is free.
pub async fn serve(
    listener: TcpListener,
    app: Router,
    max_connections: usize,
    shutdown: impl Future<Output = ()>,
) -> io::Result<()> {
    let slots = Arc::new(Semaphore::new(max_connections));
    let graceful = GracefulShutdown::new();
    let mut http = http1::Builder::new();
    // A client may finish sending before it reads the response. Without `half_close`
    // that would cancel its request, possibly in the middle of a reveal.
    http.half_close(true)
        .timer(TokioTimer::new())
        .header_read_timeout(HEADER_TIMEOUT);
    tokio::pin!(shutdown);

    loop {
        let accept = async {
            let slot = Arc::clone(&slots).acquire_owned().await;
            (slot, listener.accept().await)
        };
        let (slot, accepted) = tokio::select! {
            () = &mut shutdown => break,
            accepted = accept => accepted,
        };
        let (stream, peer) = match accepted {
            Ok(connection) => connection,
            Err(error) => {
                // Usually descriptor exhaustion; retrying immediately would spin.
                tracing::error!(event = "accept_failed", %error);
                time::sleep(ACCEPT_RETRY_DELAY).await;
                continue;
            }
        };
        // Responses are small, so waiting to coalesce packets only adds latency.
        let _ = stream.set_nodelay(true);

        let app = app.clone();
        let service = service_fn(move |mut request: Request<Incoming>| {
            request.extensions_mut().insert(PeerAddr(peer.ip()));
            app.clone().oneshot(request.map(Body::new))
        });
        let connection = graceful.watch(http.serve_connection(TokioIo::new(stream), service));
        tokio::spawn(async move {
            // Errors here are client disconnects and malformed requests.
            let _ = connection.await;
            drop(slot);
        });
    }

    drop(listener);
    if time::timeout(SHUTDOWN_GRACE, graceful.shutdown())
        .await
        .is_err()
    {
        tracing::error!(event = "shutdown_timeout");
    }
    Ok(())
}
