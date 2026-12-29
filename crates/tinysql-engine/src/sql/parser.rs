//! Recursive-descent parser for the v0.3 grammar. Recursion is bounded by `MAX_NESTING`.

use super::ast::*;
use super::lexer::{Tok, Token, tokenize};
use crate::error::{DbError, ErrorCode, Result, Span};
use crate::value::{DataType, Value};

pub const MAX_NESTING: usize = 32;

struct Parser<'a> {
    sql: &'a [u8],
    tokens: Vec<Token>,
    pos: usize,
    depth: usize,
}

pub fn parse(sql: &[u8]) -> Result<Statement> {
    let tokens = tokenize(sql)?;
    let mut p = Parser { sql, tokens, pos: 0, depth: 0 };
    match p.peek() {
        None => return Err(DbError::new(ErrorCode::EmptyStatement, "no statement")),
        Some(Tok::Punct(";")) => return Err(p.fail(ErrorCode::EmptyStatement, "no statement")),
        _ => {}
    }
    let statement = p.statement()?;
    p.finish()?;
    Ok(statement)
}

impl Parser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.pos).map(|t| &t.tok)
    }

    /// Span of the current token, or an empty span at the end of input.
    fn span(&self) -> Span {
        let end = self.sql.len();
        self.tokens.get(self.pos).map_or(Span { start: end, end }, |t| t.span)
    }

    fn advance(&mut self) {
        self.pos = self.pos.saturating_add(1);
    }

    fn fail(&self, code: ErrorCode, message: impl Into<String>) -> DbError {
        DbError::at(code, self.span(), message)
    }

    /// The error for a token that does not fit here.
    fn unexpected(&self, expected: &str) -> DbError {
        match self.peek() {
            None | Some(Tok::Punct(";")) => {
                self.fail(ErrorCode::UnexpectedEnd, format!("statement ended early; expected {expected}"))
            }
            Some(Tok::UnsupportedKeyword(k)) => {
                self.fail(ErrorCode::UnsupportedKeyword, format!("{k} is not supported in TINYSQL v0.3"))
            }
            Some(_) => self.fail(ErrorCode::UnexpectedToken, format!("expected {expected}")),
        }
    }

    fn accept(&mut self, tok: &Tok) -> bool {
        let hit = self.peek() == Some(tok);
        if hit {
            self.advance();
        }
        hit
    }

    fn accept_kw(&mut self, k: &'static str) -> bool {
        self.accept(&Tok::Keyword(k))
    }

    fn accept_punct(&mut self, p: &'static str) -> bool {
        self.accept(&Tok::Punct(p))
    }

    fn kw(&mut self, k: &'static str) -> Result<()> {
        if self.accept_kw(k) { Ok(()) } else { Err(self.unexpected(k)) }
    }

    fn punct(&mut self, p: &'static str) -> Result<()> {
        if self.accept_punct(p) { Ok(()) } else { Err(self.unexpected(p)) }
    }

    fn ident(&mut self, what: &str) -> Result<Ident> {
        let span = self.span();
        match self.peek() {
            Some(Tok::Ident(name)) => {
                let name = name.clone();
                self.advance();
                Ok(Ident { name, span })
            }
            Some(Tok::Keyword(k)) => Err(self.fail(
                ErrorCode::ReservedIdent,
                format!("{k} is a reserved keyword and cannot be used as {what}"),
            )),
            _ => Err(self.unexpected(what)),
        }
    }

    fn list<T>(&mut self, mut item: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let mut out = vec![item(self)?];
        while self.accept_punct(",") {
            out.push(item(self)?);
        }
        Ok(out)
    }

    fn literal(&mut self) -> Result<Literal> {
        let span = self.span();
        let value = match self.peek() {
            Some(Tok::Integer(v)) => Value::Integer(*v),
            Some(Tok::Real(v)) => Value::Real(*v),
            Some(Tok::Text(v)) => Value::Text(v.clone()),
            Some(Tok::Keyword("TRUE")) => Value::Boolean(true),
            Some(Tok::Keyword("FALSE")) => Value::Boolean(false),
            Some(Tok::Keyword("NULL")) => Value::Null,
            Some(Tok::Ident(_)) => {
                return Err(self.fail(
                    ErrorCode::UnsupportedSyntax,
                    "only a literal is supported here, not a column or expression",
                ));
            }
            _ => return Err(self.unexpected("a literal")),
        };
        self.advance();
        Ok(Literal { value, span })
    }

    fn statement(&mut self) -> Result<Statement> {
        if self.accept_kw("CREATE") {
            if self.accept_kw("TABLE") {
                return self.create_table();
            }
            if self.accept_kw("INDEX") {
                let name = self.ident("an index name")?;
                self.kw("ON")?;
                let table = self.ident("a table name")?;
                self.punct("(")?;
                let column = self.ident("a column name")?;
                self.punct(")")?;
                return Ok(Statement::CreateIndex { name, table, column });
            }
            return Err(self.unexpected("TABLE or INDEX"));
        }
        if self.accept_kw("INSERT") {
            self.kw("INTO")?;
            let table = self.ident("a table name")?;
            self.punct("(")?;
            let columns = self.list(|p| p.ident("a column name"))?;
            self.punct(")")?;
            self.kw("VALUES")?;
            self.punct("(")?;
            let values = self.list(Self::literal)?;
            self.punct(")")?;
            return Ok(Statement::Insert { table, columns, values });
        }
        if self.accept_kw("SELECT") {
            return self.select().map(Statement::Select);
        }
        if self.accept_kw("UPDATE") {
            let table = self.ident("a table name")?;
            self.kw("SET")?;
            let assignments = self.list(|p| {
                let column = p.ident("a column name")?;
                p.punct("=")?;
                Ok((column, p.literal()?))
            })?;
            self.kw("WHERE")?;
            return Ok(Statement::Update { table, assignments, filter: self.predicate()? });
        }
        if self.accept_kw("DELETE") {
            self.kw("FROM")?;
            let table = self.ident("a table name")?;
            self.kw("WHERE")?;
            return Ok(Statement::Delete { table, filter: self.predicate()? });
        }
        if self.accept_kw("EXPLAIN") {
            self.kw("SELECT")?;
            return self.select().map(Statement::Explain);
        }
        if self.accept_kw("BEGIN") {
            return Ok(Statement::Begin);
        }
        if self.accept_kw("COMMIT") {
            return Ok(Statement::Commit);
        }
        if self.accept_kw("ROLLBACK") {
            return Ok(Statement::Rollback);
        }
        Err(self.unexpected("a statement"))
    }

    fn create_table(&mut self) -> Result<Statement> {
        let name = self.ident("a table name")?;
        self.punct("(")?;
        let columns = self.list(|p| {
            let name = p.ident("a column name")?;
            let data_type = if p.accept_kw("INTEGER") {
                DataType::Integer
            } else if p.accept_kw("REAL") {
                DataType::Real
            } else if p.accept_kw("TEXT") {
                DataType::Text
            } else if p.accept_kw("BOOLEAN") {
                DataType::Boolean
            } else {
                return Err(p.unexpected("INTEGER, REAL, TEXT or BOOLEAN"));
            };
            let primary_key = p.accept_kw("PRIMARY");
            if primary_key {
                p.kw("KEY")?;
            }
            let not_null = p.accept_kw("NOT");
            if not_null {
                p.kw("NULL")?;
            }
            Ok(ColumnDef { name, data_type, primary_key, not_null })
        })?;
        self.punct(")")?;
        Ok(Statement::CreateTable { name, columns })
    }

    fn select(&mut self) -> Result<Select> {
        let projection = if self.accept_punct("*") {
            Projection::All
        } else if self.accept_kw("COUNT") {
            self.punct("(")?;
            if matches!(self.peek(), Some(Tok::Ident(_))) {
                return Err(self.fail(ErrorCode::UnsupportedSyntax, "only COUNT(*) is supported"));
            }
            self.punct("*")?;
            self.punct(")")?;
            Projection::Count
        } else {
            Projection::Columns(self.list(|p| match p.peek() {
                Some(Tok::Keyword("FROM")) => Err(p.unexpected("a column list or * after SELECT")),
                _ => p.ident("a column name"),
            })?)
        };
        self.kw("FROM")?;
        let table = self.ident("a table name")?;
        let filter = if self.accept_kw("WHERE") { Some(self.predicate()?) } else { None };
        let (mut order_by, mut limit) = (None, None);
        if projection != Projection::Count {
            if self.accept_kw("ORDER") {
                self.kw("BY")?;
                let column = self.ident("a column name")?;
                let desc = !self.accept_kw("ASC") && self.accept_kw("DESC");
                if self.peek() == Some(&Tok::Punct(",")) {
                    return Err(self.fail(ErrorCode::UnsupportedSyntax, "ORDER BY supports one column"));
                }
                order_by = Some((column, desc));
            }
            if self.accept_kw("LIMIT") {
                limit = Some(self.limit()?);
            }
        }
        Ok(Select { projection, table, filter, order_by, limit })
    }

    fn limit(&mut self) -> Result<u64> {
        let signed = self.sql.get(self.span().start) == Some(&b'-');
        match self.peek() {
            Some(Tok::Integer(v)) if !signed => {
                let n = v.unsigned_abs();
                self.advance();
                Ok(n)
            }
            _ => Err(self.unexpected("a non-negative integer after LIMIT")),
        }
    }

    fn enter(&mut self) -> Result<()> {
        if self.depth == MAX_NESTING {
            return Err(self.fail(ErrorCode::NestingDepth, "predicate is nested more than 32 levels deep"));
        }
        self.depth = self.depth.saturating_add(1);
        self.advance();
        Ok(())
    }

    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }

    fn predicate(&mut self) -> Result<Predicate> {
        self.chain("OR", Expr::Or, |p| p.chain("AND", Expr::And, Self::not_expr))
    }

    fn chain(
        &mut self,
        op: &'static str,
        join: fn(Vec<Predicate>) -> Predicate,
        operand: impl Fn(&mut Self) -> Result<Predicate>,
    ) -> Result<Predicate> {
        let first = operand(self)?;
        if self.peek() != Some(&Tok::Keyword(op)) {
            return Ok(first);
        }
        let mut operands = vec![first];
        while self.accept_kw(op) {
            operands.push(operand(self)?);
        }
        Ok(join(operands))
    }

    fn not_expr(&mut self) -> Result<Predicate> {
        if self.peek() != Some(&Tok::Keyword("NOT")) {
            return self.atom();
        }
        self.enter()?;
        let inner = self.atom()?;
        self.leave();
        Ok(Expr::Not(Box::new(inner)))
    }

    fn atom(&mut self) -> Result<Predicate> {
        match self.peek() {
            Some(Tok::Punct("(")) => {
                self.enter()?;
                let inner = self.predicate()?;
                self.punct(")")?;
                self.leave();
                return Ok(inner);
            }
            Some(Tok::Integer(_) | Tok::Real(_) | Tok::Text(_) | Tok::Keyword("TRUE" | "FALSE" | "NULL")) => {
                return Err(
                    self.fail(ErrorCode::UnsupportedSyntax, "a comparison must start with a column name")
                );
            }
            _ => {}
        }
        let column = self.ident("a column name")?;
        if self.accept_kw("IS") {
            let negated = self.accept_kw("NOT");
            self.kw("NULL")?;
            return Ok(Expr::IsNull { column, negated });
        }
        let op = match self.peek() {
            Some(Tok::Punct("=")) => CmpOp::Eq,
            Some(Tok::Punct("!=")) => CmpOp::Ne,
            Some(Tok::Punct("<")) => CmpOp::Lt,
            Some(Tok::Punct("<=")) => CmpOp::Le,
            Some(Tok::Punct(">")) => CmpOp::Gt,
            Some(Tok::Punct(">=")) => CmpOp::Ge,
            _ => return Err(self.unexpected("a comparison operator or IS")),
        };
        self.advance();
        Ok(Expr::Cmp { column, op, literal: self.literal()? })
    }

    fn finish(&mut self) -> Result<()> {
        if self.accept_punct(";") {
            return match self.peek() {
                None => Ok(()),
                Some(_) => Err(self.fail(
                    ErrorCode::MultipleStatements,
                    "multiple statements are not supported; send one at a time",
                )),
            };
        }
        match self.peek() {
            None => Ok(()),
            Some(_) => Err(self.unexpected("the end of the statement")),
        }
    }
}
