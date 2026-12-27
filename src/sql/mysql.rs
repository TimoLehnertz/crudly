use crate::sql::{
    ConflictSql, LastInsertedRowId, OnConflict, OnConflictSyntax, RowsAffected, SqlDialect,
    generic_insert_or_ignore_returning_id, generic_insert_returning_id, quoted,
};
use crate::{
    CrudlyDefault, DBAssignedId, InsertWithoutId, InsertWithoutIdOrIgnore, IntoRow, Schema,
};
use sqlx::mysql::MySqlQueryResult;
use sqlx::{Executor, MySql};
use std::future::Future;

impl SqlDialect for MySql {
    fn format_placeholder(_idx: usize) -> String {
        "?".to_string()
    }

    fn insert_defaults() -> &'static str {
        "() VALUES ()"
    }
}

impl OnConflictSyntax for MySql {
    fn conflict_sql(on_conflict: &OnConflict) -> ConflictSql {
        match on_conflict {
            OnConflict::Fail => ConflictSql::none(),
            // `INSERT IGNORE` instead of a no-op `ON DUPLICATE KEY UPDATE id = id`: sqlx connects
            // with CLIENT_FOUND_ROWS, so a no-op update reports 1 affected row and skipped rows
            // could not be told apart from inserted ones.
            OnConflict::DoNothing => ConflictSql {
                insert_into: "INSERT IGNORE INTO",
                suffix: String::new(),
            },
            // MySQL has no conflict target: any unique key triggers the update.
            // `VALUES(col)` is deprecated since MySQL 8.0.20 in favour of a row alias, but the
            // alias syntax is not supported by MariaDB.
            // Nothing to update: a no-op assignment keeps the existing row and, unlike
            // `INSERT IGNORE`, still fails on errors other than a duplicate key.
            OnConflict::Update { target, columns } if columns.is_empty() => match target.first() {
                Some(column) => {
                    let column = quoted::<MySql>(column);
                    ConflictSql {
                        insert_into: "INSERT INTO",
                        suffix: format!(" ON DUPLICATE KEY UPDATE {column}={column}"),
                    }
                }
                None => Self::conflict_sql(&OnConflict::DoNothing),
            },
            OnConflict::Update { target: _, columns } => ConflictSql {
                insert_into: "INSERT INTO",
                suffix: format!(
                    " ON DUPLICATE KEY UPDATE {}",
                    columns
                        .iter()
                        .map(|c| quoted::<MySql>(c))
                        .map(|c| format!("{c}=VALUES({c})"))
                        .collect::<Vec<String>>()
                        .join(",")
                ),
            },
        }
    }
}

impl RowsAffected for MySqlQueryResult {
    fn rows_affected(&self) -> u64 {
        self.rows_affected()
    }
}

impl LastInsertedRowId for MySqlQueryResult {
    fn last_insert_rowid(&self) -> i64 {
        self.last_insert_id() as i64
    }
}

impl<T> InsertWithoutId<MySql> for T
where
    T: CrudlyDefault + Schema + IntoRow<MySql> + DBAssignedId + Send,
{
    fn insert<'c, E>(self, executor: E) -> impl Future<Output = sqlx::Result<i64>> + Send
    where
        E: Executor<'c, Database = MySql>,
    {
        async { generic_insert_returning_id::<Self, MySql>(executor, self).await }
    }
}

impl<T> InsertWithoutIdOrIgnore<MySql> for T
where
    T: CrudlyDefault + Schema + IntoRow<MySql> + DBAssignedId + Send,
{
    fn insert_or_ignore<'c, E>(
        self,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<Option<i64>>> + Send
    where
        E: Executor<'c, Database = MySql>,
    {
        async { generic_insert_or_ignore_returning_id::<Self, MySql>(executor, self).await }
    }
}
