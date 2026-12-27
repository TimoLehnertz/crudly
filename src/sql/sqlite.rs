use crate::sql::{
    ConflictSql, LastInsertedRowId, OnConflict, OnConflictSyntax, RowsAffected, SqlDialect,
    generic_insert_or_ignore_returning_id, generic_insert_returning_id, standard_conflict_sql,
};
use crate::{
    CrudlyDefault, DBAssignedId, InsertWithoutId, InsertWithoutIdOrIgnore, IntoRow, Schema,
};
use sqlx::sqlite::SqliteQueryResult;
use sqlx::{Executor, Sqlite};
use std::future::Future;

impl SqlDialect for Sqlite {
    fn format_placeholder(_idx: usize) -> String {
        "?".to_string()
    }
}

impl OnConflictSyntax for Sqlite {
    fn conflict_sql(on_conflict: &OnConflict) -> ConflictSql {
        standard_conflict_sql::<Sqlite>(on_conflict)
    }

    /// SQLite does not accept an `ON CONFLICT` clause after `DEFAULT VALUES`, so skipping a
    /// conflicting row of defaults uses `INSERT OR IGNORE` instead. An update is not expressible
    /// there and keeps the regular clause, which SQLite rejects.
    fn defaults_conflict_sql(on_conflict: &OnConflict) -> ConflictSql {
        match on_conflict {
            OnConflict::DoNothing => ConflictSql {
                insert_into: "INSERT OR IGNORE INTO",
                suffix: String::new(),
            },
            OnConflict::Update { columns, .. } if columns.is_empty() => ConflictSql {
                insert_into: "INSERT OR IGNORE INTO",
                suffix: String::new(),
            },
            _ => standard_conflict_sql::<Sqlite>(on_conflict),
        }
    }
}

impl RowsAffected for SqliteQueryResult {
    fn rows_affected(&self) -> u64 {
        self.rows_affected()
    }
}

impl LastInsertedRowId for SqliteQueryResult {
    fn last_insert_rowid(&self) -> i64 {
        self.last_insert_rowid()
    }
}

impl<T> InsertWithoutId<Sqlite> for T
where
    T: CrudlyDefault + Schema + IntoRow<Sqlite> + DBAssignedId + Send,
{
    fn insert<'c, E>(self, executor: E) -> impl Future<Output = sqlx::Result<i64>> + Send
    where
        E: Executor<'c, Database = Sqlite>,
    {
        async { generic_insert_returning_id::<Self, Sqlite>(executor, self).await }
    }
}

impl<T> InsertWithoutIdOrIgnore<Sqlite> for T
where
    T: CrudlyDefault + Schema + IntoRow<Sqlite> + DBAssignedId + Send,
{
    fn insert_or_ignore<'c, E>(
        self,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<Option<i64>>> + Send
    where
        E: Executor<'c, Database = Sqlite>,
    {
        async { generic_insert_or_ignore_returning_id::<Self, Sqlite>(executor, self).await }
    }
}
