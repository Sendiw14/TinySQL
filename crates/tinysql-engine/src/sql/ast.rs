//! Syntax tree. `Expr` is generic so the binder reuses it with resolved columns and values.

use crate::error::Span;
use crate::value::{DataType, Value};
use std::cmp::Ordering;

#[derive(Debug, Clone, PartialEq)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Literal {
    pub value: Value,
    pub span: Span,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    pub fn symbol(self) -> &'static str {
        match self {
            CmpOp::Eq => "=",
            CmpOp::Ne => "!=",
            CmpOp::Lt => "<",
            CmpOp::Le => "<=",
            CmpOp::Gt => ">",
            CmpOp::Ge => ">=",
        }
    }

    pub fn matches(self, ord: Ordering) -> bool {
        match self {
            CmpOp::Eq => ord.is_eq(),
            CmpOp::Ne => ord.is_ne(),
            CmpOp::Lt => ord.is_lt(),
            CmpOp::Le => ord.is_le(),
            CmpOp::Gt => ord.is_gt(),
            CmpOp::Ge => ord.is_ge(),
        }
    }
}

/// `Or` and `And` hold flat operand lists, so long chains never recurse.
#[derive(Debug, Clone, PartialEq)]
pub enum Expr<C, L> {
    Or(Vec<Expr<C, L>>),
    And(Vec<Expr<C, L>>),
    Not(Box<Expr<C, L>>),
    Cmp { column: C, op: CmpOp, literal: L },
    IsNull { column: C, negated: bool },
}

pub type Predicate = Expr<Ident, Literal>;

#[derive(Debug, Clone, PartialEq)]
pub struct ColumnDef {
    pub name: Ident,
    pub data_type: DataType,
    pub primary_key: bool,
    pub not_null: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Projection {
    All,
    Columns(Vec<Ident>),
    Count,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Select {
    pub projection: Projection,
    pub table: Ident,
    pub filter: Option<Predicate>,
    /// Column and `true` for DESC.
    pub order_by: Option<(Ident, bool)>,
    pub limit: Option<u64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    CreateTable { name: Ident, columns: Vec<ColumnDef> },
    CreateIndex { name: Ident, table: Ident, column: Ident },
    Insert { table: Ident, columns: Vec<Ident>, values: Vec<Literal> },
    Select(Select),
    Update { table: Ident, assignments: Vec<(Ident, Literal)>, filter: Predicate },
    Delete { table: Ident, filter: Predicate },
    Begin,
    Commit,
    Rollback,
    Explain(Select),
}

impl Statement {
    pub fn is_write(&self) -> bool {
        use Statement as S;
        matches!(
            self,
            S::CreateTable { .. }
                | S::CreateIndex { .. }
                | S::Insert { .. }
                | S::Update { .. }
                | S::Delete { .. }
        )
    }
}
