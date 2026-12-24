use super::*;
use std::process::Stdio;
use tokio::io::AsyncReadExt;

// A runtime driver starts one isolated collector per scenario. It signals readiness,
// forwards the collector's commit counts and exports DuckDB when stdin closes.
pub async fn start(db: &Path, site: &str, port: u16) -> Child {
    let driver = match std::env::var("HALT9000_TEST_RUNTIME").as_deref() {
        Ok("hetzner") => "../runtime/hetzner/browser.sh",
        Ok("kubernetes") => "../runtime/kubernetes/browser.sh",
        Err(std::env::VarError::NotPresent) => return https_collector(db, site, port).await,
        _ => panic!("unknown HALT9000_TEST_RUNTIME"),
    };
    let mut child = Command::new("bash")
        .arg(driver)
        .arg(db)
        .arg(site)
        .arg(port.to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut signal = [0; 6];
    let ready = child.stdout.as_mut().unwrap().read_exact(&mut signal);
    timeout(Duration::from_secs(180), ready)
        .await
        .expect("runtime startup timed out")
        .expect("runtime stopped before readiness");
    assert_eq!(&signal, b"ready\n");
    child
}

pub async fn stop(mut child: Child) {
    if child.stdin.take().is_none() {
        child.kill().await.unwrap();
        return;
    }
    let status = timeout(Duration::from_secs(90), child.wait())
        .await
        .expect("database export timed out")
        .unwrap();
    assert!(status.success(), "runtime export failed: {status}");
}
