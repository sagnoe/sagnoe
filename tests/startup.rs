use std::{
    net::TcpStream,
    process::{Command, Stdio},
    time::{Duration, Instant},
};
#[test]
fn transport_policy() {
    let dir = std::env::temp_dir().join(format!("halt-test-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let db = dir.join("test.db");
    {
        let conn = duckdb::Connection::open(&db).unwrap();
        conn.execute_batch(include_str!("../tables/schema.sql"))
            .unwrap();
    }
    let launch = |addr: &str, tls: bool| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_halt9000"));
        cmd.env_remove("CERT")
            .env_remove("KEY")
            .env_remove("LISTEN_FDS")
            .env("DB", &db)
            .env("BIND", addr)
            .stderr(Stdio::piped());
        if tls {
            cmd.env("CERT", dir.join("missing.pem"))
                .env("KEY", dir.join("key.pem"));
        }
        cmd.spawn().unwrap()
    };
    for (addr, tls, expected) in [
        ("0.0.0.0:0", false, "Set CERT"),
        ("127.0.0.1:0", true, "NotFound"),
    ] {
        let mut child = launch(addr, tls);
        let until = Instant::now() + Duration::from_secs(3);
        while child.try_wait().unwrap().is_none() {
            if Instant::now() > until {
                child.kill().unwrap();
                panic!("unexpected server startup")
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let out = child.wait_with_output().unwrap();
        assert!(!out.status.success());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(expected),
            "{out:?}"
        );
    }
    let addr = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap();
    let mut child = launch(&addr.to_string(), false);
    let until = Instant::now() + Duration::from_secs(3);
    while TcpStream::connect(addr).is_err() {
        assert!(child.try_wait().unwrap().is_none());
        if Instant::now() > until {
            child.kill().unwrap();
            panic!("no listener")
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
