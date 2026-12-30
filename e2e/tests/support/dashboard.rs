use super::{browser, free_port, runtime};
use std::time::Duration;
use thirtyfour::{components::SelectElement, prelude::*};
use tokio::time::{sleep, timeout};

// One installed collector and browser per run. Each scenario opens its own URL.
#[tokio::test]
async fn dashboard() {
    let dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let db = dir.path().join("dashboard.duckdb");
    let child = runtime::start(&db, "https://shop.test", port).await;
    let (_driver, client) = browser::launch(dir.path()).await;
    let base = format!("https://127.0.0.1:{port}");
    let result = scenarios(&client, &base).await;
    let quit = client.quit().await;
    runtime::stop(child).await;
    result.unwrap();
    quit.unwrap();
}

async fn scenarios(b: &WebDriver, base: &str) -> WebDriverResult<()> {
    b.set_window_rect(0, 0, 1440, 1000).await?;
    b.goto(base).await?;
    wait(b,"document.querySelector('#flow svg') && document.querySelector('h1').textContent.includes('website')").await?;
    flow_label(b, "shop.test").await?;
    wait(b,"location.pathname==='/' && location.search.includes('site=') && document.querySelector('#flow').textContent.includes('/products')").await?;
    click(b, "a[href='/demo']").await?;
    wait(b, "document.querySelectorAll('#results svg').length === 4").await?;
    keyboard(b, base).await?;
    themes(b, base).await?;
    insights(b, base).await?;
    filters(b).await?;
    dimensions(b, base).await?;
    charts(b, base).await?;
    history(b, base).await?;
    polling(b, base).await?;
    Ok(())
}

