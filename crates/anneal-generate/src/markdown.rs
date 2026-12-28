use anyhow::Result;
use regex::Regex;
use std::path::Path;
use std::sync::LazyLock;

static SCENARIO_HEADING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^#{1,4}\s+(?:テスト(?:ケース)?|test\s*case|シナリオ|scenario)\s*[:：]\s*(.+)")
        .expect("固定パターンなので必ずコンパイルできる")
});

static API_SPEC_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^(?:#+\s+)?`?(GET|POST|PUT|DELETE|PATCH)\s+(/\S+)`?\s*$")
        .expect("固定パターンなので必ずコンパイルできる")
});

static API_REF_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(GET|POST|PUT|DELETE|PATCH)\s+(/\S+)")
        .expect("固定パターンなので必ずコンパイルできる")
});

static URL_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(https?://\S+)").expect("固定パターンなので必ずコンパイルできる")
});

/// 設計書から抽出されたテストシナリオ
#[derive(Debug, Clone)]
pub struct TestScenario {
    pub name: String,
    pub description: Option<String>,
    pub category: ScenarioCategory,
    pub steps: Vec<String>,
    pub expected: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum ScenarioCategory {
    Api { method: String, path: String },
    WebUi { url: String },
    General,
}

/// Markdownファイルからテストシナリオを抽出
pub fn parse_design_doc(path: &Path) -> Result<Vec<TestScenario>> {
    let content = std::fs::read_to_string(path)?;
    let mut scenarios = Vec::new();

    // テーブル形式のテストケースを抽出
    scenarios.extend(extract_table_scenarios(&content));

    // 見出し + 箇条書き形式のシナリオを抽出
    scenarios.extend(extract_heading_scenarios(&content));

    // API仕様記述を検出
    scenarios.extend(extract_api_specs(&content));

    tracing::info!(
        "Extracted {} test scenarios from {}",
        scenarios.len(),
        path.display()
    );

    Ok(scenarios)
}

/// Markdownテーブルからテストケースを抽出
/// | テスト名 | 手順 | 期待結果 | のような形式を検出
fn extract_table_scenarios(content: &str) -> Vec<TestScenario> {
    let mut scenarios = Vec::new();
    let lines: Vec<&str> = content.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        let line = lines[i].trim();

        // テーブルヘッダー行を検出
        if line.starts_with('|') && line.ends_with('|') {
            let headers: Vec<String> = line
                .split('|')
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect();

            // テスト関連のヘッダーか確認
            let name_col = headers.iter().position(|h| {
                h.contains("テスト")
                    || h.contains("test")
                    || h.contains("名前")
                    || h.contains("name")
                    || h.contains("項目")
            });

            if let Some(name_idx) = name_col {
                // セパレーター行をスキップ
                if i + 1 < lines.len() && lines[i + 1].contains("---") {
                    i += 2;
                } else {
                    i += 1;
                }

                let step_col = headers.iter().position(|h| {
                    h.contains("手順")
                        || h.contains("step")
                        || h.contains("操作")
                        || h.contains("入力")
                });
                let expected_col = headers.iter().position(|h| {
                    h.contains("期待")
                        || h.contains("expected")
                        || h.contains("結果")
                        || h.contains("確認")
                });

                // データ行をパース
                while i < lines.len() {
                    let row = lines[i].trim();
                    if !row.starts_with('|') || row.is_empty() {
                        break;
                    }

                    let cols: Vec<String> = row
                        .split('|')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();

                    if let Some(name) = cols.get(name_idx) {
                        if !name.is_empty() && !name.contains("---") {
                            let steps = step_col
                                .and_then(|idx| cols.get(idx))
                                .map(|s| vec![s.clone()])
                                .unwrap_or_default();
                            let expected = expected_col
                                .and_then(|idx| cols.get(idx))
                                .map(|s| vec![s.clone()])
                                .unwrap_or_default();

                            let category = detect_category(name, &steps);

                            scenarios.push(TestScenario {
                                name: name.clone(),
                                description: None,
                                category,
                                steps,
                                expected,
                            });
                        }
                    }

                    i += 1;
                }
                continue;
            }
        }
        i += 1;
    }

    scenarios
}

