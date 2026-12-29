//! The engine's public entry point: one statement at a time, with transaction state (ADR-02).

use crate::error::{DbError, ErrorCode, Result};
use crate::query::executor::{self, ColumnMeta};
use crate::query::plan::{self, Plan};
use crate::sql::ast::Statement;
use crate::sql::parser::parse;
use crate::storage::catalog::Catalog;
use crate::storage::pager::Pager;
use crate::storage::{check, heap};
use crate::value::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TxnState {
    Idle,
    Active,
    /// A statement failed; only `ROLLBACK` is accepted.
    Aborted,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Rows { columns: Vec<ColumnMeta>, rows: Vec<Vec<Value>> },
    Affected(u64),
    TableCreated(String),
    IndexCreated(String),
    Plan(Box<Plan>),
    Begun,
    Committed,
    RolledBack,
}

pub struct Database {
    pager: Pager,
    /// Catalog as the current transaction sees it.
    catalog: Catalog,
    committed_catalog: Catalog,
    state: TxnState,
}

impl Database {
    /// A database that lives only as long as this value.
    pub fn in_memory() -> Result<Self> {
        Self::from_pager(Pager::in_memory([0; 16]))
    }

    fn from_pager(pager: Pager) -> Result<Self> {
        let catalog = heap::load_catalog(&pager)?;
        Ok(Database { pager, committed_catalog: catalog.clone(), catalog, state: TxnState::Idle })
    }

    pub fn state(&self) -> TxnState {
        self.state
    }

    /// Committed table definitions.
    pub fn schema(&self) -> &Catalog {
        &self.committed_catalog
    }

    /// Full integrity check of the current state. Reads every page.
    pub fn check(&self) -> Result<()> {
        check::check(&self.pager, &self.catalog)
    }

    /// Runs one statement. Any error inside a transaction aborts it until `ROLLBACK`.
    pub fn execute(&mut self, sql: &[u8]) -> Result<Outcome> {
        let parsed = parse(sql);
        if self.state == TxnState::Aborted && parsed != Ok(Statement::Rollback) {
            return Err(DbError::new(ErrorCode::TxnAborted, "transaction is aborted; run ROLLBACK"));
        }
        let result = parsed.and_then(|statement| self.run(statement));
        if result.is_err() {
            self.discard();
            if self.state == TxnState::Active {
                self.state = TxnState::Aborted;
            }
        }
        result
    }

    fn discard(&mut self) {
        self.pager.rollback();
        self.catalog = self.committed_catalog.clone();
    }

    fn run(&mut self, statement: Statement) -> Result<Outcome> {
        let active = self.state == TxnState::Active;
        let (pager, catalog) = (&mut self.pager, &mut self.catalog);
        let outcome = match statement {
            Statement::Begin if active => {
                return Err(DbError::new(ErrorCode::TxnAlreadyActive, "a transaction is already active"));
            }
            Statement::Begin => {
                self.state = TxnState::Active;
                return Ok(Outcome::Begun);
            }
            Statement::Commit | Statement::Rollback if self.state == TxnState::Idle => {
                return Err(DbError::new(ErrorCode::TxnNotActive, "no transaction is active"));
            }
            Statement::Commit => {
                self.commit()?;
                self.state = TxnState::Idle;
                return Ok(Outcome::Committed);
            }
            Statement::Rollback => {
                self.discard();
                self.state = TxnState::Idle;
                return Ok(Outcome::RolledBack);
            }
            Statement::CreateTable { .. } | Statement::CreateIndex { .. } if active => {
                let message = "CREATE is not allowed inside a transaction";
                return Err(DbError::new(ErrorCode::TxnDdl, message));
            }
            Statement::Select(s) => {
                let rows = executor::select(pager, &plan::select(catalog, s)?)?;
                return Ok(Outcome::Rows { columns: rows.columns, rows: rows.rows });
            }
            Statement::Explain(s) => return Ok(Outcome::Plan(Box::new(plan::select(catalog, s)?))),
            Statement::CreateTable { name, columns } => {
                executor::create_table(pager, catalog, &name, columns)?;
                Outcome::TableCreated(name.name)
            }
            Statement::CreateIndex { name, table, column } => {
                executor::create_index(pager, catalog, &name, &table, &column)?;
                Outcome::IndexCreated(name.name)
            }
            Statement::Insert { table, columns, values } => {
                Outcome::Affected(executor::insert(pager, catalog, &table, &columns, values)?)
            }
            Statement::Update { table, assignments, filter } => {
                Outcome::Affected(executor::update(pager, catalog, &table, assignments, filter)?)
            }
            Statement::Delete { table, filter } => {
                Outcome::Affected(executor::delete(pager, catalog, &table, filter)?)
            }
        };
        if !active {
            self.commit()?;
        }
        Ok(outcome)
    }

    fn commit(&mut self) -> Result<()> {
        self.pager.commit()?;
        self.committed_catalog = self.catalog.clone();
        Ok(())
    }
}
