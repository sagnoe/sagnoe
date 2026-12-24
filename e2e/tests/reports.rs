mod support;
use support::visit;

async fn external_script(header: &'static str, disposition: &str) {
    let site = visit(
        header,
        "script-src 'self'; report-to halt9000",
        r#"<script src="{external}/tracker.js?secret=hidden"></script>"#,
        1,
    )
    .await;
    assert_eq!(site.script_ran, disposition == "report");
    let report = &site.reports[0];
    assert_eq!(report["project_id"], "shop");
    assert_eq!(report["type"], "csp-violation");
    assert_eq!(report["effectiveDirective"], "script-src-elem");
    assert_eq!(report["blockedURL"], site.external);
    assert_eq!(report["disposition"], disposition);
}

#[tokio::test]
async fn reports_external_script_without_blocking() {
    external_script("Content-Security-Policy-Report-Only", "report").await;
}

#[tokio::test]
async fn reports_blocked_external_script() {
    external_script("Content-Security-Policy", "enforce").await;
}

#[tokio::test]
async fn reports_both_inline_script_and_external_image() {
    let site = visit(
        "Content-Security-Policy",
        "script-src 'none'; img-src 'self'; report-to halt9000",
        r#"<script>window.secret = 'hidden'</script>
           <img src="{external}/pixel">"#,
        2,
    )
    .await;
    for (directive, blocked) in [
        ("script-src-elem", "inline"),
        ("img-src", site.external.as_str()),
    ] {
        assert!(
            site.reports.iter().any(|r| r["project_id"] == "shop"
                && r["type"] == "csp-violation"
                && r["effectiveDirective"] == directive
                && r["blockedURL"] == blocked
                && r["disposition"] == "enforce"),
            "{:?}",
            site.reports
        );
    }
}
