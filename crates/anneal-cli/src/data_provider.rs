//! データプロバイダー（CSV / JSON によるパラメータ化）の展開

use anneal_core::config::{ApiTestDef, NativeTestDef, WebTestDef};
use anyhow::Result;
use std::path::PathBuf;

/// DataProviderを持つWebテストをデータ行数分に展開
pub(crate) fn expand_web_data_providers(tests: &[WebTestDef]) -> Result<Vec<WebTestDef>> {
    let mut expanded = Vec::new();
    for test in tests {
        if let Some(ref dp) = test.data_provider {
            let rows = dp.load()?;
            tracing::info!(
                "DataProvider for '{}': {} rows from {}",
                test.name,
                rows.len(),
                dp.path.display()
            );
            for (i, row) in rows.iter().enumerate() {
                let mut t = test.clone();
                t.name = format!("{} [row {}]", test.name, i + 1);
                let row_ctx = anneal_core::template::TemplateContext {
                    variables: row
                        .iter()
                        .map(|(k, v)| (format!("data.{}", k), v.clone()))
                        .collect(),
                    ..Default::default()
                };
                t.url = row_ctx.resolve(&t.url);
                t.data_provider = None;
                expanded.push(t);
            }
        } else {
            expanded.push(test.clone());
        }
    }
    Ok(expanded)
}

pub(crate) fn expand_native_data_providers(tests: &[NativeTestDef]) -> Result<Vec<NativeTestDef>> {
    let mut expanded = Vec::new();
    for test in tests {
        if let Some(ref dp) = test.data_provider {
            let rows = dp.load()?;
            tracing::info!(
                "DataProvider for '{}': {} rows from {}",
                test.name,
                rows.len(),
                dp.path.display()
            );
            for (i, row) in rows.iter().enumerate() {
                let mut t = test.clone();
                t.name = format!("{} [row {}]", test.name, i + 1);
                let row_ctx = anneal_core::template::TemplateContext {
                    variables: row
                        .iter()
                        .map(|(k, v)| (format!("data.{}", k), v.clone()))
                        .collect(),
                    ..Default::default()
                };
                t.args = t.args.iter().map(|a| row_ctx.resolve(a)).collect();
                // executable パスにも変数展開を適用
                let resolved_exe = row_ctx.resolve(&t.executable.to_string_lossy());
                t.executable = PathBuf::from(resolved_exe);
                t.data_provider = None;
                expanded.push(t);
            }
        } else {
            expanded.push(test.clone());
        }
    }
    Ok(expanded)
}

pub(crate) fn expand_data_providers(tests: &[ApiTestDef]) -> Result<Vec<ApiTestDef>> {
    let mut expanded = Vec::new();

    for test in tests {
        if let Some(ref dp) = test.data_provider {
            let rows = dp.load()?;
            tracing::info!(
                "DataProvider for '{}': {} rows from {}",
                test.name,
                rows.len(),
                dp.path.display()
            );
            for (i, row) in rows.iter().enumerate() {
                let mut t = test.clone();
                t.name = format!("{} [row {}]", test.name, i + 1);
                // 行データを変数として展開可能にするため、ヘッダーやボディ内の
                // ${data.column_name} を直接置換
                let row_ctx = anneal_core::template::TemplateContext {
                    variables: row
                        .iter()
                        .map(|(k, v)| (format!("data.{}", k), v.clone()))
                        .collect(),
                    ..Default::default()
                };
                t.request.path = row_ctx.resolve(&t.request.path);
                t.request.headers = t
                    .request
                    .headers
                    .iter()
                    .map(|(k, v)| (k.clone(), row_ctx.resolve(v)))
                    .collect();
                if let Some(ref body) = t.request.body {
                    t.request.body = Some(row_ctx.resolve_json(body));
                }
                t.data_provider = None; // 展開済み
                expanded.push(t);
            }
        } else {
            expanded.push(test.clone());
        }
    }

    Ok(expanded)
}