async fn wait(b: &WebDriver, check: &str) -> WebDriverResult<()> {
    let script = format!("return Boolean({check})");
    timeout(Duration::from_secs(15), async {
        loop {
            if b.execute(&script, vec![]).await?.json() == true {
                return Ok(());
            }
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .map_err(|_| WebDriverError::Timeout(format!("Dashboard timed out waiting for {check}")))?
}

async fn click(b: &WebDriver, css: &str) -> WebDriverResult<()> {
    b.find(By::Css(css)).await?.click().await
}

async fn select(b: &WebDriver, name: &str, value: &str) -> WebDriverResult<()> {
    let field = b.find(By::Css(format!("select[name='{name}']"))).await?;
    SelectElement::new(&field)
        .await?
        .select_by_value(value)
        .await?;
    wait(b,&format!("new URL(location).searchParams.get('{name}') === '{value}' && document.querySelector('#timeline svg')")).await
}

async fn insights(b: &WebDriver, base: &str) -> WebDriverResult<()> {
    b.goto(format!("{base}/demo?refresh=0&range=day")).await?;
    wait(b,r#"
        !document.querySelector('#results').textContent.includes('●') &&
        ['flow','timeline','types','hosts'].every(id=>Array.from(document.querySelectorAll('#'+id+' image')).some(img=>img.href.baseVal.includes('?color='))) &&
        document.querySelector('a[aria-expanded] img[src^="/icons/"]').naturalWidth>0 &&
        Array.from(document.querySelectorAll('#filters select,#refresh select')).every(field=>{
            const style=getComputedStyle(field);
            return parseFloat(style.paddingRight)>=36 && style.backgroundImage.includes('/icons/chevron')
        })
    "#).await?;
    wait(
        b,
        "['types','hosts'].every(id=>document.getElementById(id).textContent.includes('%'))",
    )
    .await?;
    for mode in ["light", "dark"] {
        set_theme(b, mode).await?;
        contrast(b).await?;
    }
    b.delete_cookie("noe-theme").await?;
    b.refresh().await?;
    click(b, "#filter-menu").await?;
    wait(b, "document.querySelector('#extra:popover-open') && document.querySelector('#field-site').clientWidth>120").await?;
    click(b, "#filter-menu").await?;
    wait(b,"!document.querySelector('#insights') && document.querySelector('header').textContent.includes('Demo project')").await?;
    drill_down(b).await?;
    providers(b).await?;
    b.goto(format!("{base}/demo")).await
}

async fn drill_down(b: &WebDriver) -> WebDriverResult<()> {
    flow_label(b, "Media hosting").await?;
    wait(b,"location.search.includes('provider=Media') && document.querySelector('#flow').textContent.includes('cdn.test') && document.querySelector('#flow').textContent.includes('photos.example')").await?;
    flow_label(b, "shop.test").await?;
    wait(b,"location.search.includes('site=') && document.querySelector('#flow').textContent.includes('/products')").await?;
    flow_label(b, "/products").await?;
    wait(b,"location.search.includes('document=') && !document.querySelector('#flow').textContent.includes('news.example')").await?;
    b.refresh().await?;
    wait(b,r#"document.querySelector('#flow svg') && document.querySelector('a[aria-label^="Remove Page"]')"#).await?;
    b.find(By::LinkText("Clear all filters"))
        .await?
        .click()
        .await?;
    wait(
        b,
        "!location.search.includes('document=') && document.querySelector('#flow svg')",
    )
    .await?;
    Ok(())
}

async fn providers(b: &WebDriver) -> WebDriverResult<()> {
    click(b, "header a[href*='panel=providers']").await?;
    wait(
        b,
        "document.querySelector('#providers time')?.textContent && !document.querySelector('#filters, #flow, #providers a[download]')",
    )
    .await?;
    let field = b
        .find(By::Css("form[data-provider='Payments'] input"))
        .await?;
    field.send_keys("Checkout payments").await?;
    click(b, "form[data-provider='Payments'] button").await?;
    wait(
        b,
        "document.querySelector('#providers').textContent.includes('Saved')",
    )
    .await?;
    b.refresh().await?;
    wait(b,r#"document.querySelector("form[data-provider='Payments'] input").value==='Checkout payments'"#).await?;
    click(b, "#providers a[href*='source=https%3A%2F%2Fchat.example']").await?;
    wait(b,r#"document.querySelector('#flow svg') && ['/widget.js','/support','Support policy',"script-src 'self'"].every(t=>document.querySelector('#resource').textContent.includes(t))"#).await?;
    click(b, "#resource a[href*='document=']").await?;
    wait(b,"location.search.includes('document=') && document.querySelector('#flow').textContent.includes('/support')").await?;
    Ok(())
}

async fn flow_label(b: &WebDriver, text: &str) -> WebDriverResult<()> {
    wait(b, "document.querySelector('#flow svg')?.clientHeight===document.querySelector('#flow').clientHeight && !document.querySelector('.htmx-settling')").await?;
    // The site label is drawn after an initiator with the same name.
    let xpath = format!(
        "(//*[@id='flow']//*[local-name()='text' and normalize-space(.)='{text}'])[last()]"
    );
    b.query(By::XPath(xpath)).first().await?.click().await
}

async fn filters(b: &WebDriver) -> WebDriverResult<()> {
    select(b, "refresh", "5").await?;
    click(b, "button[popovertarget]").await?;
    select(b, "site", "https://help.test").await?;
    select(b, "status", "Blocked").await?;
    wait(
        b,
        r#"
        document.querySelector('#flow image')?.getBoundingClientRect().width > 0 &&
        document.querySelector('a[aria-expanded] img[src="/shield.svg"]')?.naturalWidth > 0
    "#,
    )
    .await?;
    wait(b,"!document.querySelector('#results').textContent.includes('shop.test') && !document.querySelector('#types').textContent.includes('Images')").await?;
    click(b, "a[aria-label^='Remove Site']").await?;
    wait(
        b,
        "!location.search.includes('site=') && location.search.includes('status=Blocked')",
    )
    .await?;
    select(b, "status", "Reported").await?;
    wait(
        b,
        "!document.querySelector('#flow image[href$=\"shield.svg\"]') && !document.querySelector('a[aria-expanded] img[src=\"/shield.svg\"]')",
    )
    .await?;
    let search = b.find(By::Css("input[type=search]")).await?;
    search.send_keys("absent & café").await?;
    search.send_keys(Key::Enter).await?;
    wait(b,"new URL(location).searchParams.get('q')==='absent & café' && document.querySelector('#flow').textContent.includes('No matching reports') && !document.querySelector('a[aria-expanded]')").await?;
    b.find(By::LinkText("Clear all filters"))
        .await?
        .click()
        .await?;
    wait(b,"location.search==='?project=Northstar&refresh=5' && document.querySelector('#flow svg') && !document.querySelector('input[type=search]').value").await
}

async fn dimensions(b: &WebDriver, base: &str) -> WebDriverResult<()> {
    b.goto(format!("{base}/demo?refresh=0")).await?;
    select(b, "range", "today").await?;
    for (field, value) in [
        ("kind", "Images"),
        ("by", "https://static.test"),
        ("source", "https://cdn.test"),
    ] {
        click(b, "button[popovertarget]").await?;
        select(b, field, value).await?;
    }
    wait(b,r#"
        document.querySelectorAll('a[aria-label^="Remove "]').length===4 &&
        document.querySelector('#flow').textContent.includes('product.webp') &&
        document.querySelector('#hosts').textContent.includes('cdn.test') &&
        !document.querySelector('#timeline').textContent.includes('Scripts') &&
        [...document.querySelectorAll('a[aria-expanded]')].every(row=>row.textContent.includes('cdn.test'))
    "#).await?;
    click(b, "a[aria-label^='Remove Requested by']").await?;
    wait(
        b,
        "!location.search.includes('by=') && location.search.includes('source=')",
    )
    .await?;
    click(b, "a[aria-label^='Remove File type']").await?;
    wait(
        b,
        "!location.search.includes('kind=') && location.search.includes('range=today')",
    )
    .await?;
    click(b, "a[aria-label^='Remove Time']").await?;
    wait(
        b,
        "!location.search.includes('range=') && location.search.includes('source=')",
    )
    .await
}

async fn charts(b: &WebDriver, base: &str) -> WebDriverResult<()> {
    b.goto(format!("{base}/demo?refresh=0")).await?;
    for (selector, label, expected) in [
        ("flow", "chat.example", "source=https%3A%2F%2Fchat.example"),
        ("flow", "chat.example/widget.js", "path=%2Fwidget.js"),
        ("types", "Scripts", "kind=Scripts"),
    ] {
        let xpath =
            format!("//*[@id='{selector}']//*[local-name()='text' and contains(.,'{label}')]");
        b.query(By::XPath(xpath)).first().await?.click().await?;
        wait(
            b,
            &format!(
                "location.search.includes('{expected}') && document.querySelector('#flow svg')"
            ),
        )
        .await?;
    }
    click(b, "a[aria-label^='Remove Requested from']").await?;
    wait(b,"!location.search.includes('source=') && !location.search.includes('path=') && location.search.includes('kind=Scripts')").await?;
    b.find(By::LinkText("Clear all filters"))
        .await?
        .click()
        .await?;
    wait(
        b,
        "!location.search.includes('kind=') && document.querySelector('#hosts svg')",
    )
    .await?;
    b.find(By::XPath(
        "//*[@id='hosts']//*[local-name()='text' and contains(.,'pay.test')]",
    ))
    .await?
    .click()
    .await?;
    wait(b,"location.search.includes('source=https%3A%2F%2Fpay.test') && document.querySelector('#flow').textContent.includes('checkout.js')").await?;
    select(b, "range", "day").await?;
    // Empty hours have zero-height paths. Click the tallest bar, away from the legend.
    let bar = b.execute(r#"
        const bars = [...document.querySelectorAll('#timeline svg path[fill]:not([fill="none"])')];
        return bars.sort((a,b) => b.getBoundingClientRect().height - a.getBoundingClientRect().height)[0];
    "#,vec![]).await?.element()?;
    bar.click().await?;
    wait(b,"/^\\d+$/.test(new URL(location).searchParams.get('range')) && location.search.includes('kind=Scripts')").await
}

async fn history(b: &WebDriver, base: &str) -> WebDriverResult<()> {
    b.goto(format!("{base}/demo?range=day&refresh=0")).await?;
    click(b, "a[href*='sort=asc']").await?;
    wait(b, "location.search.includes('sort=asc')").await?;
    b.find(By::LinkText("Next →")).await?.click().await?;
    wait(b, "location.search.includes('page=1')").await?;
    click(b, "a[aria-expanded=false]").await?;
    wait(
        b,
        "location.search.includes('group=') && document.querySelector('pre')",
    )
    .await?;
    restore_bookmark(b).await?;
    click(b, "a[aria-expanded=true]").await?;
    wait(b, "!location.search.includes('group=')").await?;
    b.find(By::LinkText("← Previous")).await?.click().await?;
    wait(
        b,
        "!location.search.includes('page=') && location.search.includes('sort=asc')",
    )
    .await
}

async fn polling(b: &WebDriver, base: &str) -> WebDriverResult<()> {
    b.goto(format!("{base}/demo?status=Blocked&range=day&refresh=0"))
        .await?;
    select(b, "refresh", "5").await?;
    let url = b.current_url().await?;
    let old = b.find(By::Id("results")).await?;
    b.execute("document.querySelector('#results a').focus()", vec![])
        .await?;
    sleep(Duration::from_secs(6)).await;
    assert!(
        old.is_present().await?,
        "polling interrupted keyboard navigation"
    );
    b.find(By::Id("query")).await?.click().await?;
    old.wait_until().stale().await?;
    wait(b,"document.querySelectorAll('#results svg').length===4 && document.querySelector('#flow image') && !document.querySelector('#flow').textContent.includes('shop.test')").await?;
    assert_eq!(b.current_url().await?, url);
    select(b, "refresh", "0").await?;
    let paused = b.find(By::Id("results")).await?;
    sleep(Duration::from_secs(6)).await;
    assert!(paused.is_present().await?);
    click(b, "button[aria-label='Refresh now']").await?;
    paused.wait_until().stale().await?;
    wait(b,"location.search.includes('status=Blocked') && location.search.includes('refresh=0') && document.querySelector('#flow image')").await
}

async fn restore_bookmark(b: &WebDriver) -> WebDriverResult<()> {
    let bookmark = b.current_url().await?;
    let summary = b.find(By::Css("pre")).await?.text().await?;
    let group: serde_json::Value = serde_json::from_str(&summary).unwrap();
    assert!(group["count"].is_u64() && group["site"].is_string());
    b.refresh().await?;
    assert_eq!(b.find(By::Css("pre")).await?.text().await?, summary);
    b.back().await?;
    wait(b,"location.search.includes('page=1') && !location.search.includes('group=') && !document.querySelector('pre')").await?;
    b.forward().await?;
    wait(
        b,
        "document.querySelector('pre') && document.querySelectorAll('#results svg').length===4",
    )
    .await?;
    assert_eq!(b.current_url().await?, bookmark);
    Ok(())
}

async fn set_theme(b: &WebDriver, mode: &str) -> WebDriverResult<()> {
    let field = b.find(By::Css("header noe-theme button")).await?;
    let pressed = if mode == "dark" { "true" } else { "false" };
    if field.attr("aria-pressed").await?.as_deref() == Some(pressed) {
        field.click().await?;
    }
    field.click().await?;
    wait(
        b,
        &format!(
            "document.querySelector('noe-theme button').getAttribute('aria-pressed')==='{pressed}'"
        ),
    )
    .await
}

async fn keyboard(b: &WebDriver, base: &str) -> WebDriverResult<()> {
    b.goto(format!("{base}/demo?refresh=0")).await?;
    wait(b, "document.querySelector('#types svg')").await?;
    b.action_chain().send_keys(Key::Tab).perform().await?;
    wait(b, "document.activeElement.hash==='#results'").await?;
    b.action_chain().send_keys(Key::Enter).perform().await?;
    wait(b, "document.activeElement.id==='results'").await?;
    b.action_chain().send_keys(Key::Tab).perform().await?;
    wait(b, "document.activeElement.id!=='results' && document.getElementById('results').contains(document.activeElement) && parseFloat(getComputedStyle(document.activeElement).outlineWidth)>=2").await?;
    wait(b, "!document.querySelector('#results details') && document.querySelectorAll('#results [role=img][aria-label]').length===4").await?;
    b.goto(format!("{base}/demo")).await
}

async fn contrast(b: &WebDriver) -> WebDriverResult<()> {
    wait(b, "document.querySelectorAll('#results svg').length===4").await?;
    let result = b.execute(include_str!("contrast.js"), vec![]).await?;
    let data = result.json();
    println!("Dashboard contrast {data}");
    assert!(data["checked"].as_u64().unwrap() > 30);
    assert_eq!(data["failures"], serde_json::json!([]));
    Ok(())
}

async fn themes(b: &WebDriver, base: &str) -> WebDriverResult<()> {
    let follows_system = r#"
        document.querySelector('noe-theme button[aria-label]') && !document.querySelector('noe-theme select') &&
        !document.cookie.includes('noe-theme=') &&
        document.documentElement.classList.contains('dark') === matchMedia('(prefers-color-scheme: dark)').matches
    "#;
    wait(b, follows_system).await?;
    if std::env::var("BROWSER").as_deref() == Ok("chrome") {
        system_changes(b).await?;
        wait(b, follows_system).await?;
    }
    set_theme(b, "dark").await?;
    contrast(b).await?;
    let cookie = b.get_named_cookie("noe-theme").await?;
    assert_eq!(cookie.path.as_deref(), Some("/"));
    assert_eq!(cookie.secure, Some(true));
    assert!(cookie.expiry.is_some());
    wait(b,"document.cookie.includes('noe-theme=dark') && getComputedStyle(document.documentElement).colorScheme==='dark'").await?;
    select(b, "status", "Blocked").await?;
    wait(
        b,
        "document.querySelector('noe-theme button').getAttribute('aria-pressed')==='true'",
    )
    .await?;
    let url = b.current_url().await?;
    set_theme(b, "light").await?;
    wait(b,"document.cookie.includes('noe-theme=light') && getComputedStyle(document.documentElement).colorScheme==='light' && document.querySelector('#flow svg text[fill=\"#142139\"]')").await?;
    assert_eq!(b.current_url().await?, url);
    contrast(b).await?;
    theme_on_every_page(b, base).await?;
    b.delete_cookie("noe-theme").await?;
    b.refresh().await?;
    wait(b, follows_system).await
}

async fn theme_on_every_page(b: &WebDriver, base: &str) -> WebDriverResult<()> {
    for route in ["/docs/", "/", "/demo"] {
        b.goto(format!("{base}{route}")).await?;
        wait(b,"document.querySelector('noe-theme button').getAttribute('aria-pressed')==='false' && getComputedStyle(document.documentElement).colorScheme==='light'").await?;
    }
    Ok(())
}

async fn system_changes(b: &WebDriver) -> WebDriverResult<()> {
    let dev = b.cdp();
    for scheme in ["dark", "light"] {
        dev.send_raw(
            "Emulation.setEmulatedMedia",
            serde_json::json!({
                "features":[{"name":"prefers-color-scheme","value":scheme}]
            }),
        )
        .await?;
        wait(b,&format!("getComputedStyle(document.documentElement).colorScheme==='{scheme}' && document.querySelectorAll('#results svg').length===4")).await?;
    }
    dev.send_raw(
        "Emulation.setEmulatedMedia",
        serde_json::json!({"features":[]}),
    )
    .await?;
    Ok(())
}
