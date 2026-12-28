//! ApiTestChain を偽の HTTP サーバー (wiremock) に向けて実行し、振る舞いを確かめる

use anneal_api::ApiTestChain;
use anneal_core::config::{ApiTestDef, RetryConfig};
use anneal_core::template::TemplateContext;
use anneal_core::types::TestOutcome;
use serde_json::json;
use wiremock::matchers::{body_json, header, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// JSON からテスト定義を作る（定義ファイルと同じ形で書けるようにする）
fn api_test(def: serde_json::Value) -> ApiTestDef {
    serde_json::from_value(def).unwrap()
}

fn chain() -> ApiTestChain {
    ApiTestChain::new(TemplateContext::new())
}

#[tokio::test]
async fn passes_when_response_matches_all_expectations() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/users"))
        .and(body_json(json!({ "name": "alice" })))
        .respond_with(
            ResponseTemplate::new(201)
                .insert_header("x-request-id", "abc")
                .set_body_json(json!({ "id": 7, "name": "alice" })),
        )
        .expect(1)
        .mount(&server)
        .await;

    let def = api_test(json!({
        "name": "create user",
        "base_url": server.uri(),
        "request": { "method": "POST", "path": "/users", "body": { "name": "alice" } },
        "expected": {
            "status": 201,
            "headers": { "X-Request-Id": "abc" },
            "content_type": "application/json",
            "json_fields": { "/id": 7 }
        }
    }));

    let result = chain().run_single(&def).await.unwrap();

    assert_eq!(result.outcome, TestOutcome::Passed, "{:?}", result.message);
    assert_eq!(
        result.metadata["request_url"],
        format!("{}/users", server.uri())
    );
    assert_eq!(result.metadata["response_status"], 201);
}

#[tokio::test]
async fn fails_with_status_in_message_when_status_differs() {
    let server = MockServer::start().await;
    Mock::given(path("/health"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;

    let def = api_test(json!({
        "name": "health",
        "base_url": server.uri(),
        "request": { "path": "/health" },
        "expected": { "status": 200 }
    }));

    let result = chain().run_single(&def).await.unwrap();

    assert_eq!(result.outcome, TestOutcome::Failed);
    let message = result.message.unwrap();
    assert!(
        message.contains("status 200") && message.contains("status 503"),
        "{message}"
    );
}

#[tokio::test]
async fn fails_when_json_field_differs() {
    let server = MockServer::start().await;
    Mock::given(path("/users/7"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "name": "bob" })))
        .mount(&server)
        .await;

    let def = api_test(json!({
        "name": "get user",
        "base_url": server.uri(),
        "request": { "path": "/users/7" },
        "expected": { "json_fields": { "/name": "alice" } }
    }));

    let result = chain().run_single(&def).await.unwrap();

    assert_eq!(result.outcome, TestOutcome::Failed);
}

#[tokio::test]
async fn absolute_url_in_path_overrides_base_url() {
    let server = MockServer::start().await;
    Mock::given(path("/ping"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let def = api_test(json!({
        "name": "absolute",
        "base_url": "http://unused.invalid",
        "request": { "path": format!("{}/ping", server.uri()) },
        "expected": { "status": 200 }
    }));

    let result = chain().run_single(&def).await.unwrap();

    assert_eq!(result.outcome, TestOutcome::Passed, "{:?}", result.message);
}

#[tokio::test]
async fn extracted_value_is_passed_to_following_test() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/login"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "auth": { "token": "t-123" } })),
        )
        .mount(&server)
        .await;
    // 抽出したトークンがヘッダーに展開されていなければ一致せず 404 になる
    Mock::given(path("/me"))
        .and(header("authorization", "Bearer t-123"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    let tests = [
        api_test(json!({
            "name": "login",
            "base_url": server.uri(),
            "request": { "method": "POST", "path": "/login" },
            "expected": { "status": 200 },
            "extract": { "token": "/auth/token" }
        })),
        api_test(json!({
            "name": "me",
            "base_url": server.uri(),
            "request": { "path": "/me", "headers": { "Authorization": "Bearer ${extract.token}" } },
            "expected": { "status": 200 }
        })),
    ];

    let mut chain = chain();
    let results = chain.run_chain(&tests).await.unwrap();

    let outcomes: Vec<_> = results.iter().map(|r| r.outcome.clone()).collect();
    assert_eq!(
        outcomes,
        [TestOutcome::Passed, TestOutcome::Passed],
        "{results:?}"
    );
    assert_eq!(chain.template_ctx().resolve("${extract.token}"), "t-123");
}

#[tokio::test]
async fn zero_max_attempts_runs_test_once() {
    let server = MockServer::start().await;
    Mock::given(path("/once"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    // 定義ファイルで max_attempts: 0 と書かれた場合（以前はパニックしていた）
    let def = api_test(json!({
        "name": "once",
        "base_url": server.uri(),
        "retry": { "max_attempts": 0 },
        "request": { "path": "/once" },
        "expected": { "status": 200 }
    }));

    let results = chain().run_chain(&[def]).await.unwrap();

    assert_eq!(results[0].outcome, TestOutcome::Passed);
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn retries_until_success_within_max_attempts() {
    let server = MockServer::start().await;
    // 1回目だけ 500 を返し、2回目以降は 200 を返す
    Mock::given(path("/flaky"))
        .respond_with(ResponseTemplate::new(500))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    Mock::given(path("/flaky"))
        .respond_with(ResponseTemplate::new(200))
        .mount(&server)
        .await;

    let def = api_test(json!({
        "name": "flaky",
        "base_url": server.uri(),
        "request": { "path": "/flaky" },
        "expected": { "status": 200 }
    }));
    let retry = RetryConfig {
        max_attempts: 3,
        delay_ms: 10,
        backoff_multiplier: 1.0,
    };

    let results = chain().with_retry(retry).run_chain(&[def]).await.unwrap();

    assert_eq!(
        results[0].outcome,
        TestOutcome::Passed,
        "{:?}",
        results[0].message
    );
    assert_eq!(server.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn stop_on_failure_skips_remaining_tests() {
    let server = MockServer::start().await;
    Mock::given(path("/fail"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;

    let make = |name: &str, p: &str| {
        api_test(json!({
            "name": name,
            "base_url": server.uri(),
            "request": { "path": p },
            "expected": { "status": 200 }
        }))
    };
    let tests = [
        make("first", "/fail"),
        make("second", "/never"),
        make("third", "/never"),
    ];

    let results = chain()
        .with_stop_on_failure(true)
        .run_chain(&tests)
        .await
        .unwrap();

    let outcomes: Vec<_> = results.iter().map(|r| r.outcome.clone()).collect();
    assert_eq!(
        outcomes,
        [
            TestOutcome::Failed,
            TestOutcome::Skipped,
            TestOutcome::Skipped
        ]
    );
    // 中断後のテストはリクエストを送らない
    assert_eq!(server.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn connection_failure_is_reported_as_error_result() {
    // 一度確保してすぐ閉じたポートには、つながらない
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();

    let def = api_test(json!({
        "name": "down",
        "base_url": format!("http://127.0.0.1:{port}"),
        "request": { "path": "/", "timeout_secs": 5 },
        "expected": { "status": 200 }
    }));

    let result = chain().run_single(&def).await.unwrap();

    assert_eq!(result.outcome, TestOutcome::Error);
    assert!(result.message.unwrap().starts_with("Request failed"));
}
