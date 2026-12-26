use anyhow::Result;
use std::path::{Path, PathBuf};

/// Tauri設定から抽出されたアプリケーション情報
#[derive(Debug, Clone)]
pub struct TauriAppInfo {
    pub app_name: String,
    pub title: Option<String>,
    pub width: u32,
    pub height: u32,
    pub dev_url: Option<String>,
    pub dist_dir: Option<String>,
    pub commands: Vec<String>,
    pub executable_path: Option<PathBuf>,
}

/// Tauri設定ファイルを解析してアプリ情報を抽出
pub fn parse_tauri_config(project_dir: &Path) -> Result<TauriAppInfo> {
    // tauri.conf.json を検索
    let config_candidates = [
        project_dir.join("tauri.conf.json"),
        project_dir.join("src-tauri/tauri.conf.json"),
    ];

    let config_path = config_candidates
        .iter()
        .find(|p| p.exists())
        .ok_or_else(|| anyhow::anyhow!("tauri.conf.json not found"))?;

    let content = std::fs::read_to_string(config_path)?;
    let config: serde_json::Value = serde_json::from_str(&content)?;

    let app_name = config
        .pointer("/package/productName")
        .or_else(|| config.pointer("/productName"))
        .and_then(|v| v.as_str())
        .unwrap_or("tauri-app")
        .to_string();

    let title = config
        .pointer("/app/windows/0/title")
        .or_else(|| config.pointer("/tauri/windows/0/title"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let width = config
        .pointer("/app/windows/0/width")
        .or_else(|| config.pointer("/tauri/windows/0/width"))
        .and_then(|v| v.as_u64())
        .unwrap_or(800) as u32;

    let height = config
        .pointer("/app/windows/0/height")
        .or_else(|| config.pointer("/tauri/windows/0/height"))
        .and_then(|v| v.as_u64())
        .unwrap_or(600) as u32;

    let dev_url = config
        .pointer("/build/devUrl")
        .or_else(|| config.pointer("/build/devPath"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    let dist_dir = config
        .pointer("/build/distDir")
        .or_else(|| config.pointer("/build/frontendDist"))
        .and_then(|v| v.as_str())
        .map(|s| s.to_string());

    // Tauriコマンド (invoke handler) を検出
    let commands = detect_tauri_commands(project_dir);

    // ビルド済み実行ファイルを検索
    let executable_path = find_tauri_executable(project_dir, &app_name);

    tracing::info!(
        "Tauri app: {} ({} commands detected)",
        app_name,
        commands.len()
    );

    Ok(TauriAppInfo {
        app_name,
        title,
        width,
        height,
        dev_url,
        dist_dir,
        commands,
        executable_path,
    })
}

/// Rustソースから #[tauri::command] を検出
fn detect_tauri_commands(project_dir: &Path) -> Vec<String> {
    let mut commands = Vec::new();

    let pattern = project_dir
        .join("src-tauri/src/**/*.rs")
        .display()
        .to_string();
    let alt_pattern = project_dir.join("src/**/*.rs").display().to_string();

    let fn_re = regex::Regex::new(r"(?:pub\s+)?(?:async\s+)?fn\s+(\w+)")
        .expect("固定パターンなので必ずコンパイルできる");

    for pat in [&pattern, &alt_pattern] {
        if let Ok(entries) = glob::glob(pat) {
            for entry in entries.flatten() {
                if let Ok(source) = std::fs::read_to_string(&entry) {
                    let lines: Vec<&str> = source.lines().collect();
                    for (i, line) in lines.iter().enumerate() {
                        if !(line.contains("#[tauri::command]") || line.contains("#[command]")) {
                            continue;
                        }
                        if let Some(caps) = lines.get(i + 1).and_then(|next| fn_re.captures(next)) {
                            commands.push(caps[1].to_string());
                        }
                    }
                }
            }
        }
    }

    commands
}

fn find_tauri_executable(project_dir: &Path, app_name: &str) -> Option<PathBuf> {
    let candidates = [
        project_dir.join(format!(
            "src-tauri/target/release/{}.exe",
            app_name
        )),
        project_dir.join(format!("src-tauri/target/release/{}", app_name)),
        project_dir.join(format!("target/release/{}.exe", app_name)),
        project_dir.join(format!("target/release/{}", app_name)),
        project_dir.join(format!(
            "src-tauri/target/debug/{}.exe",
            app_name
        )),
        project_dir.join(format!("src-tauri/target/debug/{}", app_name)),
    ];

    candidates.into_iter().find(|p| p.exists())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_detect_commands_from_source() {
        // このテストは実際のファイルがないためスキップ相当
        let commands = detect_tauri_commands(Path::new("/nonexistent"));
        assert!(commands.is_empty());
    }

    #[test]
    fn parse_tauri_config_detects_commands_from_source() {
        let dir = tempfile::tempdir().unwrap();
        let src_dir = dir.path().join("src-tauri/src");
        std::fs::create_dir_all(&src_dir).unwrap();
        std::fs::write(
            dir.path().join("src-tauri/tauri.conf.json"),
            r#"{ "productName": "sample" }"#,
        )
        .unwrap();
        // 属性の次の行の関数名を拾う。pub / async 付き、#[command] 表記、
        // 属性の付かない関数、ファイル末尾の属性（次の行が無い）を含める
        std::fs::write(
            src_dir.join("main.rs"),
            "#[tauri::command]\n\
             fn greet() {}\n\
             fn not_a_command() {}\n\
             #[tauri::command]\n\
             pub async fn save_file() {}\n\
             #[command]\n\
             pub fn load_file() {}\n\
             #[tauri::command]",
        )
        .unwrap();

        let info = parse_tauri_config(dir.path()).unwrap();

        assert_eq!(info.commands, ["greet", "save_file", "load_file"]);
    }
}
