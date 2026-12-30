mod dashboard;
mod http;
mod public;
mod report;
mod storage;
mod view;

use std::{env, net::SocketAddr, num::NonZeroU32};

fn max_rps(value: Option<&str>) -> Result<NonZeroU32, &'static str> {
    value
        .unwrap_or("1000000")
        .parse::<NonZeroU32>()
        .ok()
        .filter(|rate| rate.get() <= 1_000_000_000)
        .ok_or("MAX_RPS must be between 1 and 1000000000")
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::var("DB").unwrap_or_else(|_| "collector.duckdb".into());
    let requests_per_second = max_rps(env::var("MAX_RPS").ok().as_deref())?;
    let database = storage::open(&path)?;
    let app = http::router(database, requests_per_second)
        .into_make_service_with_connect_info::<SocketAddr>();

    let bind: SocketAddr = env::var("BIND")
        .unwrap_or("127.0.0.1:8080".into())
        .parse()?;
    let listener = match listenfd::ListenFd::from_env().take_tcp_listener(0)? {
        Some(fd) => fd,
        None => std::net::TcpListener::bind(bind)?,
    };
    listener.set_nonblocking(true)?;
    match (env::var_os("CERT"), env::var_os("KEY")) {
        (Some(cert), Some(key)) => {
            let tls = axum_server::tls_rustls::RustlsConfig::from_pem_file(cert, key).await?;
            axum_server::from_tcp_rustls(listener, tls)?
                .serve(app)
                .await?;
        }
        (None, None) if listener.local_addr()?.ip().is_loopback() => {
            axum::serve(tokio::net::TcpListener::from_std(listener)?, app).await?
        }
        _ => return Err("Set CERT and KEY for HTTPS".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests;
