/// タグフィルター式のパーサーと評価エンジン
///
/// サポートする構文:
///   - 単純タグ: "api"
///   - AND: "api AND smoke"
///   - OR: "web OR native"
///   - NOT: "!slow"
///   - 括弧: "(api OR web) AND !slow"

#[derive(Debug, Clone)]
pub enum TagExpr {
    Tag(String),
    Not(Box<TagExpr>),
    And(Box<TagExpr>, Box<TagExpr>),
    Or(Box<TagExpr>, Box<TagExpr>),
}

impl TagExpr {
    /// フィルター式をパース
    pub fn parse(input: &str) -> Option<Self> {
        let input = input.trim();
        if input.is_empty() {
            return None;
        }
        let tokens = tokenize(input);
        let (expr, _) = parse_or(&tokens, 0)?;
        Some(expr)
    }

    /// タグ一覧に対して式を評価
    pub fn matches(&self, tags: &[String]) -> bool {
        match self {
            TagExpr::Tag(t) => tags.iter().any(|tag| tag == t),
            TagExpr::Not(e) => !e.matches(tags),
            TagExpr::And(a, b) => a.matches(tags) && b.matches(tags),
            TagExpr::Or(a, b) => a.matches(tags) || b.matches(tags),
        }
    }
}

/// タグフィルターでマッチするか (フィルターがNoneなら常にtrue)
pub fn matches_filter(filter: &Option<String>, tags: &[String]) -> bool {
    match filter {
        None => true,
        Some(expr_str) => match TagExpr::parse(expr_str) {
            Some(expr) => expr.matches(tags),
            None => true,
        },
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Tag(String),
    And,
    Or,
    Not,
    LParen,
    RParen,
}

fn tokenize(input: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();

    while let Some(&ch) = chars.peek() {
        match ch {
            ' ' | '\t' => {
                chars.next();
            }
            '(' => {
                tokens.push(Token::LParen);
                chars.next();
            }
            ')' => {
                tokens.push(Token::RParen);
                chars.next();
            }
            '!' => {
                tokens.push(Token::Not);
                chars.next();
            }
            _ => {
                let mut word = String::new();
                while let Some(&c) = chars.peek() {
                    if c == ' ' || c == '\t' || c == '(' || c == ')' {
                        break;
                    }
                    word.push(c);
                    chars.next();
                }
                match word.to_uppercase().as_str() {
                    "AND" => tokens.push(Token::And),
                    "OR" => tokens.push(Token::Or),
                    "NOT" => tokens.push(Token::Not),
                    _ => tokens.push(Token::Tag(word)),
                }
            }
        }
    }

    tokens
}

fn parse_or(tokens: &[Token], pos: usize) -> Option<(TagExpr, usize)> {
    let (mut left, mut pos) = parse_and(tokens, pos)?;

    while pos < tokens.len() && tokens[pos] == Token::Or {
        let (right, new_pos) = parse_and(tokens, pos + 1)?;
        left = TagExpr::Or(Box::new(left), Box::new(right));
        pos = new_pos;
    }

    Some((left, pos))
}

fn parse_and(tokens: &[Token], pos: usize) -> Option<(TagExpr, usize)> {
    let (mut left, mut pos) = parse_not(tokens, pos)?;

    while pos < tokens.len() && tokens[pos] == Token::And {
        let (right, new_pos) = parse_not(tokens, pos + 1)?;
        left = TagExpr::And(Box::new(left), Box::new(right));
        pos = new_pos;
    }

    Some((left, pos))
}

fn parse_not(tokens: &[Token], pos: usize) -> Option<(TagExpr, usize)> {
    if pos < tokens.len() && tokens[pos] == Token::Not {
        let (expr, pos) = parse_primary(tokens, pos + 1)?;
        Some((TagExpr::Not(Box::new(expr)), pos))
    } else {
        parse_primary(tokens, pos)
    }
}

fn parse_primary(tokens: &[Token], pos: usize) -> Option<(TagExpr, usize)> {
    if pos >= tokens.len() {
        return None;
    }

    match &tokens[pos] {
        Token::LParen => {
            let (expr, pos) = parse_or(tokens, pos + 1)?;
            if pos < tokens.len() && tokens[pos] == Token::RParen {
                Some((expr, pos + 1))
            } else {
                Some((expr, pos))
            }
        }
        Token::Tag(name) => Some((TagExpr::Tag(name.clone()), pos + 1)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simple_tag() {
        let expr = TagExpr::parse("api").unwrap();
        assert!(expr.matches(&["api".into(), "smoke".into()]));
        assert!(!expr.matches(&["web".into()]));
    }

    #[test]
    fn test_and() {
        let expr = TagExpr::parse("api AND smoke").unwrap();
        assert!(expr.matches(&["api".into(), "smoke".into()]));
        assert!(!expr.matches(&["api".into()]));
    }

    #[test]
    fn test_or() {
        let expr = TagExpr::parse("api OR web").unwrap();
        assert!(expr.matches(&["api".into()]));
        assert!(expr.matches(&["web".into()]));
        assert!(!expr.matches(&["native".into()]));
    }

    #[test]
    fn test_not() {
        let expr = TagExpr::parse("!slow").unwrap();
        assert!(expr.matches(&["api".into()]));
        assert!(!expr.matches(&["slow".into()]));
    }

    #[test]
    fn test_complex() {
        let expr = TagExpr::parse("(api OR web) AND !slow").unwrap();
        assert!(expr.matches(&["api".into(), "fast".into()]));
        assert!(!expr.matches(&["api".into(), "slow".into()]));
        assert!(!expr.matches(&["native".into()]));
    }

    #[test]
    fn test_matches_filter_none() {
        assert!(matches_filter(&None, &["any".into()]));
    }

    #[test]
    fn test_matches_filter_expr() {
        let filter = Some("api AND !slow".to_string());
        assert!(matches_filter(&filter, &["api".into(), "fast".into()]));
        assert!(!matches_filter(&filter, &["api".into(), "slow".into()]));
    }
}
