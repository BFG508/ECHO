//! Command-line entry point.
#![forbid(unsafe_code)]

use std::{
    env, io,
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
    process::ExitCode,
    sync::Arc,
    time::Duration,
};

use echo_server::{
    app::{self, unix_now},
    config::{Config, ConfigError},
    server,
    store::{Store, StoreError},
};
use thiserror::Error;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::timeout,
};
use tracing_subscriber::{filter::Targets, layer::SubscriberExt, util::SubscriberInitExt};

const USAGE: &str = "usage: echo-server [serve | cleanup | healthcheck]";
const HEALTHCHECK_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Error)]
enum CommandError {
    #[error(transparent)]
    Config(#[from] ConfigError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("cannot listen on {0}: {1}")]
    Bind(SocketAddr, io::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("the server did not answer in time")]
    Unresponsive,
    #[error("the server reported a problem")]
    Unhealthy,
}

#[tokio::main]
async fn main() -> ExitCode {
    let command = env::args().nth(1);
    let (name, result) = match command.as_deref() {
        None | Some("serve") => ("Server", serve().await),
        Some("cleanup") => ("Cleanup", cleanup().await),
        Some("healthcheck") => ("Health check", healthcheck().await),
        Some(_) => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{name} failed: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn serve() -> Result<(), CommandError> {
    let config = Arc::new(Config::from_env()?);
    // Only this crate logs: dependencies cannot leak request data into the output.
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .json()
                .flatten_event(true)
                .with_target(false)
                .with_writer(io::stderr),
        )
        .with(Targets::new().with_target("echo_server", config.log_level))
        .init();
    if config.uses_public_secret() {
        tracing::warn!(
            event = "insecure_configuration",
            setting = "ECHO_RATE_LIMIT_SECRET",
            reason = "the value is published in the ECHO repository"
        );
    }

    let store = open_store(&config).await?;
    let listener = TcpListener::bind(config.bind_address)
        .await
        .map_err(|error| CommandError::Bind(config.bind_address, error))?;
    tracing::info!(
        event = "server_started",
        address = %listener.local_addr()?,
        environment = config.environment,
        version = app::VERSION,
    );
    let router = app::router(Arc::clone(&config), store.clone());
    server::serve(listener, router, config.max_connections, shutdown_signal()).await?;
    store.close().await;
    tracing::info!(event = "server_stopped");
    Ok(())
}

async fn cleanup() -> Result<(), CommandError> {
    let store = open_store(&Config::from_env()?).await?;
    let removed = store.cleanup(unix_now()?).await?;
    store.close().await;
    println!(
        "ECHO cleanup complete: {} expired echo(es), {} stale rate-limit bucket(s) removed.",
        removed.echoes, removed.rate_limits
    );
    Ok(())
}

/// Probes the local server so that container images need no HTTP client.
async fn healthcheck() -> Result<(), CommandError> {
    let mut address = Config::from_env()?.bind_address;
    if address.ip().is_unspecified() {
        address.set_ip(if address.is_ipv4() {
            Ipv4Addr::LOCALHOST.into()
        } else {
            Ipv6Addr::LOCALHOST.into()
        });
    }
    let probe = async {
        let mut stream = TcpStream::connect(address).await?;
        let request =
            format!("GET /api/health HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).await?;
        let mut status = [0; 12];
        stream.read_exact(&mut status).await?;
        Ok::<_, io::Error>(status)
    };
    let status = timeout(HEALTHCHECK_TIMEOUT, probe)
        .await
        .map_err(|_| CommandError::Unresponsive)??;
    if &status == b"HTTP/1.1 200" {
        Ok(())
    } else {
        Err(CommandError::Unhealthy)
    }
}

async fn open_store(config: &Config) -> Result<Store, StoreError> {
    Store::open(
        &config.database_path,
        config.database_busy_timeout,
        &config.rate_limit_secret,
    )
    .await
}

/// Resolves on Ctrl+C or, on Unix, when a service manager asks the process to stop.
async fn shutdown_signal() {
    let interrupt = async {
        if tokio::signal::ctrl_c().await.is_err() {
            std::future::pending::<()>().await;
        }
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                () = interrupt => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    interrupt.await;
}
