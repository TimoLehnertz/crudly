use crate::HasColumns;
use crate::HasId;
use crate::IntoRow;
use crate::Schema;
use crate::sql::reusable_executor::ReusableExecutor;
use sqlx::AssertSqlSafe;
use sqlx::{
    Arguments, Database, Encode, Executor, FromRow, IntoArguments, Type, query, query_as,
    query_with,
};

/// What differs between the databases in the SQL that the query builders write.
pub trait SqlDialect {
    /// There is a similar function here: [sqlx::Arguments::format_placeholder] but thats
    /// only really usable via the [sqlx::QueryBuilder] which is highly
    /// undocumented and does not seem to be of great use here.
    ///
    /// # Arguments
    /// - `idx`: The index of the placeholder starting at 0
    fn format_placeholder(idx: usize) -> String;

    /// What follows `INSERT INTO <table>` for a row that sets no column, so that every column
    /// takes its default.
    fn insert_defaults() -> &'static str {
        "DEFAULT VALUES"
    }
}

pub trait RowsAffected {
    fn rows_affected(&self) -> u64;
}

pub trait LastInsertedRowId {
    fn last_insert_rowid(&self) -> i64;
}

/// Quotes a column name so that it keeps its case, may be a reserved word and may hold any character.
///
/// - MySQL reads `"name"` as a string literal unless the connection sets `ANSI_QUOTES`. Backticks
///   work with and without it.
/// - SQLite reads `"name"` as a string literal if the table has no such column. In backticks that is
///   an error.
///
/// Not a method of [`SqlDialect`], because public functions such as [`generic_select_all`] would then
/// need it as a new bound, which breaks their callers.
pub(super) fn quoted<DB: Database>(column: &str) -> String {
    let quote = match DB::NAME {
        "MySQL" | "SQLite" => "`",
        _ => "\"",
    };
    format!("{quote}{}{quote}", column.replace(quote, &quote.repeat(2)))
}

/// The columns, [`quoted`] and separated by commas.
pub(super) fn quoted_columns<DB: Database>(columns: &[&str]) -> String {
    columns
        .iter()
        .map(|c| quoted::<DB>(c))
        .collect::<Vec<String>>()
        .join(",")
}

pub async fn generic_select_all<S, DB: Database>(
    executor: impl Executor<'_, Database = DB>,
) -> sqlx::Result<Vec<S>>
where
    S: Schema + HasId + for<'r> FromRow<'r, DB::Row> + Unpin,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let columns = quoted_columns::<DB>(&<S as Schema>::columns());
    let table_name = S::table_name();
    let id_column = quoted::<DB>(S::id_column());

    let sql = format!("SELECT {columns} FROM {table_name} ORDER BY {id_column} ASC;");
    query_as(AssertSqlSafe(sql)).fetch_all(executor).await
}

/// Like [`generic_select_all`] but for entities without an id column; selects all columns from
/// [`Schema::columns`] with no `ORDER BY`.
pub async fn generic_select_all_no_id<S, DB: Database>(
    executor: impl Executor<'_, Database = DB>,
) -> sqlx::Result<Vec<S>>
where
    S: Schema + for<'r> FromRow<'r, DB::Row> + Unpin,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let columns = quoted_columns::<DB>(&<S as Schema>::columns());
    let table_name = S::table_name();
    let sql = format!("SELECT {columns} FROM {table_name};");
    query_as(AssertSqlSafe(sql)).fetch_all(executor).await
}

pub async fn generic_delete_all<S, DB: Database>(
    executor: impl Executor<'_, Database = DB>,
) -> sqlx::Result<()>
where
    S: Schema,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let table_name = S::table_name();
    let sql = format!("DELETE FROM {table_name};");
    query(AssertSqlSafe(sql)).execute(executor).await?;
    Ok(())
}

pub async fn generic_select_by_id<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    id: &S::Id,
) -> sqlx::Result<Option<S>>
where
    DB: Database + SqlDialect,
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    S: Schema + HasId + for<'r> FromRow<'r, DB::Row> + Unpin,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let columns = quoted_columns::<DB>(&<S as Schema>::columns());
    let table_name = S::table_name();
    let id_column = quoted::<DB>(S::id_column());

    let placeholder = DB::format_placeholder(0);

    let sql = format!("SELECT {columns} FROM {table_name} WHERE {id_column} = {placeholder};");
    query_as(AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(executor)
        .await
}

