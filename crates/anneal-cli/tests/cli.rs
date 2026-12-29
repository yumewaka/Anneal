//! anneal コマンドを実際に起動し、終了コードと出力されるレポートを確かめる

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Output;
use wiremock::matchers::path;
use wiremock::{Mock, MockServer, ResponseTemplate};

fn examples_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

/// anneal を起動して終了を待つ（偽サーバーが応答し続けられるよう非同期で待つ）
async fn anneal(args: &[&str]) -> Output {
    tokio::process::Command::new(env!("CARGO_BIN_EXE_anneal"))
        .args(args)
        .output()
        .await
        .unwrap()
}

fn read_report(output_dir: &Path) -> Value {
    let json = std::fs::read_to_string(output_dir.join("report.json")).unwrap();
    serde_json::from_str(&json).unwrap()
}

/// 偽サーバー上の /ok（200）と /ng（500）に、200 を期待する API テストを並べた定義を書き出す
fn write_api_definition(dir: &Path, server: &MockServer, tests: &[(&str, &str, &str)]) -> PathBuf {
    let mut yaml = String::from("settings:\n  report_formats: [json]\napi_tests:\n");
    for (name, p, tag) in tests {
        yaml.push_str(&format!(
            "  - name: \"{name}\"\n    base_url: \"{}\"\n    tags: [{tag}]\n    \
             request: {{ path: \"{p}\" }}\n    expected: {{ status: 200 }}\n",
            server.uri()
        ));
    }
    let file = dir.join("tests.yaml");
    std::fs::write(&file, yaml).unwrap();
    file
}

async fn fake_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(path("/ok"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;
    Mock::given(path("/ng"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn dry_run_accepts_all_example_formats() {
    for name in [
        "test-definition.yaml",
        "test-definition.toml",
        "test-definition.json",
    ] {
        let file = examples_dir().join(name);
        let output = anneal(&["dry-run", "--file", file.to_str().unwrap()]).await;

        assert!(
            output.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[tokio::test]
async fn dry_run_rejects_broken_definition() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("broken.yaml");
    std::fs::write(&file, "web_tests: [ { name: \"unterminated\" ").unwrap();

    let output = anneal(&["dry-run", "--file", file.to_str().unwrap()]).await;

    assert!(!output.status.success());
}

#[tokio::test]
async fn run_exits_successfully_when_all_tests_pass() {
    let server = fake_server().await;
    let dir = tempfile::tempdir().unwrap();
    let file = write_api_definition(dir.path(), &server, &[("ok", "/ok", "api")]);
    let out_dir = dir.path().join("out");

    let output = anneal(&[
        "--output",
        out_dir.to_str().unwrap(),
        "run",
        "--file",
        file.to_str().unwrap(),
    ])
    .await;

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = read_report(&out_dir);
    assert_eq!(report["summary"]["passed"], 1);
}

#[tokio::test]
async fn run_exits_with_failure_and_still_writes_report_when_a_test_fails() {
    let server = fake_server().await;
    let dir = tempfile::tempdir().unwrap();
    let file = write_api_definition(
        dir.path(),
        &server,
        &[("ok", "/ok", "api"), ("ng", "/ng", "api")],
    );
    let out_dir = dir.path().join("out");

    let output = anneal(&[
        "--output",
        out_dir.to_str().unwrap(),
        "run",
        "--file",
        file.to_str().unwrap(),
    ])
    .await;

    assert_eq!(output.status.code(), Some(1));
    let report = read_report(&out_dir);
    assert_eq!(report["summary"]["passed"], 1);
    assert_eq!(report["summary"]["failed"], 1);
}

#[tokio::test]
async fn run_with_tags_runs_only_matching_tests() {
    let server = fake_server().await;
    let dir = tempfile::tempdir().unwrap();
    // タグで除外されるテストは失敗するが、実行されないので全体は成功する
    let file = write_api_definition(
        dir.path(),
        &server,
        &[("ok", "/ok", "smoke"), ("ng", "/ng", "slow")],
    );
    let out_dir = dir.path().join("out");

    let output = anneal(&[
        "--output",
        out_dir.to_str().unwrap(),
        "run",
        "--file",
        file.to_str().unwrap(),
        "--tags",
        "smoke",
    ])
    .await;

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = read_report(&out_dir);
    assert_eq!(report["summary"]["total"], 1);
}

#[tokio::test]
async fn browser_launch_failure_marks_web_tests_as_error_and_runs_other_tests() {
    let server = fake_server().await;
    let dir = tempfile::tempdir().unwrap();
    let yaml = format!(
        "settings:\n  report_formats: [json]\n\
         web_tests:\n  - name: \"web\"\n    url: \"about:blank\"\n    wait_secs: 0\n\
         api_tests:\n  - name: \"api\"\n    base_url: \"{}\"\n    \
         request: {{ path: \"/ok\" }}\n    expected: {{ status: 200 }}\n",
        server.uri()
    );
    let file = dir.path().join("tests.yaml");
    std::fs::write(&file, yaml).unwrap();
    let out_dir = dir.path().join("out");

    // ブラウザとして anneal 自身を指定し、起動に失敗させる（引数エラーですぐ終了する）
    let output = tokio::process::Command::new(env!("CARGO_BIN_EXE_anneal"))
        .args([
            "--output",
            out_dir.to_str().unwrap(),
            "run",
            "--file",
            file.to_str().unwrap(),
        ])
        .env("CHROME", env!("CARGO_BIN_EXE_anneal"))
        .output()
        .await
        .unwrap();

    assert_eq!(
        output.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let report = read_report(&out_dir);
    assert_eq!(report["summary"]["total"], 2);
    assert_eq!(report["summary"]["passed"], 1);
    assert_eq!(report["summary"]["errors"], 1);
}
