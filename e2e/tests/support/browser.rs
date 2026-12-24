use super::*;
use serde_json::json;
use std::fs;
use thirtyfour::prelude::*;

fn firefox(dir: &Path) -> Value {
    let profile = dir.join("profile");
    fs::create_dir(&profile).unwrap();
    let db = format!("sql:{}", profile.display());
    for args in [
        vec!["-N", "--empty-password"],
        vec!["-A", "-n", "fixture", "-t", "C,,", "-i", "ca.pem"],
    ] {
        assert!(
            std::process::Command::new("certutil")
                .current_dir("fixtures")
                .args(["-d", &db])
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
    json!({"browserName":"firefox", "moz:firefoxOptions":{
        "args":["-headless","-profile",profile],
        "prefs":{"network.proxy.type":0,"dom.reporting.delivering.timeout":100}
    }})
}

pub async fn launch(dir: &Path) -> (Child, WebDriver) {
    let pin = include_str!("../../fixtures/spki.txt").trim();
    let browser = std::env::var("BROWSER").unwrap_or_else(|_| "firefox".into());
    let port = free_port();
    let (binary, args, mut caps, options) = match browser.as_str() {
        "firefox" => (
            "geckodriver",
            vec![
                "--port".into(),
                port.to_string(),
                "--marionette-port".into(),
                free_port().to_string(),
            ],
            firefox(dir),
            "moz:firefoxOptions",
        ),
        "chrome" => (
            "chromedriver",
            vec![format!("--port={port}")],
            json!({
                "browserName":"chrome","goog:chromeOptions":{
                    "args":["--headless","--short-reporting-delay","--no-proxy-server",
                        format!("--ignore-certificate-errors-spki-list={pin}")],
                    "excludeSwitches":["disable-background-networking"]
                }
            }),
            "goog:chromeOptions",
        ),
        _ => panic!("BROWSER must be firefox or chrome"),
    };
    if let Ok(path) = std::env::var("BROWSER_BIN") {
        caps[options]["binary"] = json!(path);
    }
    let mut driver = Command::new(binary)
        .args(args)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    wait_ready(&mut driver, port).await;
    let client = WebDriver::new(
        format!("http://127.0.0.1:{port}"),
        caps.as_object().unwrap().clone(),
    )
    .await
    .unwrap();
    (driver, client)
}
