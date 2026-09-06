use anyhow::Result;
use regex::Regex;
use std::path::Path;

/// HTML から抽出されたフォーム情報
#[derive(Debug, Clone)]
pub struct DetectedForm {
    pub action: String,
    pub method: String,
    pub fields: Vec<FormField>,
    pub submit_selector: Option<String>,
    pub file: String,
}

/// HTML から抽出されたリンク情報
#[derive(Debug, Clone)]
pub struct DetectedLink {
    pub href: String,
    pub text: String,
    pub file: String,
}

#[derive(Debug, Clone)]
pub struct FormField {
    pub name: String,
    pub field_type: String,
    pub selector: String,
    pub required: bool,
    pub placeholder: Option<String>,
}

/// HTMLファイルから抽出された情報
#[derive(Debug, Clone)]
pub struct HtmlScanResult {
    pub forms: Vec<DetectedForm>,
    pub links: Vec<DetectedLink>,
    pub pages: Vec<String>,
}

/// ディレクトリ内のHTMLファイルを走査
pub fn scan_html_dir(dir: &Path) -> Result<HtmlScanResult> {
    let mut result = HtmlScanResult {
        forms: Vec::new(),
        links: Vec::new(),
        pages: Vec::new(),
    };

    let patterns = [
        dir.join("**/*.html").display().to_string(),
        dir.join("**/*.htm").display().to_string(),
    ];

    for pat in &patterns {
        if let Ok(entries) = glob::glob(pat) {
            for entry in entries.flatten() {
                let content = std::fs::read_to_string(&entry)?;
                let file_str = entry.display().to_string();

                result.pages.push(file_str.clone());
                result.forms.extend(extract_forms(&content, &file_str));
                result.links.extend(extract_links(&content, &file_str));
            }
        }
    }

    tracing::info!(
        "Scanned {} HTML pages: {} forms, {} links",
        result.pages.len(),
        result.forms.len(),
        result.links.len()
    );

    Ok(result)
}