/// Selects the rows with the given ids.
///
/// When `batch_size` is `0`, runs a single `SELECT` for all ids. Otherwise splits into multiple
/// statements of at most `batch_size` ids each. The rows are ordered by id only within a batch, and an
/// id that is given twice returns its row twice if the two are in different batches.
// Callers of an `async fn` could not prove their future `Send` for a borrowed executor like `&mut E`
// (rust-lang/rust#100013).
#[allow(clippy::manual_async_fn)]
pub fn generic_select_by_ids<S, DB, E>(
    mut executor: E,
    ids: Vec<S::Id>,
    batch_size: usize,
) -> impl Future<Output = sqlx::Result<Vec<S>>> + Send
where
    E: ReusableExecutor<Database = DB>,
    DB: Database + SqlDialect,
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    S: Schema + HasId + for<'r> FromRow<'r, DB::Row> + Unpin + Send,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    async move {
        let mut selected = Vec::new();
        if ids.is_empty() {
            return Ok(selected);
        }

        let columns = quoted_columns::<DB>(&<S as Schema>::columns());
        let table_name = S::table_name();
        let id_column = quoted::<DB>(S::id_column());

        for chunk in chunks(ids, batch_size) {
            let placeholders = (0..chunk.len())
                .map(DB::format_placeholder)
                .collect::<Vec<String>>()
                .join(",");
            let sql = format!(
                "SELECT {columns} FROM {table_name} WHERE {id_column} IN ({placeholders}) ORDER BY {id_column} ASC;"
            );
            let mut query = query_as(AssertSqlSafe(sql));
            for id in chunk {
                query = query.bind(id);
            }
            selected.extend(query.fetch_all(executor.executor()).await?);
        }
        Ok(selected)
    }
}

pub async fn generic_id_exists<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    id: &S::Id,
) -> sqlx::Result<bool>
where
    DB: Database + SqlDialect,
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    S: Schema + HasId,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let table_name = S::table_name();
    let id_column = quoted::<DB>(S::id_column());

    let placeholder = DB::format_placeholder(0);

    let sql = format!("SELECT 1 FROM {table_name} WHERE {id_column} = {placeholder};");

    query(AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(executor)
        .await
        .map(|option| option.is_some())
}

/// What an `INSERT` does when a row violates a uniqueness constraint (primary key or `UNIQUE`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OnConflict {
    /// No conflict handling: the statement fails (plain `INSERT`).
    Fail,
    /// Skip conflicting rows and insert the rest.
    DoNothing,
    /// Update the existing row from the proposed row.
    Update {
        /// Columns of the unique constraint that is expected to conflict (e.g. the id column).
        /// Ignored by MySQL, which reacts to a conflict on *any* unique key.
        target: Vec<&'static str>,
        /// Columns that are overwritten with the proposed row's values.
        columns: Vec<&'static str>,
    },
}

/// The pieces of SQL a dialect needs to express an [`OnConflict`] in an `INSERT` statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictSql {
    /// Replaces the `INSERT INTO` keywords (e.g. `INSERT IGNORE INTO` on MySQL).
    pub insert_into: &'static str,
    /// Appended after the `VALUES` list (starts with a space when not empty).
    pub suffix: String,
}

impl ConflictSql {
    /// A plain `INSERT INTO` with nothing appended.
    pub fn none() -> Self {
        Self {
            insert_into: "INSERT INTO",
            suffix: String::new(),
        }
    }
}

/// Implemented per database: how [`OnConflict`] is spelled in that dialect.
pub trait OnConflictSyntax {
    fn conflict_sql(on_conflict: &OnConflict) -> ConflictSql;

    /// Like [`OnConflictSyntax::conflict_sql`] but for a row that sets no column
    /// (`INSERT INTO <table> DEFAULT VALUES`). Override it where that form cannot take the
    /// regular conflict clause.
    fn defaults_conflict_sql(on_conflict: &OnConflict) -> ConflictSql {
        Self::conflict_sql(on_conflict)
    }
}

/// The conflict SQL for a regular row and for a row of defaults.
pub(super) struct InsertConflict {
    row: ConflictSql,
    defaults: ConflictSql,
}

impl InsertConflict {
    pub(super) fn none() -> Self {
        Self {
            row: ConflictSql::none(),
            defaults: ConflictSql::none(),
        }
    }

    pub(super) fn of<DB: OnConflictSyntax>(on_conflict: &OnConflict) -> Self {
        Self {
            row: DB::conflict_sql(on_conflict),
            defaults: DB::defaults_conflict_sql(on_conflict),
        }
    }
}

