use crate::sql::reusable_executor::ReusableExecutor;
use sqlx::{Database, Executor};

/// Non-id column names for a row mapping. Split from [`IntoRow`] because column names do not
/// depend on the database driver, and [`Schema`] flatten (among other call sites) must be able to
/// read them without naming a [`Database`] type.
pub trait HasColumns {
    /// # Returns
    /// the column names for this entity (does **NOT** include the id column). May be empty.
    fn columns() -> Vec<&'static str>;
}

/// No columns: a flattened field of type `()` adds nothing to a row.
impl HasColumns for () {
    fn columns() -> Vec<&'static str> {
        Vec::new()
    }
}

/// Tries to be the counterpart to [sqlx::FromRow](https://docs.rs/sqlx/latest/sqlx/trait.FromRow.html).
/// Binds non-id values onto an SQLx [`sqlx::Arguments`] buffer for [`Database`] `DB`
/// (`DB::Arguments`).
pub trait IntoRow<DB: Database>: HasColumns {
    /// Binds values in the same order as [`HasColumns::columns`].
    /// Does **not** bind the id.
    ///
    /// ## Ownership
    /// the MySql and postgres drivers allow binding to arguments by reference without a performance penalty.
    /// So for them binding by reference is more ergonomic but should be identical performance wise.
    /// Sqlite however clones values that are bound by reference so the sqlite driver performs better with owned bindings.
    ///
    /// So forcing all entities to give up ownership here is a tradeoff. It means that no data is cloned in the driver.
    /// However this way users might need to clone their entities when they still need them after binding.
    fn bind_arguments(self, arguments: &mut DB::Arguments) -> sqlx::Result<()>;
}

impl<DB: Database> IntoRow<DB> for () {
    fn bind_arguments(self, _: &mut DB::Arguments) -> sqlx::Result<()> {
        Ok(())
    }
}

/// Binds a `NULL` for every column of a row mapping, each carrying the SQL type of its column.
///
/// Use it when a row may be absent but its columns still have to be bound, for example when one
/// table stores several variants of an enum and each variant fills its own columns. Binding these
/// `NULL`s as one fixed type such as `Option::<i64>::None` does not work on Postgres: it sends
/// them as `int8` parameters, which Postgres cannot assign to columns of most other types (enums,
/// timestamps, json, ...).
///
/// With [`IntoRowNulls`], `Option<T>` implements [`IntoRow`]: `Some(row)` binds the row and `None`
/// binds the `NULL`s:
///
/// ```
/// # use crudly::{HasColumns, IntoRow, IntoRowNulls};
/// #[derive(IntoRow, IntoRowNulls)]
/// struct Address {
///     street: String,
///     city: String,
/// }
///
/// #[derive(IntoRow)]
/// struct User {
///     name: String,
///     #[crudly(flatten)]
///     address: Option<Address>,
/// }
///
/// assert_eq!(User::columns(), vec!["name", "street", "city"]);
/// ```
pub trait IntoRowNulls<DB: Database>: HasColumns {
    /// Binds one `NULL` per column, in the same order as [`HasColumns::columns`].
    /// Does **not** bind the id.
    fn bind_nulls(arguments: &mut DB::Arguments) -> sqlx::Result<()>;
}

impl<DB: Database> IntoRowNulls<DB> for () {
    fn bind_nulls(_: &mut DB::Arguments) -> sqlx::Result<()> {
        Ok(())
    }
}

/// An optional row has the columns of the row itself.
impl<T: HasColumns> HasColumns for Option<T> {
    fn columns() -> Vec<&'static str> {
        T::columns()
    }
}

/// `Some(row)` binds `row`, `None` binds a `NULL` for each of its columns.
impl<DB: Database, T: IntoRow<DB> + IntoRowNulls<DB>> IntoRow<DB> for Option<T> {
    fn bind_arguments(self, arguments: &mut DB::Arguments) -> sqlx::Result<()> {
        match self {
            Some(row) => row.bind_arguments(arguments),
            None => T::bind_nulls(arguments),
        }
    }
}

impl<DB: Database, T: IntoRowNulls<DB>> IntoRowNulls<DB> for Option<T> {
    fn bind_nulls(arguments: &mut DB::Arguments) -> sqlx::Result<()> {
        T::bind_nulls(arguments)
    }
}

pub trait HasId {
    type Id: Clone + Send + Sync;

    /// # Returns
    /// the name of the id column
    fn id_column() -> &'static str;

    /// # Returns
    /// the db id of `self`
    fn id(&self) -> Self::Id;
}

