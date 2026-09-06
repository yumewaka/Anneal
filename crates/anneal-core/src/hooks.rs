use crate::config::HookAction;

/// フック一覧を実行
pub async fn execute_hooks(hooks: &[HookAction]) -> crate::Result<()> {
    for hook in hooks {
        execute_hook(hook).await?;
    }
    Ok(())
}

async fn execute_hook(action: &HookAction) -> crate::Result<()> {
    match action {
        HookAction::Shell { command } => {
            tracing::info!("[hook] Running shell: {}", command);
            let output = tokio::process::Command::new(if cfg!(windows) { "cmd" } else { "sh" })
                .args(if cfg!(windows) {
                    vec!["/C", command.as_str()]
                } else {
                    vec!["-c", command.as_str()]
                })
                .output()
                .await?;

            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr);
                return Err(crate::AppTestError::Config(format!(
                    "Hook shell command failed: {}",
                    stderr
                )));
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            if !stdout.is_empty() {
                tracing::info!("[hook] Output: {}", stdout.trim());
            }
        }
        HookAction::HttpRequest {
            method,
            url,
            headers,
            body,
        } => {
            tracing::info!("[hook] HTTP {} {}", method, url);
            let client = reqwest::Client::new();
            let method: reqwest::Method = method
                .parse()
                .map_err(|e| crate::AppTestError::Http(format!("Invalid method: {}", e)))?;

            let mut req = client.request(method, url);
            for (k, v) in headers {
                req = req.header(k, v);
            }
            if let Some(b) = body {
                req = req.json(b);
            }

            let resp = req
                .send()
                .await
                .map_err(|e| crate::AppTestError::Http(e.to_string()))?;

            let status = resp.status();
            tracing::info!("[hook] Response status: {}", status);
            if !status.is_success() {
                let body = resp
                    .text()
                    .await
                    .unwrap_or_else(|_| "(failed to read body)".to_string());
                return Err(crate::AppTestError::Http(format!(
                    "Hook HTTP request failed with status {}: {}",
                    status,
                    body.chars().take(200).collect::<String>()
                )));
            }
        }
        HookAction::Wait { secs } => {
            tracing::info!("[hook] Waiting {} seconds", secs);
            tokio::time::sleep(std::time::Duration::from_secs(*secs)).await;
        }
        HookAction::Log { message } => {
            tracing::info!("[hook] {}", message);
        }
    }
    Ok(())
}
