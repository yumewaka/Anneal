//! WebTestClient を実際のブラウザで動かし、ローカルの HTML ページに対する振る舞いを確かめる
//!
//! ブラウザは chromiumoxide の自動検出（環境変数 CHROME で指定も可）で探す。
//! - ANNEAL_TEST_BROWSER_ARGS: ブラウザに渡す追加の引数（空白区切り。例: "--no-sandbox"）
//! - ANNEAL_REQUIRE_BROWSER: 設定されていれば、ブラウザを起動できないときにテストを失敗させる
//!   （未設定ならスキップする。CI では設定して、黙ってスキップされないようにする）

use anneal_core::config::WebTestDef;
use anneal_core::types::{TestContext, TestOutcome};
use anneal_e2e::web::WebTestClient;
use serde_json::json;
use std::path::Path;

const PAGE: &str = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>Anneal test page</title></head>
<body>
  <input id="name">
  <button id="greet" onclick="document.getElementById('out').textContent = 'Hello, ' + document.getElementById('name').value">Greet</button>
  <p id="out">-</p>
</body>
</html>"#;

/// テスト用ページを書き出し、その file:// URL を返す
fn write_page(dir: &Path) -> String {
    let path = dir.join("page.html");
    std::fs::write(&path, PAGE).unwrap();
    format!(
        "file:///{}",
        path.display()
            .to_string()
            .replace('\\', "/")
            .trim_start_matches('/')
    )
}

/// ブラウザを起動する。起動できない環境では、ANNEAL_REQUIRE_BROWSER がなければ None（スキップ）
async fn launch(extra_args: &[&str]) -> Option<WebTestClient> {
    let mut args: Vec<String> = std::env::var("ANNEAL_TEST_BROWSER_ARGS")
        .map(|s| s.split_whitespace().map(String::from).collect())
        .unwrap_or_default();
    args.extend(extra_args.iter().map(|a| a.to_string()));

    match WebTestClient::with_browser_args(true, &args).await {
        Ok(client) => Some(client),
        Err(e) if std::env::var_os("ANNEAL_REQUIRE_BROWSER").is_none() => {
            eprintln!("ブラウザを起動できないためスキップする: {e}");
            None
        }
        Err(e) => panic!("ブラウザを起動できない: {e}"),
    }
}

fn web_test(def: serde_json::Value) -> WebTestDef {
    serde_json::from_value(def).unwrap()
}

fn context(output_dir: &Path) -> TestContext {
    TestContext {
        output_dir: output_dir.to_path_buf(),
        ..TestContext::default()
    }
}

#[tokio::test]
async fn runs_actions_and_assertions_against_page() {
    let dir = tempfile::tempdir().unwrap();
    let url = write_page(dir.path());
    let Some(client) = launch(&[]).await else {
        return;
    };

    let def = web_test(json!({
        "name": "greet",
        "url": url,
        "wait_secs": 0,
        "actions": [
            { "type": "type", "selector": "#name", "text": "Anneal" },
            { "type": "click", "selector": "#greet" },
            { "type": "screenshot", "label": "after_click" }
        ],
        "assertions": [
            { "type": "title_equals", "expected": "Anneal test page" },
            { "type": "element_exists", "selector": "#out" },
            { "type": "element_text", "selector": "#out", "expected": "Hello, Anneal" },
            { "type": "url_contains", "expected": "page.html" }
        ]
    }));

    let result = client.run_test_def(&def, &context(dir.path())).await;
    client.close().await;
    let result = result.unwrap();

    assert_eq!(result.outcome, TestOutcome::Passed, "{:?}", result.message);
    // テスト開始時の自動撮影と screenshot アクションの 2 枚
    assert_eq!(result.screenshots.len(), 2, "{:?}", result.screenshots);
    assert!(result.screenshots.iter().all(|p| p.exists()));
}

#[tokio::test]
async fn failing_assertion_marks_test_failed() {
    let dir = tempfile::tempdir().unwrap();
    let url = write_page(dir.path());
    let Some(client) = launch(&[]).await else {
        return;
    };

    let def = web_test(json!({
        "name": "wrong title",
        "url": url,
        "wait_secs": 0,
        "assertions": [{ "type": "title_equals", "expected": "Another page" }]
    }));

    let result = client.run_test_def(&def, &context(dir.path())).await;
    client.close().await;
    let result = result.unwrap();

    assert_eq!(result.outcome, TestOutcome::Failed);
}

#[tokio::test]
async fn action_on_missing_element_marks_test_failed() {
    let dir = tempfile::tempdir().unwrap();
    let url = write_page(dir.path());
    let Some(client) = launch(&[]).await else {
        return;
    };

    let def = web_test(json!({
        "name": "missing element",
        "url": url,
        "wait_secs": 0,
        "actions": [{ "type": "click", "selector": "#does-not-exist" }]
    }));

    let result = client.run_test_def(&def, &context(dir.path())).await;
    client.close().await;
    let result = result.unwrap();

    assert_eq!(result.outcome, TestOutcome::Failed);
    let message = result.message.unwrap();
    assert!(message.starts_with("Action failed"), "{message}");
}

#[tokio::test]
async fn browser_args_are_passed_to_browser() {
    let dir = tempfile::tempdir().unwrap();
    let url = write_page(dir.path());
    let Some(client) = launch(&["--window-size=640,480"]).await else {
        return;
    };

    // ウィンドウ幅をタイトルに書き出し、引数が効いていることをタイトルで確かめる
    let def = web_test(json!({
        "name": "window size",
        "url": url,
        "wait_secs": 0,
        "actions": [{ "type": "execute", "script": "document.title = String(window.outerWidth)" }],
        "assertions": [{ "type": "title_equals", "expected": "640" }]
    }));

    let result = client.run_test_def(&def, &context(dir.path())).await;
    client.close().await;
    let result = result.unwrap();

    assert_eq!(result.outcome, TestOutcome::Passed, "{:?}", result.message);
}

#[tokio::test]
async fn unreachable_page_marks_test_as_error() {
    let dir = tempfile::tempdir().unwrap();
    // 一度確保してすぐ閉じたポートには、つながらない
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let Some(client) = launch(&[]).await else {
        return;
    };

    let def = web_test(json!({
        "name": "unreachable",
        "url": format!("http://127.0.0.1:{port}/"),
        "wait_secs": 0
    }));

    let result = client.run_test_def(&def, &context(dir.path())).await;
    client.close().await;
    // ページを開けなくても Err にはならず、テストの結果として ERROR を返す
    let result = result.unwrap();

    assert_eq!(result.outcome, TestOutcome::Error);
    let message = result.message.unwrap();
    assert!(message.starts_with("Failed to open page"), "{message}");
}