/// Describes how a rust struct maps to a database table.
pub trait Schema: Send {
    /// # Returns
    /// the name of the table for this entity.
    fn table_name() -> &'static str;

    /// # Returns
    /// All column names for this entity **including** the id column. Unlike
    /// [`HasColumns::columns`] which excludes the id column.
    fn columns() -> Vec<&'static str>;
}

/// Marker trait that indicates that the id of an entity
/// is assigned by the database using something like an
/// AUTOINCREMENT or SERIAL column.
pub trait DBAssignedId: HasId {}

/// Marker trait that indicates that the id of an entity
/// is assigned not by the database but instead inside rust
/// using something like a uuid.
pub trait ExternallyAssignedId: HasId {}

/// Marker trait for entities that have no id column.
/// Emitted automatically by `#[derive(Schema)]` when no field is marked with `#[crudly(id)]`.
pub trait NoId: Send {}

/// Marker trait that opts an entity into the default crudly helpers.
pub trait CrudlyDefault {}

pub trait SelectAll<DB: Database>: Sized {
    fn select_all<'c, E>(executor: E) -> impl Future<Output = sqlx::Result<Vec<Self>>> + Send
    where
        E: Executor<'c, Database = DB>;
}

pub trait DeleteAll<DB: Database>: Sized {
    fn delete_all<'c, E>(executor: E) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: Executor<'c, Database = DB>;
}

pub trait SelectById<DB: Database>: Sized + HasId {
    fn select_by_id<'c, E>(
        id: &Self::Id,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<Option<Self>>> + Send
    where
        E: Executor<'c, Database = DB>;
}

pub trait SelectByIds<DB: Database>: Sized + HasId {
    /// `batch_size`: max ids per `IN (...)` group; `0` means one group for all ids.
    fn select_by_ids<'c, E>(
        ids: Vec<Self::Id>,
        batch_size: usize,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<Vec<Self>>> + Send
    where
        E: Executor<'c, Database = DB>;
}

pub trait IdExists<DB: Database>: Sized + HasId {
    fn id_exists<'c, E>(
        id: &Self::Id,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<bool>> + Send
    where
        E: Executor<'c, Database = DB>;
}

pub trait UpdateById<DB: Database>: Sized + HasId {
    fn update_by_id<'c, E>(self, executor: E) -> impl Future<Output = sqlx::Result<bool>> + Send
    where
        E: Executor<'c, Database = DB>;
}

// Todo: Add DeleteByIds

pub trait DeleteById<DB: Database>: Sized + HasId {
    fn delete_by_id<'c, E>(
        id: &Self::Id,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<bool>> + Send
    where
        E: Executor<'c, Database = DB>;
}

/// Insert rows without supplying the id column so the database can assign ids (e.g. `AUTOINCREMENT`,
/// `SERIAL`). This trait is available through the default blanket impls for types that implement
/// [`CrudlyDefault`] and [`DBAssignedId`].
pub trait InsertWithoutId<DB: Database>: Sized {
    fn insert<'c, E>(self, executor: E) -> impl Future<Output = sqlx::Result<i64>> + Send
    where
        E: Executor<'c, Database = DB>;
}