/// `ON CONFLICT` as spelled by Postgres and SQLite.
#[cfg(any(feature = "postgres", feature = "sqlite"))]
pub(super) fn standard_conflict_sql<DB: Database>(on_conflict: &OnConflict) -> ConflictSql {
    let suffix = match on_conflict {
        OnConflict::Fail => String::new(),

        OnConflict::DoNothing => " ON CONFLICT DO NOTHING".to_string(),

        // Nothing to update: keep the existing row.
        OnConflict::Update { target, columns } if columns.is_empty() => {
            format!(" ON CONFLICT ({}) DO NOTHING", quoted_columns::<DB>(target))
        }
        OnConflict::Update { target, columns } => {
            let set = columns
                .iter()
                .map(|c| quoted::<DB>(c))
                .map(|c| format!("{c}=excluded.{c}")) // "excluded" is the row we tried to insert.
                .collect::<Vec<String>>()
                .join(",");

            let target = quoted_columns::<DB>(target);
            format!(" ON CONFLICT ({target}) DO UPDATE SET {set}",)
        }
    };

    ConflictSql {
        insert_into: "INSERT INTO",
        suffix,
    }
}

/// Builds `INSERT INTO table (cols) VALUES (..),(..) <suffix>` for `rows` rows.
///
/// Without columns it builds `INSERT INTO table <`[`SqlDialect::insert_defaults`]`> <suffix>`,
/// which inserts exactly one row, so `rows` must then be 1.
pub(super) fn insert_sql<DB: Database + SqlDialect>(
    table_name: &str,
    columns: &[&str],
    rows: usize,
    conflict: &InsertConflict,
) -> String {
    if columns.is_empty() {
        debug_assert_eq!(
            rows, 1,
            "a row of defaults is inserted one statement at a time"
        );
        let ConflictSql {
            insert_into,
            suffix,
        } = &conflict.defaults;
        return format!(
            "{insert_into} {table_name} {}{suffix}",
            DB::insert_defaults()
        );
    }
    let conflict = &conflict.row;
    let mut placeholder_idx = 0;
    let value_tuples = (0..rows)
        .map(|_| {
            let placeholders = (0..columns.len())
                .map(|_| {
                    let p = DB::format_placeholder(placeholder_idx);
                    placeholder_idx += 1;
                    p
                })
                .collect::<Vec<String>>()
                .join(",");
            format!("({placeholders})")
        })
        .collect::<Vec<String>>()
        .join(",");

    format!(
        "{} {table_name} ({}) VALUES {value_tuples}{}",
        conflict.insert_into,
        quoted_columns::<DB>(columns),
        conflict.suffix
    )
}

/// Splits `items` into chunks of at most `batch_size` (`0` = one chunk).
fn chunks<T>(items: Vec<T>, batch_size: usize) -> Vec<Vec<T>> {
    if batch_size == 0 || items.len() <= batch_size {
        return vec![items];
    }
    let mut out = Vec::with_capacity(items.len().div_ceil(batch_size));
    let mut iter = items.into_iter().peekable();
    while iter.peek().is_some() {
        out.push(iter.by_ref().take(batch_size).collect());
    }
    out
}

async fn insert_with_id_impl<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    entity: S,
    conflict: InsertConflict,
) -> sqlx::Result<DB::QueryResult>
where
    DB: Database + SqlDialect,
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    S: Schema + IntoRow<DB> + HasId,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let sql = insert_sql::<DB>(S::table_name(), &<S as Schema>::columns(), 1, &conflict);

    let mut arguments = DB::Arguments::default();
    arguments.add(entity.id()).map_err(sqlx::Error::Encode)?;
    entity.bind_arguments(&mut arguments)?;

    query_with(AssertSqlSafe(sql), arguments)
        .execute(executor)
        .await
}

async fn insert_without_id_impl<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    entity: S,
    conflict: InsertConflict,
) -> sqlx::Result<DB::QueryResult>
where
    DB: Database + SqlDialect,
    S: Schema + IntoRow<DB>,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let sql = insert_sql::<DB>(S::table_name(), &<S as HasColumns>::columns(), 1, &conflict);

    let mut arguments = DB::Arguments::default();
    entity.bind_arguments(&mut arguments)?;

    query_with(AssertSqlSafe(sql), arguments)
        .execute(executor)
        .await
}

