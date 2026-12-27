//! Compile-only checks: the future of every batch helper must be `Send` when it runs on an executor
//! borrowed from a generic `E: ReusableExecutor`.
//!
//! This is the shape of a repository that stores its executor and lends it out per call, e.g. a
//! `#[async_trait]` method calling `T::insert_many(rows, n, &mut self.executor)`. When an impl is
//! an `async fn`, rustc cannot prove its future `Send` for `&'_ mut E` and fails with
//! "implementation of `ReusableExecutor` is not general enough" (rust-lang/rust#100013).

use std::{future::Future, pin::Pin};

use crudly::{
    CrudlyDefault, InsertMany, InsertManyNoId, InsertManyNoIdOrIgnore, InsertManyOrIgnore,
    InsertManyWithoutIds, InsertManyWithoutIdsOrIgnore, InsertWithoutId, IntoRow, Schema,
    UpdateById, UpsertMany, sql::ReusableExecutor,
};
use sqlx::{MySql, Postgres, Sqlite};

#[derive(IntoRow, Schema)]
#[allow(dead_code)]
struct DbAssigned {
    #[crudly(id)]
    id: i64,
    name: String,
}
impl CrudlyDefault for DbAssigned {}

#[derive(IntoRow, Schema)]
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

/// Holds an executor and inserts through a borrow of it, which is what `#[async_trait]` expands to.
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
                    <WithoutId as InsertManyNoId<$db>>::insert_many(vec![], 10, &mut self.0)
                        .await?;
                    <DbAssigned as InsertManyWithoutIdsOrIgnore<$db>>::insert_many_or_ignore(
                        vec![],
                        10,
                        &mut self.0,
                    )
                    .await?;
                    <ExternallyAssigned as InsertManyOrIgnore<$db>>::insert_many_or_ignore(
                        vec![],
                        10,
                        &mut self.0,
                    )
                    .await?;
                    <WithoutId as InsertManyNoIdOrIgnore<$db>>::insert_many_or_ignore(
                        vec![],
                        10,
                        &mut self.0,
                    )
                    .await?;
                    <ExternallyAssigned as UpsertMany<$db>>::upsert_many(vec![], 10, &mut self.0)
                        .await?;

                    // The helpers for one row take an `Executor`, lent out by the same borrow.
                    let row = DbAssigned {
                        id: 1,
                        name: String::new(),
                    };
                    <DbAssigned as UpdateById<$db>>::update_by_id(row, self.0.executor()).await?;
                    let row = DbAssigned {
                        id: 1,
                        name: String::new(),
                    };
                    <DbAssigned as InsertWithoutId<$db>>::insert(row, self.0.executor()).await?;
                    Ok(())
                })
            }
        }
    };
}

assert_send_on_borrowed_executor!(postgres, Postgres);
assert_send_on_borrowed_executor!(sqlite, Sqlite);
assert_send_on_borrowed_executor!(mysql, MySql);
