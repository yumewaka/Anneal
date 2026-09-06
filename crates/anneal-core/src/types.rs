use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

/// テストの実行結果
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum TestOutcome {
    Passed,
    Failed,
    Skipped,
    Error,
}

/// 個別テストケース
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestCase {
    /// テスト名
    pub name: String,
    /// テストの説明
    pub description: Option<String>,
    /// テストカテゴリ（e2e, api, static）
    pub category: String,
    /// タグ（フィルタリング用）
    pub tags: Vec<String>,
}

/// テスト実行結果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestResult {
    /// テストケース情報
    pub test_case: TestCase,
    /// 実行結果
    pub outcome: TestOutcome,
    /// エラーメッセージ（失敗時）
    pub message: Option<String>,
    /// 実行時間
    pub duration: Duration,
    /// スクリーンショットパス（あれば）
    pub screenshots: Vec<PathBuf>,
    /// 追加メタデータ
    pub metadata: HashMap<String, serde_json::Value>,
    /// 実行開始時刻
    pub started_at: DateTime<Utc>,
}

/// テストスイート（テストケースのグループ）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestSuite {
    /// スイート名
    pub name: String,
    /// テスト結果一覧
    pub results: Vec<TestResult>,
    /// スイート全体の実行時間
    pub total_duration: Duration,
    /// 実行開始時刻
    pub started_at: DateTime<Utc>,
}

impl TestSuite {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            results: Vec::new(),
            total_duration: Duration::ZERO,
            started_at: Utc::now(),
        }
    }

    pub fn add_result(&mut self, result: TestResult) {
        self.results.push(result);
    }

    pub fn passed_count(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.outcome == TestOutcome::Passed)
            .count()
    }

    pub fn failed_count(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.outcome == TestOutcome::Failed)
            .count()
    }

    pub fn skipped_count(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.outcome == TestOutcome::Skipped)
            .count()
    }

    pub fn error_count(&self) -> usize {
        self.results
            .iter()
            .filter(|r| r.outcome == TestOutcome::Error)
            .count()
    }

    pub fn total_count(&self) -> usize {
        self.results.len()
    }
}

/// テスト実行時のコンテキスト情報
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestContext {
    /// 出力ディレクトリ（レポート、スクリーンショット等）
    pub output_dir: PathBuf,
    /// スクリーンショットを撮るか
    pub capture_screenshots: bool,
    /// タグフィルター式
    pub tag_filter: Option<String>,
    /// 環境変数（テスト用）
    pub env_vars: HashMap<String, String>,
}

impl Default for TestContext {
    fn default() -> Self {
        Self {
            output_dir: PathBuf::from("./test-output"),
            capture_screenshots: true,
            tag_filter: None,
            env_vars: HashMap::new(),
        }
    }
}
