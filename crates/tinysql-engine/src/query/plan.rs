//! Deterministic plan rules (ADR-04). `EXPLAIN` prints the same object the executor runs.

use super::binder::{self, Filter};
use crate::error::Result;
use crate::sql::ast::{CmpOp, Expr, Projection, Select};
use crate::storage::catalog::{Catalog, Table};
use crate::value::Value;
use std::sync::Arc;

/// How rows are found. Conditions are on the primary key or the indexed column: either one `=`, or ranges.
#[derive(Debug, Clone, PartialEq)]
pub enum Access {
    HeapScan,
    Primary(Vec<(CmpOp, i64)>),
    Secondary(Vec<(CmpOp, i64)>),
}

impl Access {
    /// Inclusive key range, or `None` when no value can match.
    pub fn bounds(conditions: &[(CmpOp, i64)]) -> Option<(i64, i64)> {
        let (mut low, mut high) = (i64::MIN, i64::MAX);
        for (op, v) in conditions {
            match op {
                CmpOp::Eq => (low, high) = (low.max(*v), high.min(*v)),
                CmpOp::Ge => low = low.max(*v),
                CmpOp::Gt => low = low.max(v.checked_add(1)?),
                CmpOp::Le => high = high.min(*v),
                CmpOp::Lt => high = high.min(v.checked_sub(1)?),
                CmpOp::Ne => {}
            }
        }
        (low <= high).then_some((low, high))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub table: Arc<Table>,
    pub access: Access,
    pub residual: Option<Filter>,
    /// Column and `true` for DESC.
    pub sort: Option<(usize, bool)>,
    /// `None` is `COUNT(*)`.
    pub projection: Option<Vec<usize>>,
    pub limit: Option<u64>,
}

/// Picks the access path and leaves everything it does not guarantee in the residual filter.
pub fn access(table: &Table, filter: Option<Filter>) -> (Access, Option<Filter>) {
    let Some(filter) = filter else { return (Access::HeapScan, None) };
    let mut conjuncts = match filter {
        Expr::And(list) => list,
        other => vec![other],
    };
    let mut take = |target: usize| {
        let condition = |e: &Filter| match e {
            Expr::Cmp { column, op, literal: Value::Integer(v) } if *column == target && *op != CmpOp::Ne => {
                Some((*op, *v))
            }
            _ => None,
        };
        let equality = conjuncts.iter().position(|e| condition(e).is_some_and(|(op, _)| op == CmpOp::Eq));
        if let Some(i) = equality {
            return condition(&conjuncts.remove(i)).into_iter().collect::<Vec<_>>();
        }
        let conditions: Vec<_> = conjuncts.iter().filter_map(condition).collect();
        conjuncts.retain(|e| condition(e).is_none());
        conditions
    };
    let mut access = Access::HeapScan;
    let primary = take(table.pk);
    if !primary.is_empty() {
        access = Access::Primary(primary);
    } else if let Some(index) = &table.index {
        let secondary = take(index.column);
        if !secondary.is_empty() {
            access = Access::Secondary(secondary);
        }
    }
    let residual = match conjuncts.len() {
        0 => None,
        1 => conjuncts.pop(),
        _ => Some(Expr::And(conjuncts)),
    };
    (access, residual)
}

pub fn select(catalog: &Catalog, s: Select) -> Result<Plan> {
    let position = binder::table(catalog, &s.table)?;
    let table = Arc::clone(&catalog.tables[position]);
    let projection = match s.projection {
        Projection::All => Some((0..table.columns.len()).collect()),
        Projection::Columns(names) => {
            Some(names.iter().map(|n| binder::column(&table, n)).collect::<Result<_>>()?)
        }
        Projection::Count => None,
    };
    let filter = s.filter.map(|f| binder::filter(&table, f)).transpose()?;
    let sort = s.order_by.map(|(c, desc)| binder::column(&table, &c).map(|c| (c, desc))).transpose()?;
    let (access, residual) = access(&table, filter);
    Ok(Plan { table, access, residual, sort, projection, limit: s.limit })
}

impl Plan {
    fn name(&self, column: usize) -> &str {
        self.table.columns.get(column).map_or("?", |c| &c.name)
    }

    /// API name of the access path, its column and its conditions.
    pub fn access_parts(&self) -> (&'static str, Option<&str>, &[(CmpOp, i64)]) {
        let is_lookup = |c: &[(CmpOp, i64)]| matches!(c, [(CmpOp::Eq, _)]);
        match &self.access {
            Access::HeapScan => ("heap_scan", None, &[]),
            Access::Primary(c) => {
                (if is_lookup(c) { "pk_lookup" } else { "pk_range" }, Some(self.name(self.table.pk)), c)
            }
            Access::Secondary(c) => {
                let column = self.table.index.as_ref().map(|i| self.name(i.column));
                (if is_lookup(c) { "index_lookup" } else { "index_range" }, column, c)
            }
        }
    }

    pub fn residual_text(&self) -> Option<String> {
        self.residual.as_ref().map(|r| self.render(r))
    }

    pub fn sort_parts(&self) -> Option<(&str, &'static str)> {
        self.sort.map(|(c, desc)| (self.name(c), if desc { "DESC" } else { "ASC" }))
    }

    pub fn projection_names(&self) -> Vec<&str> {
        match &self.projection {
            None => vec!["COUNT(*)"],
            Some(columns) => columns.iter().map(|c| self.name(*c)).collect(),
        }
    }

    fn render(&self, e: &Filter) -> String {
        let join = |list: &[Filter], op: &str| {
            let parts: Vec<String> = list
                .iter()
                .map(|e| match e {
                    Expr::Or(_) => format!("({})", self.render(e)),
                    Expr::And(_) if op == " AND " => format!("({})", self.render(e)),
                    _ => self.render(e),
                })
                .collect();
            parts.join(op)
        };
        match e {
            Expr::Or(list) => join(list, " OR "),
            Expr::And(list) => join(list, " AND "),
            Expr::Not(inner) => match **inner {
                Expr::Cmp { .. } | Expr::IsNull { .. } => format!("NOT {}", self.render(inner)),
                _ => format!("NOT ({})", self.render(inner)),
            },
            Expr::Cmp { column, op, literal } => format!("{} {} {literal}", self.name(*column), op.symbol()),
            Expr::IsNull { column, negated } => {
                format!("{} IS {}NULL", self.name(*column), if *negated { "NOT " } else { "" })
            }
        }
    }

    /// One line per step, in the order shown to users.
    pub fn text(&self) -> String {
        let (kind, column, conditions) = self.access_parts();
        let table = &self.table.name;
        let column = column.unwrap_or_default();
        let conditions: Vec<String> =
            conditions.iter().map(|(op, v)| format!("{table}.{column} {} {v}", op.symbol())).collect();
        let mut lines = vec![match kind {
            "heap_scan" => format!("HEAP SCAN {table}"),
            _ => format!("{} {}", kind.replace('_', " ").to_uppercase(), conditions.join(" AND ")),
        }];
        lines.extend(self.residual_text().map(|r| format!("FILTER {r}")));
        lines.extend(self.sort_parts().map(|(c, d)| format!("SORT {c} {d}")));
        lines.extend(self.limit.map(|n| format!("LIMIT {n}")));
        lines.push(format!("PROJECT {}", self.projection_names().join(", ")));
        lines.join("\n")
    }
}
