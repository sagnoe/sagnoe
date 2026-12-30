use duckdb::Connection;
use std::{net::TcpListener, path::Path, process::Stdio, time::Duration};
use tokio::{
    process::{Child, Command},
    time::{sleep, timeout},
};

pub mod runtime;

pub fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

pub async fn wait_ready(child: &mut Child, port: u16) {
    timeout(Duration::from_secs(10), async {
        while tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_err()
        {
            assert!(
                child.try_wait().unwrap().is_none(),
                "process exited before listening on {port}"
            );
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .expect("listener failed to start");
}

pub fn prepare_database(db: &Path, site: &str) {
    let conn = Connection::open(db).unwrap();
    conn.execute_batch(include_str!("../../tables/schema.sql"))
        .unwrap();
    conn.execute("INSERT INTO projects VALUES ('shop', ?)", [site])
        .unwrap();
    conn.execute_batch("CHECKPOINT").unwrap();
}

pub fn collector(db: &Path, port: u16) -> Command {
    let mut cmd = Command::new(
        std::env::var_os("COLLECTOR").unwrap_or_else(|| "../target/debug/halt9000".into()),
    );
    cmd.env("DB", db)
        .env("BIND", format!("127.0.0.1:{port}"))
        .env_remove("CERT")
        .env_remove("KEY")
        .env_remove("LISTEN_FDS")
        .env_remove("LOG_COUNTS")
        .kill_on_drop(true);
    cmd
}

pub async fn https_collector(db: &Path, site: &str, port: u16) -> Child {
    prepare_database(db, site);
    let mut child = collector(db, port)
        .env("CERT", "fixtures/cert.pem")
        .env("KEY", "fixtures/key.pem")
        .env("LOG_COUNTS", "1")
        .env(
            "DASHBOARD_USERS",
            include_str!("../fixtures/dashboard.json"),
        )
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    wait_ready(&mut child, port).await;
    child
}
