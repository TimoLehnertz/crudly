//! Compile-only checks: every future of `insert_many` and `select_by_ids` must be `Send` when it runs
//! on an executor borrowed from a generic `E: ReusableExecutor`.
//!
//! This is the shape of a repository that stores its executor and lends it out per call, e.g. a
//! `#[async_trait]` method calling `T::insert_many(rows, n, &mut self.executor)`. When an impl is
//! an `async fn`, rustc cannot prove its future `Send` for `&'_ mut E` and fails with
//! "implementation of `ReusableExecutor` is not general enough" (rust-lang/rust#100013).

use std::{future::Future, pin::Pin};

use crudly::{
    CrudlyDefault, InsertMany, InsertManyNoId, InsertManyWithoutIds, IntoRow, Schema, SelectByIds,
    sql::{
        OnConflict, ReusableExecutor, generic_insert_many_with_id,
        generic_insert_many_with_id_on_conflict, generic_insert_many_without_id,
        generic_insert_many_without_id_on_conflict, generic_select_by_ids,
    },
};
use sqlx::{FromRow, MySql, Postgres, Sqlite};

#[derive(IntoRow, Schema)]
#[allow(dead_code)]
struct DbAssigned {
    #[crudly(id)]
    id: i64,
    name: String,
}
impl CrudlyDefault for DbAssigned {}

#[derive(FromRow, IntoRow, Schema)]
#[crudly(external_ids)]
#[allow(dead_code)]
struct ExternallyAssigned {
    #[crudly(id)]
    id: i64,
    name: String,
}
impl CrudlyDefault for ExternallyAssigned {}

#[derive(IntoRow, Schema)]
#[allow(dead_code)]
struct WithoutId {
    a: i64,
    b: i64,
}
impl CrudlyDefault for WithoutId {}

type SendFuture<'a> = Pin<Box<dyn Future<Output = sqlx::Result<()>> + Send + 'a>>;

/// Holds an executor and runs its queries on a borrow of it, which is what `#[async_trait]` expands
/// to.
struct Repo<E>(E);

macro_rules! assert_send_on_borrowed_executor {
    ($name:ident, $db:ty) => {
        impl<E: ReusableExecutor<Database = $db>> Repo<E> {
            #[allow(dead_code)]
            fn $name(&mut self) -> SendFuture<'_> {
                Box::pin(async move {
                    <DbAssigned as InsertManyWithoutIds<$db>>::insert_many(vec![], 10, &mut self.0)
                        .await?;
                    <ExternallyAssigned as InsertMany<$db>>::insert_many(vec![], 10, &mut self.0)
                        .await?;
                    <ExternallyAssigned as SelectByIds<$db>>::select_by_ids(
                        vec![],
                        10,
                        &mut self.0,
                    )
                    .await?;
                    generic_select_by_ids::<ExternallyAssigned, $db, _>(&mut self.0, vec![], 10)
                        .await?;
                    <WithoutId as InsertManyNoId<$db>>::insert_many(vec![], 10, &mut self.0)
                        .await?;

                    let rows = Vec::<DbAssigned>::new;
                    let ignore = OnConflict::DoNothing;
                    generic_insert_many_with_id(&mut self.0, rows(), 10).await?;
                    generic_insert_many_without_id(&mut self.0, rows(), 10).await?;
                    generic_insert_many_with_id_on_conflict(
                        &mut self.0,
                        rows(),
                        10,
                        ignore.clone(),
                    )
                    .await?;
                    generic_insert_many_without_id_on_conflict(&mut self.0, rows(), 10, ignore)
                        .await
                })
            }
        }
    };
}

assert_send_on_borrowed_executor!(postgres, Postgres);
assert_send_on_borrowed_executor!(sqlite, Sqlite);
assert_send_on_borrowed_executor!(mysql, MySql);
