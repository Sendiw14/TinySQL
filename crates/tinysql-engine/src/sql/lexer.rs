//! Bounded tokenizer (ADR-02).

use crate::error::{DbError, ErrorCode, Result, Span};

pub const MAX_STATEMENT_BYTES: usize = 262_144;
pub const MAX_TOKENS: usize = 65_536;
pub const MAX_IDENT_BYTES: usize = 64;
pub const MAX_TEXT_BYTES: usize = 3000;

const KEYWORDS: &[&str] = &[
    "AND", "ASC", "BEGIN", "BOOLEAN", "BY", "COMMIT", "COUNT", "CREATE", "DELETE", "DESC", "EXPLAIN",
    "FALSE", "FROM", "INDEX", "INSERT", "INTEGER", "INTO", "IS", "KEY", "LIMIT", "NOT", "NULL", "ON", "OR",
    "ORDER", "PRIMARY", "REAL", "ROLLBACK", "SELECT", "SET", "TABLE", "TEXT", "TRUE", "UPDATE", "VALUES",
    "WHERE",
];

/// Reserved words of features outside v0.3.
const UNSUPPORTED_KEYWORDS: &[&str] =
    &["ALTER", "BETWEEN", "DISTINCT", "DROP", "GROUP", "HAVING", "IN", "JOIN", "LIKE", "OFFSET", "UNION"];

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Keyword(&'static str),
    UnsupportedKeyword(&'static str),
    /// Folded to lowercase.
    Ident(String),
    Integer(i64),
    Real(f64),
    Text(String),
    Punct(&'static str),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub tok: Tok,
    pub span: Span,
}

struct Lexer<'a> {
    src: &'a str,
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn rest(&self) -> &'a [u8] {
        self.src.as_bytes().get(self.pos..).unwrap_or_default()
    }

    fn peek(&self, ahead: usize) -> Option<u8> {
        self.rest().get(ahead).copied()
    }

    /// Length of the run of bytes matching `pred`, starting `from` bytes ahead.
    fn run(&self, from: usize, pred: impl Fn(u8) -> bool) -> usize {
        let rest = self.rest().get(from..).unwrap_or_default();
        rest.iter().take_while(|b| pred(**b)).count()
    }

    fn span(&self, len: usize) -> Span {
        Span { start: self.pos, end: self.pos.saturating_add(len) }
    }

    /// Consumes `len` bytes and returns their span and text.
    fn take(&mut self, len: usize) -> (Span, &'a str) {
        let span = self.span(len);
        self.pos = span.end;
        (span, self.src.get(span.start..span.end).unwrap_or_default())
    }

    fn skip_trivia(&mut self) -> Result<()> {
        loop {
            match (self.peek(0), self.peek(1)) {
                (Some(b' ' | b'\t' | b'\n' | b'\r'), _) => {
                    self.take(1);
                }
                (Some(b'-'), Some(b'-')) => {
                    let len = self.run(0, |b| b != b'\n');
                    self.take(len);
                }
                (Some(b'/'), Some(b'*')) => {
                    let body = self.rest().get(2..).unwrap_or_default();
                    match body.windows(2).position(|w| w == b"*/") {
                        Some(at) => {
                            self.take(at.saturating_add(4));
                        }
                        None => {
                            return Err(DbError::at(
                                ErrorCode::UnterminatedComment,
                                self.span(self.rest().len()),
                                "block comment is not closed",
                            ));
                        }
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn word(&mut self) -> Result<Token> {
        let len = self.run(0, |b| b.is_ascii_alphanumeric() || b == b'_');
        let (span, text) = self.take(len);
        let upper = text.to_ascii_uppercase();
        let find = |list: &'static [&'static str]| list.iter().find(|k| **k == upper).copied();
        let tok = if let Some(k) = find(KEYWORDS) {
            Tok::Keyword(k)
        } else if let Some(k) = find(UNSUPPORTED_KEYWORDS) {
            Tok::UnsupportedKeyword(k)
        } else if len > MAX_IDENT_BYTES {
            return Err(DbError::at(ErrorCode::IdentTooLong, span, "identifier is longer than 64 bytes"));
        } else {
            Tok::Ident(text.to_ascii_lowercase())
        };
        Ok(Token { tok, span })
    }

    fn number(&mut self) -> Result<Token> {
        let sign = usize::from(self.peek(0) == Some(b'-'));
        let body = self.run(sign, |b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.');
        let (span, text) = self.take(sign.saturating_add(body));
        let invalid = || DbError::at(ErrorCode::InvalidNumber, span, "invalid number");
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let unsigned = text.strip_prefix('-').unwrap_or(text);
        let tok = match unsigned.split_once('.') {
            None if digits(unsigned) => Tok::Integer(text.parse().map_err(|_| {
                DbError::at(ErrorCode::IntegerOutOfRange, span, "integer literal out of range")
            })?),
            Some((whole, fraction)) if digits(whole) && digits(fraction) => {
                let v: f64 = text.parse().map_err(|_| invalid())?;
                if !v.is_finite() {
                    return Err(invalid());
                }
                // Also catches negative literals that underflow to -0.0.
                Tok::Real(if v == 0.0 { 0.0 } else { v })
            }
            _ => return Err(invalid()),
        };
        Ok(Token { tok, span })
    }

    fn text(&mut self) -> Result<Token> {
        let mut len: usize = 1;
        loop {
            len = len.saturating_add(self.run(len, |b| b != b'\''));
            if self.peek(len).is_none() {
                return Err(DbError::at(
                    ErrorCode::UnterminatedString,
                    self.span(self.rest().len()),
                    "text literal is not closed",
                ));
            }
            len = len.saturating_add(1);
            if self.peek(len) != Some(b'\'') {
                break;
            }
            len = len.saturating_add(1);
        }
        let (span, raw) = self.take(len);
        let inner = raw.get(1..raw.len().saturating_sub(1)).unwrap_or_default();
        let value = inner.replace("''", "'");
        if value.len() > MAX_TEXT_BYTES {
            return Err(DbError::at(ErrorCode::TextTooLong, span, "text literal is longer than 3000 bytes"));
        }
        Ok(Token { tok: Tok::Text(value), span })
    }

    fn next(&mut self) -> Result<Option<Token>> {
        self.skip_trivia()?;
        let Some(b) = self.peek(0) else { return Ok(None) };
        let after = self.peek(1);
        let (len, punct) = match (b, after) {
            (b'A'..=b'Z' | b'a'..=b'z' | b'_', _) => return self.word().map(Some),
            (b'0'..=b'9' | b'-', _) => return self.number().map(Some),
            (b'.', Some(b'0'..=b'9')) => return self.number().map(Some),
            (b'\'', _) => return self.text().map(Some),
            (b'!', Some(b'=')) => (2, "!="),
            (b'<', Some(b'=')) => (2, "<="),
            (b'>', Some(b'=')) => (2, ">="),
            (b'<', Some(b'>')) => {
                return Err(DbError::at(
                    ErrorCode::UnsupportedOperator,
                    self.span(2),
                    "use != instead of <>",
                ));
            }
            (b'<', _) => (1, "<"),
            (b'>', _) => (1, ">"),
            (b'=', _) => (1, "="),
            (b'(', _) => (1, "("),
            (b')', _) => (1, ")"),
            (b',', _) => (1, ","),
            (b';', _) => (1, ";"),
            (b'*', _) => (1, "*"),
            (b'+', _) => {
                return Err(DbError::at(
                    ErrorCode::UnsupportedOperator,
                    self.span(1),
                    "arithmetic is not supported in TINYSQL v0.3",
                ));
            }
            (b'"', _) => {
                return Err(DbError::at(
                    ErrorCode::UnsupportedQuotedIdent,
                    self.span(1),
                    "quoted identifiers are not supported; text literals use single quotes",
                ));
            }
            _ => {
                let len = self.src.get(self.pos..).and_then(|s| s.chars().next()).map_or(1, char::len_utf8);
                return Err(DbError::at(ErrorCode::UnexpectedChar, self.span(len), "unexpected character"));
            }
        };
        Ok(Some(Token { tok: Tok::Punct(punct), span: self.take(len).0 }))
    }
}

pub fn tokenize(input: &[u8]) -> Result<Vec<Token>> {
    if input.len() > MAX_STATEMENT_BYTES {
        return Err(DbError::new(ErrorCode::StatementTooLong, "statement is longer than 262144 bytes"));
    }
    let src = std::str::from_utf8(input).map_err(|e| {
        let start = e.valid_up_to();
        let span = Span { start, end: start.saturating_add(1) };
        DbError::at(ErrorCode::InvalidUtf8, span, "statement is not valid UTF-8")
    })?;
    let mut lexer = Lexer { src, pos: 0 };
    let mut tokens = Vec::new();
    while let Some(t) = lexer.next()? {
        if tokens.len() == MAX_TOKENS {
            return Err(DbError::at(
                ErrorCode::TooManyTokens,
                t.span,
                "statement has more than 65536 tokens",
            ));
        }
        tokens.push(t);
    }
    Ok(tokens)
}