async fn insert_many_without_id_impl<S, DB, E>(
    mut executor: E,
    entities: Vec<S>,
    batch_size: usize,
    conflict: InsertConflict,
) -> sqlx::Result<()>
where
    E: ReusableExecutor<Database = DB>,
    DB: Database + SqlDialect,
    S: Schema + IntoRow<DB>,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    if entities.is_empty() {
        return Ok(());
    }
    let table_name = S::table_name();
    let columns = <S as HasColumns>::columns();

    // A statement that sets no column inserts one row, so such rows go one statement each.
    let batch_size = if columns.is_empty() { 1 } else { batch_size };

    for chunk in chunks(entities, batch_size) {
        let sql = insert_sql::<DB>(table_name, &columns, chunk.len(), &conflict);
        let mut arguments = DB::Arguments::default();
        for entity in chunk {
            entity.bind_arguments(&mut arguments)?;
        }
        query_with(AssertSqlSafe(sql), arguments)
            .execute(executor.executor())
            .await?;
    }
    Ok(())
}

async fn insert_many_with_id_impl<S, DB, E>(
    mut executor: E,
    entities: Vec<S>,
    batch_size: usize,
    conflict: InsertConflict,
) -> sqlx::Result<()>
where
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    E: ReusableExecutor<Database = DB> + Send,
    DB: Database + SqlDialect,
    S: Schema + IntoRow<DB> + HasId,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    if entities.is_empty() {
        return Ok(());
    }
    let table_name = S::table_name();
    let columns = <S as Schema>::columns();

    for chunk in chunks(entities, batch_size) {
        let sql = insert_sql::<DB>(table_name, &columns, chunk.len(), &conflict);
        let mut arguments = DB::Arguments::default();
        for entity in chunk {
            arguments.add(entity.id()).map_err(sqlx::Error::Encode)?;
            entity.bind_arguments(&mut arguments)?;
        }
        query_with(AssertSqlSafe(sql), arguments)
            .execute(executor.executor())
            .await?;
    }
    Ok(())
}

pub async fn generic_insert_with_id<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    entity: S,
) -> sqlx::Result<()>
where
    DB: Database + SqlDialect,
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    S: Schema + IntoRow<DB> + HasId,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    insert_with_id_impl::<S, DB>(executor, entity, InsertConflict::none()).await?;
    Ok(())
}

/// Like [`generic_insert_with_id`] but with conflict handling.
///
/// # Returns
/// the raw query result, so callers can inspect `rows_affected`.
pub async fn generic_insert_with_id_on_conflict<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    entity: S,
    on_conflict: OnConflict,
) -> sqlx::Result<DB::QueryResult>
where
    DB: Database + SqlDialect + OnConflictSyntax,
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    S: Schema + IntoRow<DB> + HasId,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    insert_with_id_impl::<S, DB>(executor, entity, InsertConflict::of::<DB>(&on_conflict)).await
}

pub async fn generic_insert_without_id<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    entity: S,
) -> sqlx::Result<DB::QueryResult>
where
    DB: Database + SqlDialect,
    S: Schema + IntoRow<DB>,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    insert_without_id_impl::<S, DB>(executor, entity, InsertConflict::none()).await
}

/// Like [`generic_insert_without_id`] but with conflict handling.
pub async fn generic_insert_without_id_on_conflict<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    entity: S,
    on_conflict: OnConflict,
) -> sqlx::Result<DB::QueryResult>
where
    DB: Database + SqlDialect + OnConflictSyntax,
    S: Schema + IntoRow<DB>,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    insert_without_id_impl::<S, DB>(executor, entity, InsertConflict::of::<DB>(&on_conflict)).await
}

pub async fn generic_insert_returning_id<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    entity: S,
) -> sqlx::Result<i64>
where
    DB: Database + SqlDialect,
    DB::QueryResult: LastInsertedRowId,
    S: Schema + IntoRow<DB>,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let result = generic_insert_without_id::<S, DB>(executor, entity).await?;
    Ok(result.last_insert_rowid())
}

/// Inserts one row without its id, skipping it if it conflicts with an existing row.
///
/// # Returns
/// - `Some(id)` with the generated id if the row was inserted
/// - `None` if it was skipped because of a conflict
///
/// Relies on `rows_affected` and `last_insert_rowid` of the query result, so it is suitable for
/// SQLite and MySQL. Postgres uses `RETURNING` instead.
pub async fn generic_insert_or_ignore_returning_id<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    entity: S,
) -> sqlx::Result<Option<i64>>
where
    DB: Database + SqlDialect + OnConflictSyntax,
    DB::QueryResult: LastInsertedRowId + RowsAffected,
    S: Schema + IntoRow<DB>,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let result =
        generic_insert_without_id_on_conflict::<S, DB>(executor, entity, OnConflict::DoNothing)
            .await?;
    if result.rows_affected() == 0 {
        Ok(None)
    } else {
        Ok(Some(result.last_insert_rowid()))
    }
}

