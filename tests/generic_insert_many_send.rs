//! Compile-only check like `insert_many_send.rs`, for the generic functions that callers use to write
//! their own helpers: their futures must be `Send` on a borrowed executor.

use std::{future::Future, pin::Pin};

use crudly::{
    IntoRow, Schema,
    sql::{
        OnConflict, ReusableExecutor, generic_insert_many_with_id,
        generic_insert_many_with_id_on_conflict, generic_insert_many_without_id,
        generic_insert_many_without_id_on_conflict,
    },
};
use sqlx::Sqlite;

#[derive(IntoRow, Schema)]
#[allow(dead_code)]
struct User {
    #[crudly(id)]
    id: i64,
    name: String,
}

#[allow(dead_code)]
fn inserts<'a>(
    executor: &'a mut impl ReusableExecutor<Database = Sqlite>,
) -> Pin<Box<dyn Future<Output = sqlx::Result<()>> + Send + 'a>> {
    let users = Vec::<User>::new;
    let ignore = OnConflict::DoNothing;
    Box::pin(async move {
        generic_insert_many_with_id(&mut *executor, users(), 10).await?;
        generic_insert_many_without_id(&mut *executor, users(), 10).await?;
        generic_insert_many_with_id_on_conflict(&mut *executor, users(), 10, ignore.clone())
            .await?;
        generic_insert_many_without_id_on_conflict(&mut *executor, users(), 10, ignore).await
    })
}
