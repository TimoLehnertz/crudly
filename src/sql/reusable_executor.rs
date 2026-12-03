use sqlx::{Database, Executor, Pool, Transaction, pool::PoolConnection};

/// A source of [`Executor`]s that can be used for more than one query.
///
/// An [`Executor`] is consumed by every query. That costs nothing for `&Pool` (it is `Copy`), but
/// `&mut Connection` can only be reused by reborrowing it. A `ReusableExecutor` owns or borrows
/// the underlying pool, connection or transaction and lends out a fresh [`Executor`] per query.
///
/// Implemented for:
/// - [`Pool`] and `&Pool`
/// - [`Transaction`] and [`PoolConnection`]
/// - the connection types of the enabled databases (`PgConnection`, `SqliteConnection`,
///   `MySqlConnection`)
/// - `&mut T` for every `T: ReusableExecutor`, so `&mut tx` can be passed while keeping `tx`
///
/// ```ignore
/// let mut tx = pool.begin().await?;
/// User::insert_many(users, 100, &mut tx).await?;
/// Tag::insert_many(tags, 100, &mut tx).await?;
/// tx.commit().await?;
/// ```
pub trait ReusableExecutor<DB: Database> {
    type Executor<'c>: Executor<'c, Database = DB>
    where
        Self: 'c;

    /// Lends out an [`Executor`] for a single query.
    fn executor(&mut self) -> Self::Executor<'_>;
}

impl<DB: Database> ReusableExecutor<DB> for Pool<DB>
where
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    type Executor<'c>
        = &'c Pool<DB>
    where
        Self: 'c;

    fn executor(&mut self) -> Self::Executor<'_> {
        &*self
    }
}

impl<'p, DB: Database> ReusableExecutor<DB> for &'p Pool<DB>
where
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    type Executor<'c>
        = &'p Pool<DB>
    where
        Self: 'c;

    fn executor(&mut self) -> Self::Executor<'_> {
        *self
    }
}

impl<'t, DB: Database> ReusableExecutor<DB> for Transaction<'t, DB>
where
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    type Executor<'c>
        = &'c mut DB::Connection
    where
        Self: 'c;

    fn executor(&mut self) -> Self::Executor<'_> {
        &mut **self
    }
}

impl<DB: Database> ReusableExecutor<DB> for PoolConnection<DB>
where
    for<'e> &'e mut DB::Connection: Executor<'e, Database = DB>,
{
    type Executor<'c>
        = &'c mut DB::Connection
    where
        Self: 'c;

    fn executor(&mut self) -> Self::Executor<'_> {
        &mut **self
    }
}

impl<DB: Database, T: ReusableExecutor<DB> + ?Sized> ReusableExecutor<DB> for &mut T {
    type Executor<'c>
        = T::Executor<'c>
    where
        Self: 'c;

    fn executor(&mut self) -> Self::Executor<'_> {
        (**self).executor()
    }
}

/// Connections can't be covered by one generic impl: as far as coherence is concerned it would
/// overlap with the [`Pool`] impl, because sqlx could implement `Connection` for `Pool`.
macro_rules! impl_for_connection {
    ($feature:literal, $db:ty, $connection:ty) => {
        #[cfg(feature = $feature)]
        impl ReusableExecutor<$db> for $connection {
            type Executor<'c>
                = &'c mut $connection
            where
                Self: 'c;

            fn executor(&mut self) -> Self::Executor<'_> {
                self
            }
        }
    };
}

impl_for_connection!("postgres", sqlx::Postgres, sqlx::PgConnection);
impl_for_connection!("sqlite", sqlx::Sqlite, sqlx::SqliteConnection);
impl_for_connection!("mysql", sqlx::MySql, sqlx::MySqlConnection);
