use crate::config::RetryConfig;
use crate::types::{TestOutcome, TestResult};
use std::future::Future;
use std::time::Duration;

/// リトライのコアロジック。結果を受け取り、リトライ判定を返す。
fn should_retry(
    result: &TestResult,
    attempt: u32,
    config: &RetryConfig,
) -> bool {
    match result.outcome {
        TestOutcome::Passed | TestOutcome::Skipped => {
            if attempt > 1 {
                tracing::info!(
                    "Test '{}' passed on attempt {}/{}",
                    result.test_case.name,
                    attempt,
                    config.max_attempts
                );
            }
            false
        }
        TestOutcome::Failed | TestOutcome::Error => {
            tracing::warn!(
                "Test '{}' failed on attempt {}/{}: {}",
                result.test_case.name,
                attempt,
                config.max_attempts,
                result.message.as_deref().unwrap_or("(no message)")
            );
            attempt < config.max_attempts
        }
    }
}

fn next_delay(current: Duration, config: &RetryConfig) -> Duration {
    Duration::from_secs_f64(current.as_secs_f64() * config.backoff_multiplier)
}

/// リトライ付きでテスト関数を実行（非同期版）
pub async fn with_retry<F, Fut>(config: &RetryConfig, test_fn: F) -> crate::Result<TestResult>
where
    F: Fn() -> Fut,
    Fut: Future<Output = crate::Result<TestResult>>,
{
    let mut delay = Duration::from_millis(config.delay_ms);

    for attempt in 1..=config.max_attempts {
        let result = test_fn().await?;

        if !should_retry(&result, attempt, config) {
            return Ok(result);
        }

        if attempt < config.max_attempts {
            tracing::info!("Retrying in {:?}...", delay);
            tokio::time::sleep(delay).await;
            delay = next_delay(delay, config);
        } else {
            return Ok(result);
        }
    }

    unreachable!("retry loop always returns from within")
}

/// リトライ付きで同期テスト関数を実行
pub async fn with_retry_sync<F>(config: &RetryConfig, test_fn: F) -> crate::Result<TestResult>
where
    F: Fn() -> crate::Result<TestResult>,
{
    let mut delay = Duration::from_millis(config.delay_ms);

    for attempt in 1..=config.max_attempts {
        let result = test_fn()?;

        if !should_retry(&result, attempt, config) {
            return Ok(result);
        }

        if attempt < config.max_attempts {
            tracing::info!("Retrying in {:?}...", delay);
            tokio::time::sleep(delay).await;
            delay = next_delay(delay, config);
        } else {
            return Ok(result);
        }
    }

    unreachable!("retry loop always returns from within")
}