// The functions that take a `ReusableExecutor` are no `async fn`s: callers could then not prove their
// future `Send` for a borrowed executor like `&mut E` (rust-lang/rust#100013).

/// Inserts many rows, omitting the id column (same shape as [`generic_insert_returning_id`] per row).
///
/// When `batch_size` is `0`, runs a single `INSERT` for all rows. Otherwise splits into multiple
/// statements of at most `batch_size` rows each.
pub fn generic_insert_many_without_id<S, DB, E>(
    executor: E,
    entities: Vec<S>,
    batch_size: usize,
) -> impl Future<Output = sqlx::Result<()>> + Send
where
    E: ReusableExecutor<Database = DB>,
    DB: Database + SqlDialect,
    S: Schema + IntoRow<DB>,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    insert_many_without_id_impl::<S, DB, E>(executor, entities, batch_size, InsertConflict::none())
}

/// Like [`generic_insert_many_without_id`] but with conflict handling.
pub fn generic_insert_many_without_id_on_conflict<S, DB, E>(
    executor: E,
    entities: Vec<S>,
    batch_size: usize,
    on_conflict: OnConflict,
) -> impl Future<Output = sqlx::Result<()>> + Send
where
    E: ReusableExecutor<Database = DB>,
    DB: Database + SqlDialect + OnConflictSyntax,
    S: Schema + IntoRow<DB>,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let conflict = InsertConflict::of::<DB>(&on_conflict);
    insert_many_without_id_impl::<S, DB, E>(executor, entities, batch_size, conflict)
}

/// Inserts many rows, with the id column (same shape as [`generic_insert_with_id`] per row).
///
/// When `batch_size` is `0`, runs a single `INSERT` for all rows. Otherwise splits into multiple
/// statements of at most `batch_size` rows each.
pub fn generic_insert_many_with_id<'c, S, DB, E>(
    executor: E,
    entities: Vec<S>,
    batch_size: usize,
) -> impl Future<Output = sqlx::Result<()>> + Send
where
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    E: ReusableExecutor<Database = DB> + Send,
    DB: Database + SqlDialect,
    S: Schema + IntoRow<DB> + HasId,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    insert_many_with_id_impl::<S, DB, E>(executor, entities, batch_size, InsertConflict::none())
}

/// Like [`generic_insert_many_with_id`] but with conflict handling.
pub fn generic_insert_many_with_id_on_conflict<S, DB, E>(
    executor: E,
    entities: Vec<S>,
    batch_size: usize,
    on_conflict: OnConflict,
) -> impl Future<Output = sqlx::Result<()>> + Send
where
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    E: ReusableExecutor<Database = DB> + Send,
    DB: Database + SqlDialect + OnConflictSyntax,
    S: Schema + IntoRow<DB> + HasId,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let conflict = InsertConflict::of::<DB>(&on_conflict);
    insert_many_with_id_impl::<S, DB, E>(executor, entities, batch_size, conflict)
}

/// [`OnConflict::Update`] that targets the id column and overwrites every other column.
pub fn upsert_by_id<S: HasId + HasColumns>() -> OnConflict {
    OnConflict::Update {
        target: vec![S::id_column()],
        columns: <S as HasColumns>::columns(),
    }
}

/// # Returns
/// - Ok(true) if the entity was updated
/// - Ok(false) if it didn't exist
/// - Err(e) on error
pub async fn generic_update_by_id<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    entity: S,
) -> sqlx::Result<bool>
where
    DB: Database + SqlDialect,
    DB::QueryResult: RowsAffected,
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    S: Schema + IntoRow<DB> + HasId,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let table_name = S::table_name();
    let id_column = quoted::<DB>(S::id_column());

    let mut set_sql = String::new();

    for (idx, column) in <S as HasColumns>::columns().iter().enumerate() {
        if idx > 0 {
            set_sql.push(',');
        }
        set_sql.push_str(&format!(
            "{column}={placeholder}",
            column = quoted::<DB>(column),
            placeholder = DB::format_placeholder(idx)
        ));
    }
    // Without a column to set, the statement only reports whether the row exists.
    if set_sql.is_empty() {
        set_sql = format!("{id_column} = {id_column}");
    }

    let entity_id = entity.id();

    let id_placeholder = DB::format_placeholder(<S as HasColumns>::columns().len());
    let sql = format!("UPDATE {table_name} SET {set_sql} WHERE {id_column} = {id_placeholder}");

    let mut arguments = DB::Arguments::default();
    entity.bind_arguments(&mut arguments)?;
    arguments.add(entity_id).map_err(sqlx::Error::Encode)?;

    let result = query_with(AssertSqlSafe(sql), arguments)
        .execute(executor)
        .await?;
    Ok(result.rows_affected() > 0)
}