fn extract_forms(html: &str, file: &str) -> Vec<DetectedForm> {
    let mut forms = Vec::new();

    // <form> タグを検出 (簡易パーサー)
    let form_re = Regex::new(r"(?is)<form\b([^>]*)>(.*?)</form>").unwrap();
    let action_re = Regex::new(r#"action\s*=\s*["']([^"']*)["']"#).unwrap();
    let method_re = Regex::new(r#"method\s*=\s*["']([^"']*)["']"#).unwrap();
    let input_re = Regex::new(
        r#"(?i)<input\b([^>]*)>"#,
    ).unwrap();
    let textarea_re = Regex::new(r#"(?i)<textarea\b([^>]*)>"#).unwrap();
    let select_re = Regex::new(r#"(?i)<select\b([^>]*)>"#).unwrap();
    let name_re = Regex::new(r#"name\s*=\s*["']([^"']*)["']"#).unwrap();
    let type_re = Regex::new(r#"type\s*=\s*["']([^"']*)["']"#).unwrap();
    let id_re = Regex::new(r#"id\s*=\s*["']([^"']*)["']"#).unwrap();
    let placeholder_re = Regex::new(r#"placeholder\s*=\s*["']([^"']*)["']"#).unwrap();
    let required_re = Regex::new(r"\brequired\b").unwrap();
    let submit_re = Regex::new(r#"(?i)<button\b[^>]*type\s*=\s*["']submit["'][^>]*>|<input\b[^>]*type\s*=\s*["']submit["'][^>]*>"#).unwrap();

    for form_cap in form_re.captures_iter(html) {
        let attrs = &form_cap[1];
        let body = &form_cap[2];

        let action = action_re
            .captures(attrs)
            .map(|c| c[1].to_string())
            .unwrap_or_default();
        let method = method_re
            .captures(attrs)
            .map(|c| c[1].to_uppercase())
            .unwrap_or_else(|| "GET".to_string());

        let mut fields = Vec::new();

        // input 要素
        for input_cap in input_re.captures_iter(body) {
            let input_attrs = &input_cap[1];
            let field_type = type_re
                .captures(input_attrs)
                .map(|c| c[1].to_string())
                .unwrap_or_else(|| "text".to_string());

            // hidden, submit は除外
            if field_type == "hidden" || field_type == "submit" {
                continue;
            }

            if let Some(name_cap) = name_re.captures(input_attrs) {
                let name = name_cap[1].to_string();
                let id = id_re.captures(input_attrs).map(|c| c[1].to_string());
                let selector = if let Some(ref id) = id {
                    format!("#{}", id)
                } else {
                    format!("input[name='{}']", name)
                };

                fields.push(FormField {
                    name,
                    field_type,
                    selector,
                    required: required_re.is_match(input_attrs),
                    placeholder: placeholder_re
                        .captures(input_attrs)
                        .map(|c| c[1].to_string()),
                });
            }
        }

        // textarea 要素
        for ta_cap in textarea_re.captures_iter(body) {
            let ta_attrs = &ta_cap[1];
            if let Some(name_cap) = name_re.captures(ta_attrs) {
                let name = name_cap[1].to_string();
                let id = id_re.captures(ta_attrs).map(|c| c[1].to_string());
                let selector = if let Some(ref id) = id {
                    format!("#{}", id)
                } else {
                    format!("textarea[name='{}']", name)
                };
                fields.push(FormField {
                    name,
                    field_type: "textarea".to_string(),
                    selector,
                    required: required_re.is_match(ta_attrs),
                    placeholder: None,
                });
            }
        }

        // select 要素
        for sel_cap in select_re.captures_iter(body) {
            let sel_attrs = &sel_cap[1];
            if let Some(name_cap) = name_re.captures(sel_attrs) {
                let name = name_cap[1].to_string();
                let id = id_re.captures(sel_attrs).map(|c| c[1].to_string());
                let selector = if let Some(ref id) = id {
                    format!("#{}", id)
                } else {
                    format!("select[name='{}']", name)
                };
                fields.push(FormField {
                    name,
                    field_type: "select".to_string(),
                    selector,
                    required: required_re.is_match(sel_attrs),
                    placeholder: None,
                });
            }
        }

        // submit ボタン
        let submit_selector = submit_re.find(body).map(|_| {
            "button[type='submit']".to_string()
        });

        forms.push(DetectedForm {
            action,
            method,
            fields,
            submit_selector,
            file: file.to_string(),
        });
    }

    forms
}

fn extract_links(html: &str, file: &str) -> Vec<DetectedLink> {
    let mut links = Vec::new();
    let link_re = Regex::new(r#"(?is)<a\b[^>]*href\s*=\s*["']([^"'#][^"']*)["'][^>]*>(.*?)</a>"#)
        .unwrap();
    let tag_strip = Regex::new(r"<[^>]+>").unwrap();

    for cap in link_re.captures_iter(html) {
        let href = cap[1].to_string();
        // JavaScriptリンクやアンカーを除外
        if href.starts_with("javascript:") || href.starts_with("mailto:") {
            continue;
        }
        let raw_text = cap[2].to_string();
        let text = tag_strip.replace_all(&raw_text, "").trim().to_string();

        links.push(DetectedLink {
            href,
            text,
            file: file.to_string(),
        });
    }

    links
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_forms() {
        let html = r#"
<form action="/login" method="POST">
    <input type="text" name="username" id="user" placeholder="Username" required>
    <input type="password" name="password" id="pass" required>
    <input type="hidden" name="csrf" value="abc">
    <button type="submit">Login</button>
</form>
"#;
        let forms = extract_forms(html, "test.html");
        assert_eq!(forms.len(), 1);
        assert_eq!(forms[0].action, "/login");
        assert_eq!(forms[0].method, "POST");
        assert_eq!(forms[0].fields.len(), 2); // hidden除外
        assert_eq!(forms[0].fields[0].name, "username");
        assert_eq!(forms[0].fields[0].selector, "#user");
        assert!(forms[0].fields[0].required);
        assert!(forms[0].submit_selector.is_some());
    }

    #[test]
    fn test_extract_links() {
        let html = "<a href=\"/about\">About Us</a>\n\
<a href=\"/contact\">Contact <strong>Us</strong></a>\n\
<a href=\"javascript:void(0)\">Skip</a>\n";
        let links = extract_links(html, "test.html");
        assert_eq!(links.len(), 2); // jsとanchor除外
        assert_eq!(links[0].href, "/about");
        assert_eq!(links[0].text, "About Us");
        assert_eq!(links[1].text, "Contact Us");
    }
}