pub trait InsertManyWithoutIds<DB: Database>: Sized {
    /// `batch_size`: max rows per `INSERT`; `0` means one statement for all rows.
    fn insert_many<E>(
        entities: Vec<Self>,
        batch_size: usize,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: ReusableExecutor<Database = DB> + Send;
}

pub trait Insert<DB: Database>: Sized {
    fn insert<'c, E>(self, executor: E) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: Executor<'c, Database = DB>;
}
pub trait InsertMany<DB: Database>: Sized {
    /// `batch_size`: max rows per `INSERT`; `0` means one statement for all rows.
    fn insert_many<E>(
        entities: Vec<Self>,
        batch_size: usize,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: ReusableExecutor<Database = DB> + Send;
}

/// `select_all` for entities with no id column. Blanket impl provided for types that implement
/// [`NoId`] — no opt-in via [`CrudlyDefault`] required.
pub trait SelectAllNoId<DB: Database>: Sized {
    fn select_all<'c, E>(executor: E) -> impl Future<Output = sqlx::Result<Vec<Self>>> + Send
    where
        E: Executor<'c, Database = DB>;
}

/// `insert` (returning `()`) for entities with no id column. Blanket impl provided for types that
/// implement [`NoId`] — no opt-in via [`CrudlyDefault`] required.
pub trait InsertNoId<DB: Database>: Sized {
    fn insert<'c, E>(self, executor: E) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: Executor<'c, Database = DB>;
}

/// Batch `insert_many` for entities with no id column. Blanket impl provided for types that
/// implement [`NoId`] — no opt-in via [`CrudlyDefault`] required.
pub trait InsertManyNoId<DB: Database>: Sized {
    /// `batch_size`: max rows per `INSERT`; `0` means one statement for all rows.
    fn insert_many<E>(
        entities: Vec<Self>,
        batch_size: usize,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: ReusableExecutor<Database = DB> + Send;
}

// ---------------------------------------------------------------------------------------------
// Conflict handling
//
// "Or ignore" skips rows that violate a uniqueness constraint (primary key or any `UNIQUE`):
// - Postgres / SQLite: `INSERT ... ON CONFLICT DO NOTHING`
// - MySQL: `INSERT IGNORE ...`. Note that MySQL's `IGNORE` also downgrades other errors (data
//   truncation, invalid values, foreign key violations) to warnings.
//
// "Upsert" inserts or, when a row with the same id exists, overwrites all of its columns:
// - Postgres / SQLite: `ON CONFLICT ("id") DO UPDATE SET "col" = excluded."col", ...`
// - MySQL: `ON DUPLICATE KEY UPDATE "col" = VALUES("col"), ...`. MySQL cannot target the id
//   column, so a conflict on *any* unique key updates that row.
// ---------------------------------------------------------------------------------------------

/// [`InsertWithoutId`] that skips the row if it conflicts with an existing one.
pub trait InsertWithoutIdOrIgnore<DB: Database>: Sized {
    /// # Returns
    /// - `Some(id)`: the row was inserted and the database assigned `id`
    /// - `None`: the row conflicted with an existing row and was skipped
    fn insert_or_ignore<'c, E>(
        self,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<Option<i64>>> + Send
    where
        E: Executor<'c, Database = DB>;
}

/// [`InsertManyWithoutIds`] that skips rows that conflict with existing ones.
pub trait InsertManyWithoutIdsOrIgnore<DB: Database>: Sized {
    /// `batch_size`: max rows per `INSERT`; `0` means one statement for all rows.
    fn insert_many_or_ignore<E>(
        entities: Vec<Self>,
        batch_size: usize,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: ReusableExecutor<Database = DB> + Send;
}

/// [`Insert`] that skips the row if it conflicts with an existing one.
pub trait InsertOrIgnore<DB: Database>: Sized {
    /// # Returns
    /// `true` if the row was inserted, `false` if it was skipped.
    fn insert_or_ignore<'c, E>(
        self,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<bool>> + Send
    where
        E: Executor<'c, Database = DB>;
}

/// [`InsertMany`] that skips rows that conflict with existing ones.
pub trait InsertManyOrIgnore<DB: Database>: Sized {
    /// `batch_size`: max rows per `INSERT`; `0` means one statement for all rows.
    fn insert_many_or_ignore<E>(
        entities: Vec<Self>,
        batch_size: usize,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: ReusableExecutor<Database = DB> + Send;
}

/// [`InsertNoId`] that skips the row if it conflicts with an existing one.
pub trait InsertNoIdOrIgnore<DB: Database>: Sized {
    /// # Returns
    /// `true` if the row was inserted, `false` if it was skipped.
    fn insert_or_ignore<'c, E>(
        self,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<bool>> + Send
    where
        E: Executor<'c, Database = DB>;
}

/// [`InsertManyNoId`] that skips rows that conflict with existing ones.
pub trait InsertManyNoIdOrIgnore<DB: Database>: Sized {
    /// `batch_size`: max rows per `INSERT`; `0` means one statement for all rows.
    fn insert_many_or_ignore<E>(
        entities: Vec<Self>,
        batch_size: usize,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: ReusableExecutor<Database = DB> + Send;
}

/// Insert a row, or overwrite all columns of the existing row with the same id.
/// Only available for [`ExternallyAssignedId`] entities.
pub trait Upsert<DB: Database>: Sized {
    fn upsert<'c, E>(self, executor: E) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: Executor<'c, Database = DB>;
}

/// [`Upsert`] for many rows.
///
/// On Postgres, the same id must not appear twice within one batch
/// (`ON CONFLICT DO UPDATE command cannot affect row a second time`).
/// SQLite and MySQL apply duplicates in order, so the last one wins.
pub trait UpsertMany<DB: Database>: Sized {
    /// `batch_size`: max rows per `INSERT`; `0` means one statement for all rows.
    fn upsert_many<E>(
        entities: Vec<Self>,
        batch_size: usize,
        executor: E,
    ) -> impl Future<Output = sqlx::Result<()>> + Send
    where
        E: ReusableExecutor<Database = DB> + Send;
}
