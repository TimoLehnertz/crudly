//! The [`CrudlyDefault`] helpers that every database has in the same form.

use crate::sql::{
    OnConflict, ReusableExecutor, generic_delete_all, generic_delete_by_id, generic_id_exists,
    generic_insert_many_with_id, generic_insert_many_with_id_on_conflict,
    generic_insert_many_without_id, generic_insert_many_without_id_on_conflict,
    generic_insert_with_id, generic_insert_with_id_on_conflict, generic_insert_without_id,
    generic_insert_without_id_on_conflict, generic_select_all, generic_select_all_no_id,
    generic_select_by_id, generic_select_by_ids, generic_update_by_id, upsert_by_id,
};
use crate::{
    CrudlyDefault, DBAssignedId, DeleteAll, DeleteById, ExternallyAssignedId, HasId, IdExists,
    Insert, InsertMany, InsertManyNoId, InsertManyNoIdOrIgnore, InsertManyOrIgnore,
    InsertManyWithoutIds, InsertManyWithoutIdsOrIgnore, InsertNoId, InsertNoIdOrIgnore,
    InsertOrIgnore, IntoRow, NoId, Schema, SelectAll, SelectAllNoId, SelectById, SelectByIds,
    UpdateById, Upsert, UpsertMany,
};
use sqlx::{Database, Encode, Executor, FromRow, Type};
use std::future::Future;

