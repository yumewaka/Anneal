use serde::{Deserialize, Serialize};
use std::path::Path;
use syn::visit::Visit;

/// 検出の重要度
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

/// 静的解析の検出結果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub rule_name: String,
    pub severity: Severity,
    pub message: String,
    pub file: String,
    pub line: Option<usize>,
}

/// 静的解析ルールのトレイト
pub trait AnalysisRule: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> &str;
    fn check(&self, file: &syn::File, path: &Path) -> Vec<Finding>;
}

// ===== 組み込みルール =====

/// unwrap() の使用を検出するルール
pub struct NoUnwrapRule;

impl AnalysisRule for NoUnwrapRule {
    fn name(&self) -> &str {
        "no-unwrap"
    }

    fn description(&self) -> &str {
        "Detects usage of .unwrap() which may panic at runtime"
    }

    fn check(&self, file: &syn::File, path: &Path) -> Vec<Finding> {
        let mut visitor = UnwrapVisitor {
            findings: Vec::new(),
            file_path: path.display().to_string(),
        };
        visitor.visit_file(file);
        visitor.findings
    }
}

struct UnwrapVisitor {
    findings: Vec<Finding>,
    file_path: String,
}

impl<'ast> Visit<'ast> for UnwrapVisitor {
    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        if node.method == "unwrap" {
            self.findings.push(Finding {
                rule_name: "no-unwrap".to_string(),
                severity: Severity::Warning,
                message: "Usage of .unwrap() detected. Consider using .expect() or proper error handling.".to_string(),
                file: self.file_path.clone(),
                line: Some(node.method.span().start().line),
            });
        }
        syn::visit::visit_expr_method_call(self, node);
    }
}

/// TODO / FIXME コメントを検出するルール
pub struct TodoCommentRule;

impl AnalysisRule for TodoCommentRule {
    fn name(&self) -> &str {
        "todo-comments"
    }

    fn description(&self) -> &str {
        "Detects TODO and FIXME comments in source code"
    }

    fn check(&self, _file: &syn::File, path: &Path) -> Vec<Finding> {
        // syn ではコメントは属性として扱われるため、ソースを直接読む
        let source = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(_) => return Vec::new(),
        };

        let mut findings = Vec::new();
        for (line_num, line) in source.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.contains("TODO") || trimmed.contains("FIXME") {
                findings.push(Finding {
                    rule_name: "todo-comments".to_string(),
                    severity: Severity::Info,
                    message: format!("Found comment: {}", trimmed),
                    file: path.display().to_string(),
                    line: Some(line_num + 1),
                });
            }
        }

        findings
    }
}

/// unsafe ブロックの使用を検出するルール
pub struct UnsafeUsageRule;

impl AnalysisRule for UnsafeUsageRule {
    fn name(&self) -> &str {
        "unsafe-usage"
    }

    fn description(&self) -> &str {
        "Detects usage of unsafe blocks"
    }

    fn check(&self, file: &syn::File, path: &Path) -> Vec<Finding> {
        let mut visitor = UnsafeVisitor {
            findings: Vec::new(),
            file_path: path.display().to_string(),
        };
        visitor.visit_file(file);
        visitor.findings
    }
}

struct UnsafeVisitor {
    findings: Vec<Finding>,
    file_path: String,
}

impl<'ast> Visit<'ast> for UnsafeVisitor {
    fn visit_expr_unsafe(&mut self, node: &'ast syn::ExprUnsafe) {
        self.findings.push(Finding {
            rule_name: "unsafe-usage".to_string(),
            severity: Severity::Warning,
            message: "Usage of unsafe block detected.".to_string(),
            file: self.file_path.clone(),
            line: Some(node.unsafe_token.span.start().line),
        });
        syn::visit::visit_expr_unsafe(self, node);
    }
}
