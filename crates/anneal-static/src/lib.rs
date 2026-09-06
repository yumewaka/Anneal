pub mod analyzer;
pub mod rules;

pub use analyzer::StaticAnalyzer;
pub use rules::{AnalysisRule, Finding, Severity};