/// Implements the helpers for a database, except for the
/// inserts that return the id the database assigned: how to get it differs.
///
/// A macro because impls that are generic over the database would keep users from implementing the
/// traits for a database of their own.
macro_rules! impl_crud {
    ($db:ty) => {
        impl<T> SelectAll<$db> for T
        where
            T: CrudlyDefault
                + Schema
                + HasId
                + for<'r> FromRow<'r, <$db as Database>::Row>
                + Unpin
                + Send,
        {
            fn select_all<'c, E>(
                executor: E,
            ) -> impl Future<Output = sqlx::Result<Vec<Self>>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async { generic_select_all(executor).await }
            }
        }

        impl<T> DeleteAll<$db> for T
        where
            T: CrudlyDefault + Schema + Send,
        {
            fn delete_all<'c, E>(executor: E) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async { generic_delete_all::<Self, $db>(executor).await }
            }
        }

        impl<T> SelectById<$db> for T
        where
            T: CrudlyDefault
                + Schema
                + HasId
                + for<'r> FromRow<'r, <$db as Database>::Row>
                + Unpin
                + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
        {
            fn select_by_id<'c, E>(
                id: &Self::Id,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<Option<Self>>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async { generic_select_by_id(executor, id).await }
            }
        }

        impl<T> SelectByIds<$db> for T
        where
            T: CrudlyDefault
                + Schema
                + HasId
                + for<'r> FromRow<'r, <$db as Database>::Row>
                + Unpin
                + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
        {
            fn select_by_ids<'c, E>(
                ids: Vec<Self::Id>,
                batch_size: usize,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<Vec<Self>>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async move { generic_select_by_ids(executor, ids, batch_size).await }
            }
        }

        impl<T> IdExists<$db> for T
        where
            T: CrudlyDefault + Schema + HasId + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
        {
            fn id_exists<'c, E>(
                id: &Self::Id,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<bool>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async { generic_id_exists::<Self, $db>(executor, id).await }
            }
        }

        impl<T> UpdateById<$db> for T
        where
            T: CrudlyDefault + Schema + HasId + IntoRow<$db> + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
        {
            fn update_by_id<'c, E>(
                self,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<bool>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async { generic_update_by_id(executor, self).await }
            }
        }

        impl<T> DeleteById<$db> for T
        where
            T: CrudlyDefault + Schema + HasId + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
        {
            fn delete_by_id<'c, E>(
                id: &Self::Id,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<bool>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async { generic_delete_by_id::<Self, $db>(executor, id).await }
            }
        }

        impl<T> InsertManyWithoutIds<$db> for T
        where
            T: CrudlyDefault + Schema + IntoRow<$db> + DBAssignedId + Send,
        {
            fn insert_many<E>(
                entities: Vec<Self>,
                batch_size: usize,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: ReusableExecutor<Database = $db> + Send,
            {
                // Not an `async fn`: callers could then not prove the future `Send` for a borrowed
                // executor like `&mut E` (see rust-lang/rust#100013).
                async move {
                    generic_insert_many_without_id::<Self, $db, _>(executor, entities, batch_size)
                        .await
                }
            }
        }

        impl<T> Insert<$db> for T
        where
            T: CrudlyDefault + Schema + HasId + IntoRow<$db> + ExternallyAssignedId + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
            <T as HasId>::Id: 'static,
        {
            fn insert<'c, E>(self, executor: E) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async { generic_insert_with_id::<Self, $db>(executor, self).await }
            }
        }

        impl<T> InsertMany<$db> for T
        where
            T: CrudlyDefault + Schema + HasId + IntoRow<$db> + ExternallyAssignedId + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
            <T as HasId>::Id: 'static,
        {
            fn insert_many<E>(
                entities: Vec<Self>,
                batch_size: usize,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: ReusableExecutor<Database = $db> + Send,
            {
                // Not an `async fn`: callers could then not prove the future `Send` for a borrowed
                // executor like `&mut E` (see rust-lang/rust#100013).
                async move {
                    generic_insert_many_with_id::<Self, $db, _>(executor, entities, batch_size)
                        .await
                }
            }
        }

        impl<T> SelectAllNoId<$db> for T
        where
            T: CrudlyDefault
                + Schema
                + NoId
                + for<'r> FromRow<'r, <$db as Database>::Row>
                + Unpin
                + Send,
        {
            fn select_all<'c, E>(
                executor: E,
            ) -> impl Future<Output = sqlx::Result<Vec<Self>>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async { generic_select_all_no_id(executor).await }
            }
        }

        impl<T> InsertNoId<$db> for T
        where
            T: CrudlyDefault + Schema + NoId + IntoRow<$db> + Send,
        {
            fn insert<'c, E>(self, executor: E) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async move {
                    generic_insert_without_id::<Self, $db>(executor, self)
                        .await
                        .map(|_| ())
                }
            }
        }

        impl<T> InsertManyNoId<$db> for T
        where
            T: CrudlyDefault + Schema + NoId + IntoRow<$db> + Send,
        {
            fn insert_many<E>(
                entities: Vec<Self>,
                batch_size: usize,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: ReusableExecutor<Database = $db> + Send,
            {
                async move {
                    generic_insert_many_without_id::<Self, $db, _>(executor, entities, batch_size)
                        .await
                }
            }
        }

        impl<T> InsertManyWithoutIdsOrIgnore<$db> for T
        where
            T: CrudlyDefault + Schema + IntoRow<$db> + DBAssignedId + Send,
        {
            fn insert_many_or_ignore<E>(
                entities: Vec<Self>,
                batch_size: usize,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: ReusableExecutor<Database = $db> + Send,
            {
                async move {
                    generic_insert_many_without_id_on_conflict::<Self, $db, _>(
                        executor,
                        entities,
                        batch_size,
                        OnConflict::DoNothing,
                    )
                    .await
                }
            }
        }

        impl<T> InsertOrIgnore<$db> for T
        where
            T: CrudlyDefault + Schema + HasId + IntoRow<$db> + ExternallyAssignedId + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
            <T as HasId>::Id: 'static,
        {
            fn insert_or_ignore<'c, E>(
                self,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<bool>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async {
                    let result = generic_insert_with_id_on_conflict::<Self, $db>(
                        executor,
                        self,
                        OnConflict::DoNothing,
                    )
                    .await?;
                    Ok(result.rows_affected() > 0)
                }
            }
        }

        impl<T> InsertManyOrIgnore<$db> for T
        where
            T: CrudlyDefault + Schema + HasId + IntoRow<$db> + ExternallyAssignedId + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
            <T as HasId>::Id: 'static,
        {
            fn insert_many_or_ignore<E>(
                entities: Vec<Self>,
                batch_size: usize,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: ReusableExecutor<Database = $db> + Send,
            {
                async move {
                    generic_insert_many_with_id_on_conflict::<Self, $db, _>(
                        executor,
                        entities,
                        batch_size,
                        OnConflict::DoNothing,
                    )
                    .await
                }
            }
        }

        impl<T> InsertNoIdOrIgnore<$db> for T
        where
            T: CrudlyDefault + Schema + NoId + IntoRow<$db> + Send,
        {
            fn insert_or_ignore<'c, E>(
                self,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<bool>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async move {
                    let result = generic_insert_without_id_on_conflict::<Self, $db>(
                        executor,
                        self,
                        OnConflict::DoNothing,
                    )
                    .await?;
                    Ok(result.rows_affected() > 0)
                }
            }
        }

        impl<T> InsertManyNoIdOrIgnore<$db> for T
        where
            T: CrudlyDefault + Schema + NoId + IntoRow<$db> + Send,
        {
            fn insert_many_or_ignore<E>(
                entities: Vec<Self>,
                batch_size: usize,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: ReusableExecutor<Database = $db> + Send,
            {
                async move {
                    generic_insert_many_without_id_on_conflict::<Self, $db, _>(
                        executor,
                        entities,
                        batch_size,
                        OnConflict::DoNothing,
                    )
                    .await
                }
            }
        }

        impl<T> Upsert<$db> for T
        where
            T: CrudlyDefault + Schema + HasId + IntoRow<$db> + ExternallyAssignedId + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
            <T as HasId>::Id: 'static,
        {
            fn upsert<'c, E>(self, executor: E) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: Executor<'c, Database = $db>,
            {
                async {
                    generic_insert_with_id_on_conflict::<Self, $db>(
                        executor,
                        self,
                        upsert_by_id::<Self>(),
                    )
                    .await?;
                    Ok(())
                }
            }
        }

        impl<T> UpsertMany<$db> for T
        where
            T: CrudlyDefault + Schema + HasId + IntoRow<$db> + ExternallyAssignedId + Send,
            for<'q> <T as HasId>::Id: Encode<'q, $db> + Type<$db>,
            <T as HasId>::Id: 'static,
        {
            fn upsert_many<E>(
                entities: Vec<Self>,
                batch_size: usize,
                executor: E,
            ) -> impl Future<Output = sqlx::Result<()>> + Send
            where
                E: ReusableExecutor<Database = $db> + Send,
            {
                async move {
                    generic_insert_many_with_id_on_conflict::<Self, $db, _>(
                        executor,
                        entities,
                        batch_size,
                        upsert_by_id::<Self>(),
                    )
                    .await
                }
            }
        }
    };
}

#[cfg(feature = "postgres")]
impl_crud!(sqlx::Postgres);
#[cfg(feature = "sqlite")]
impl_crud!(sqlx::Sqlite);
#[cfg(feature = "mysql")]
impl_crud!(sqlx::MySql);