/// 見出し + 箇条書き形式からシナリオを抽出
/// ## テストケース: ログイン
/// - ユーザー名を入力
/// - パスワードを入力
/// - 期待: ダッシュボードに遷移
fn extract_heading_scenarios(content: &str) -> Vec<TestScenario> {
    let mut scenarios = Vec::new();

    let lines: Vec<&str> = content.lines().collect();
    let mut i = 0;

    while i < lines.len() {
        if let Some(caps) = SCENARIO_HEADING_RE.captures(lines[i].trim()) {
            let name = caps[1].trim().to_string();
            let mut steps = Vec::new();
            let mut expected = Vec::new();
            let mut description = None;

            i += 1;
            // 見出し直後の段落を description として取得
            while i < lines.len() {
                let line = lines[i].trim();
                if line.is_empty() {
                    i += 1;
                    continue;
                }
                if line.starts_with('#') || line.starts_with("- ") || line.starts_with("* ") {
                    break;
                }
                description = Some(line.to_string());
                i += 1;
            }

            // 箇条書きを読み取り
            while i < lines.len() {
                let line = lines[i].trim();
                if line.starts_with('#') || line.is_empty() {
                    // 空行は1回だけ許容
                    if line.is_empty() && i + 1 < lines.len() {
                        let next = lines[i + 1].trim();
                        if next.starts_with("- ") || next.starts_with("* ") {
                            i += 1;
                            continue;
                        }
                    }
                    break;
                }

                let item = line
                    .trim_start_matches("- ")
                    .trim_start_matches("* ")
                    .trim_start_matches("1. ")
                    .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.')
                    .trim();

                let lower = item.to_lowercase();
                if lower.starts_with("期待")
                    || lower.starts_with("expected")
                    || lower.starts_with("確認")
                    || lower.starts_with("verify")
                    || lower.starts_with("assert")
                {
                    expected.push(item.to_string());
                } else {
                    steps.push(item.to_string());
                }

                i += 1;
            }

            if !steps.is_empty() || !expected.is_empty() {
                let category = detect_category(&name, &steps);
                scenarios.push(TestScenario {
                    name,
                    description,
                    category,
                    steps,
                    expected,
                });
            }
            continue;
        }
        i += 1;
    }

    scenarios
}

/// API仕様の記述を検出
/// `GET /api/users` や `POST /api/login` のようなパターン
fn extract_api_specs(content: &str) -> Vec<TestScenario> {
    let mut scenarios = Vec::new();

    let lines: Vec<&str> = content.lines().collect();

    for (i, line) in lines.iter().enumerate() {
        if let Some(caps) = API_SPEC_LINE_RE.captures(line.trim()) {
            let method = caps[1].to_string();
            let path = caps[2].to_string();
            let name = format!("{} {}", method, path);

            // 後続の説明文を取得
            let mut description = None;
            if i + 1 < lines.len() {
                let next = lines[i + 1].trim();
                if !next.is_empty() && !next.starts_with('#') && !next.starts_with('|') {
                    description = Some(next.to_string());
                }
            }

            scenarios.push(TestScenario {
                name,
                description,
                category: ScenarioCategory::Api { method, path },
                steps: vec![],
                expected: vec![],
            });
        }
    }

    scenarios
}

fn detect_category(name: &str, steps: &[String]) -> ScenarioCategory {
    let lower = name.to_lowercase();
    let all_text = format!("{} {}", lower, steps.join(" ").to_lowercase());

    // API関連キーワード
    if let Some(caps) = API_REF_RE.captures(&all_text.to_uppercase()) {
        return ScenarioCategory::Api {
            method: caps[1].to_string(),
            path: caps[2].to_string(),
        };
    }

    // Web UI 関連キーワード
    if all_text.contains("画面")
        || all_text.contains("ページ")
        || all_text.contains("ブラウザ")
        || all_text.contains("クリック")
        || all_text.contains("入力")
        || all_text.contains("page")
        || all_text.contains("click")
        || all_text.contains("form")
        || all_text.contains("url")
    {
        let url = if all_text.contains("http") {
            URL_RE
                .captures(&all_text)
                .map(|c| c[1].to_string())
                .unwrap_or_default()
        } else {
            String::new()
        };
        return ScenarioCategory::WebUi { url };
    }

    ScenarioCategory::General
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_table_scenarios() {
        let md = r#"
# テスト一覧

| テスト名 | 手順 | 期待結果 |
| --- | --- | --- |
| ログインテスト | ユーザー名とパスワードを入力 | ダッシュボード表示 |
| ユーザー作成 | POST /api/users でリクエスト | 201 レスポンス |
"#;
        let scenarios = extract_table_scenarios(md);
        assert_eq!(scenarios.len(), 2);
        assert_eq!(scenarios[0].name, "ログインテスト");
        assert_eq!(scenarios[0].steps, vec!["ユーザー名とパスワードを入力"]);
        assert_eq!(scenarios[0].expected, vec!["ダッシュボード表示"]);
    }

    #[test]
    fn test_extract_heading_scenarios() {
        let md = r#"
## テストケース: ログイン機能

ログイン画面のテスト

- ユーザー名を入力
- パスワードを入力
- ログインボタンをクリック
- 期待: ダッシュボードに遷移する
"#;
        let scenarios = extract_heading_scenarios(md);
        assert_eq!(scenarios.len(), 1);
        assert_eq!(scenarios[0].name, "ログイン機能");
        assert_eq!(scenarios[0].steps.len(), 3);
        assert_eq!(scenarios[0].expected.len(), 1);
    }

    #[test]
    fn test_extract_api_specs() {
        let md = r#"
## API仕様

`GET /api/users`
ユーザー一覧を取得する

`POST /api/users`
新規ユーザーを作成する
"#;
        let scenarios = extract_api_specs(md);
        assert_eq!(scenarios.len(), 2);
        assert!(matches!(
            scenarios[0].category,
            ScenarioCategory::Api { .. }
        ));
    }

    #[test]
    fn all_patterns_compile() {
        for re in [
            &SCENARIO_HEADING_RE,
            &API_SPEC_LINE_RE,
            &API_REF_RE,
            &URL_RE,
        ] {
            LazyLock::force(re);
        }
    }
}
