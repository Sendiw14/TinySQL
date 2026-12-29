//! Typed errors. Codes and categories are registered in `docs/error-codes.md`.

use std::fmt;

/// Half-open byte range into the submitted SQL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

macro_rules! codes {
    ($($category:literal: $($variant:ident = $name:literal),+;)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum ErrorCode { $($($variant,)+)+ }

        impl ErrorCode {
            pub const ALL: &'static [ErrorCode] = &[$($(ErrorCode::$variant,)+)+];

            pub fn as_str(self) -> &'static str {
                match self { $($(ErrorCode::$variant => $name,)+)+ }
            }

            pub fn category(self) -> &'static str {
                match self { $($(ErrorCode::$variant)|+ => $category,)+ }
            }
        }
    };
}

codes! {
    "syntax": InvalidUtf8 = "SYNTAX_INVALID_UTF8", UnexpectedChar = "SYNTAX_UNEXPECTED_CHAR",
        UnterminatedString = "SYNTAX_UNTERMINATED_STRING", UnterminatedComment = "SYNTAX_UNTERMINATED_COMMENT",
        InvalidNumber = "SYNTAX_INVALID_NUMBER", IntegerOutOfRange = "SYNTAX_INTEGER_OUT_OF_RANGE",
        IdentTooLong = "SYNTAX_IDENT_TOO_LONG", ReservedIdent = "SYNTAX_RESERVED_IDENT",
        UnexpectedToken = "SYNTAX_UNEXPECTED_TOKEN", UnexpectedEnd = "SYNTAX_UNEXPECTED_END",
        MultipleStatements = "SYNTAX_MULTIPLE_STATEMENTS", EmptyStatement = "SYNTAX_EMPTY_STATEMENT";
    "unsupported": UnsupportedKeyword = "UNSUPPORTED_KEYWORD", UnsupportedOperator = "UNSUPPORTED_OPERATOR",
        UnsupportedQuotedIdent = "UNSUPPORTED_QUOTED_IDENT", UnsupportedSyntax = "UNSUPPORTED_SYNTAX";
    "unknown_name": UnknownTable = "UNKNOWN_TABLE", UnknownColumn = "UNKNOWN_COLUMN";
    "duplicate": DuplicateTable = "DUPLICATE_TABLE", DuplicateColumn = "DUPLICATE_COLUMN",
        DuplicateIndex = "DUPLICATE_INDEX";
    "schema": PkRequired = "SCHEMA_PK_REQUIRED", PkNotInteger = "SCHEMA_PK_NOT_INTEGER",
        IndexColumnType = "SCHEMA_INDEX_COLUMN_TYPE", IndexOnPk = "SCHEMA_INDEX_ON_PK",
        TooManyColumns = "SCHEMA_TOO_MANY_COLUMNS", TooManyTables = "SCHEMA_TOO_MANY_TABLES";
    "type": TypeMismatch = "TYPE_MISMATCH";
    "constraint": NotNull = "CONSTRAINT_NOT_NULL", PrimaryKey = "CONSTRAINT_PRIMARY_KEY",
        PkUpdate = "CONSTRAINT_PK_UPDATE", InsertColumnCount = "INSERT_COLUMN_COUNT",
        InsertDuplicateColumn = "INSERT_DUPLICATE_COLUMN", InsertMissingRequired = "INSERT_MISSING_REQUIRED",
        UpdateDuplicateColumn = "UPDATE_DUPLICATE_COLUMN";
    "transaction": TxnAlreadyActive = "TXN_ALREADY_ACTIVE", TxnNotActive = "TXN_NOT_ACTIVE",
        TxnAborted = "TXN_ABORTED", TxnDdl = "TXN_DDL_IN_TRANSACTION", TxnNotOverHttp = "TXN_NOT_OVER_HTTP";
    "resource_limit": StatementTooLong = "LIMIT_STATEMENT_TOO_LONG", TooManyTokens = "LIMIT_TOO_MANY_TOKENS",
        NestingDepth = "LIMIT_NESTING_DEPTH", TextTooLong = "LIMIT_TEXT_TOO_LONG",
        RowTooLarge = "LIMIT_ROW_TOO_LARGE", ResultRows = "LIMIT_RESULT_ROWS",
        ResponseBytes = "LIMIT_RESPONSE_BYTES", RowsExamined = "LIMIT_ROWS_EXAMINED",
        SortInput = "LIMIT_SORT_INPUT", TxnDirtyPages = "LIMIT_TXN_DIRTY_PAGES", NoSpace = "NO_SPACE";
    "locked": Locked = "LOCKED";
    "format": FormatVersion = "FORMAT_VERSION";
    "corrupt": CorruptFile = "CORRUPT_FILE", CorruptWal = "CORRUPT_WAL";
    "io": Io = "IO_ERROR", UnsupportedFilesystem = "UNSUPPORTED_FILESYSTEM",
        UnsupportedPath = "UNSUPPORTED_PATH", NotFound = "NOT_FOUND", AlreadyExists = "ALREADY_EXISTS";
    "commit_outcome": CommitOutcomeUncertain = "COMMIT_OUTCOME_UNCERTAIN",
        ReadOnlyDegraded = "READ_ONLY_DEGRADED", Quarantined = "QUARANTINED";
}

/// Messages never contain SQL literal values, file contents or absolute paths (ADR-07).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DbError {
    pub code: ErrorCode,
    pub message: String,
    pub span: Option<Span>,
}

pub type Result<T> = std::result::Result<T, DbError>;

impl DbError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        DbError { code, message: message.into(), span: None }
    }

    pub fn at(code: ErrorCode, span: Span, message: impl Into<String>) -> Self {
        DbError { code, message: message.into(), span: Some(span) }
    }

    pub fn corrupt(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::CorruptFile, message)
    }
}

impl fmt::Display for DbError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code.as_str(), self.message)
    }
}

impl std::error::Error for DbError {}

impl From<std::io::Error> for DbError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        match e.kind() {
            K::StorageFull | K::QuotaExceeded | K::FileTooLarge => {
                Self::new(ErrorCode::NoSpace, "the disk is full")
            }
            // The kind only: an OS message may carry a path.
            kind => Self::new(ErrorCode::Io, format!("operating system I/O error ({kind})")),
        }
    }
}