/// # Returns
/// - Ok(true) if the entity was deleted
/// - Ok(false) if it didn't exist
/// - Err(e) on error
pub async fn generic_delete_by_id<S, DB>(
    executor: impl Executor<'_, Database = DB>,
    id: &S::Id,
) -> sqlx::Result<bool>
where
    DB: Database + SqlDialect,
    DB::QueryResult: RowsAffected,
    S::Id: for<'q> Encode<'q, DB> + Type<DB>,
    S: Schema + HasId,
    <DB as Database>::Arguments: IntoArguments<DB>,
{
    let table_name = S::table_name();
    let id_column = quoted::<DB>(S::id_column());
    let id_placeholder = DB::format_placeholder(0);

    let sql = format!("DELETE FROM {table_name} WHERE {id_column} = {id_placeholder}");

    let result = query(AssertSqlSafe(sql)).bind(id).execute(executor).await?;

    Ok(result.rows_affected() > 0)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::{HasColumns, HasId, IntoRow, Schema};
    use sqlx::{Sqlite, SqliteConnection, SqlitePool};

    pub struct Dummy;

    impl HasColumns for Dummy {
        fn columns() -> Vec<&'static str> {
            unimplemented!()
        }
    }

    impl IntoRow<Sqlite> for Dummy {
        fn bind_arguments(
            self,
            _arguments: &mut <Sqlite as Database>::Arguments,
        ) -> sqlx::Result<()> {
            unimplemented!()
        }
    }

    impl Schema for Dummy {
        fn table_name() -> &'static str {
            unimplemented!()
        }

        fn columns() -> Vec<&'static str> {
            unimplemented!()
        }
    }

    impl HasId for Dummy {
        type Id = i64;

        fn id(&self) -> Self::Id {
            unimplemented!()
        }

        fn id_column() -> &'static str {
            unimplemented!()
        }
    }

    #[allow(dead_code)]
    async fn test_exec_pool_owned(pool: SqlitePool) {
        generic_insert_many_without_id(&pool, vec![Dummy], 0)
            .await
            .unwrap();
    }

    #[allow(dead_code)]
    async fn test_exec_pool_borrowed(pool: &SqlitePool) {
        generic_insert_many_without_id(pool, vec![Dummy], 0)
            .await
            .unwrap();

        generic_insert_many_without_id(pool, vec![Dummy], 0)
            .await
            .unwrap();
    }

    #[allow(dead_code)]
    async fn test_exec_pool_exclusive(pool: &mut SqlitePool) {
        generic_insert_many_without_id(&mut *pool, vec![Dummy], 0)
            .await
            .unwrap();

        generic_insert_many_without_id(&mut *pool, vec![Dummy], 0)
            .await
            .unwrap();
    }

    #[allow(dead_code)]
    async fn test_exec_con(con: &mut SqliteConnection) {
        generic_insert_many_without_id(&mut *con, vec![Dummy], 100)
            .await
            .unwrap();

        generic_insert_many_without_id(&mut *con, vec![Dummy], 100)
            .await
            .unwrap();
    }

    /// In double quotes, MySQL reads a name as a string literal, SQLite one that is no column.
    #[cfg(all(feature = "postgres", feature = "mysql"))]
    #[test]
    fn column_names_are_quoted_as_their_database_reads_them() {
        let columns = ["userId", "in\"", "ft`"];
        let postgres = quoted_columns::<sqlx::Postgres>(&columns);
        assert_eq!(postgres, r#""userId","in""","ft`""#);
        let backticks = "`userId`,`in\"`,`ft```";
        assert_eq!(quoted_columns::<sqlx::MySql>(&columns), backticks);
        assert_eq!(quoted_columns::<Sqlite>(&columns), backticks);
    }
}
