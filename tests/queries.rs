use crudly::{
    CrudlyDefault, Insert, InsertMany, InsertManyWithoutIds, InsertWithoutId, IntoRow, Schema,
    SelectAll, SelectById, SelectByIds,
};
use sqlx::{SqlitePool, prelude::FromRow, query};

#[derive(FromRow, IntoRow, Schema, Default, Clone, PartialEq, Debug)]
#[crudly(table = "users")]
pub struct UserInternalID {
    #[crudly(id)]
    pub id: i64,
    pub name: String,
}
impl CrudlyDefault for UserInternalID {}

#[derive(FromRow, IntoRow, Schema, Default, Clone, PartialEq, Debug)]
#[crudly(external_ids, table = "users")]
pub struct UserExternalID {
    #[crudly(id)]
    pub id: i64,
    pub name: String,
}
impl CrudlyDefault for UserExternalID {}

async fn sqlite_mem() -> SqlitePool {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    query("CREATE TABLE users (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL);")
        .execute(&pool)
        .await
        .unwrap();
    pool
}

#[tokio::test]
async fn test_insert_external_id() {
    let pool = sqlite_mem().await;
    let user = UserExternalID {
        id: 42,
        name: "John Doe".to_string(),
    };
    user.insert(&pool).await.unwrap();

    let user = UserExternalID::select_by_id(&42, &pool)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.id, 42);
}

#[tokio::test]
async fn test_insert_db_id() {
    let pool = sqlite_mem().await;
    let user = UserInternalID {
        id: 42,
        name: "John Doe".to_string(),
    };
    let user_id = user.insert(&pool).await.unwrap();

    let user = UserInternalID::select_by_id(&user_id, &pool)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(user.id, user_id);
}

#[tokio::test]
async fn test_insert_many_external_ids() {
    let pool = sqlite_mem().await;
    let users = vec![
        UserExternalID {
            id: 1,
            ..Default::default()
        },
        UserExternalID {
            id: 2,
            ..Default::default()
        },
        UserExternalID {
            id: 3,
            ..Default::default()
        },
    ];
    UserExternalID::insert_many(users.clone(), 2, &pool)
        .await
        .unwrap();

    let all_users = UserExternalID::select_all(&pool).await.unwrap();
    assert_eq!(users, all_users);
}

#[tokio::test]
async fn test_insert_many_internal_ids() {
    let pool = sqlite_mem().await;
    let users = vec![
        UserInternalID::default(),
        UserInternalID::default(),
        UserInternalID::default(),
    ];

    UserInternalID::insert_many(users.clone(), 2, &pool)
        .await
        .unwrap();

    let all_users = UserInternalID::select_all(&pool).await.unwrap();
    assert_eq!(3, all_users.len());
}

#[tokio::test]
async fn test_select_by_ids() {
    let pool = sqlite_mem().await;

    UserExternalID::insert_many(
        vec![
            UserExternalID {
                id: 1,
                name: "A".to_string(),
            },
            UserExternalID {
                id: 2,
                name: "B".to_string(),
            },
            UserExternalID {
                id: 3,
                name: "C".to_string(),
            },
        ],
        0,
        &pool,
    )
    .await
    .unwrap();

    let selected = UserExternalID::select_by_ids(vec![3, 1], 0, &pool)
        .await
        .unwrap();

    assert_eq!(selected.len(), 2);
    assert_eq!(selected[0].id, 1);
    assert_eq!(selected[1].id, 3);

    let none = UserExternalID::select_by_ids(vec![], 2, &pool)
        .await
        .unwrap();

    assert!(none.is_empty());
}

/// More ids than fit into one statement: SQLite allows 32,766 variables.
#[tokio::test]
async fn select_by_ids_in_batches() {
    let pool = sqlite_mem().await;
    let users: Vec<UserExternalID> = (0..35_000)
        .map(|id| UserExternalID {
            id,
            ..Default::default()
        })
        .collect();
    UserExternalID::insert_many(users.clone(), 10_000, &pool)
        .await
        .unwrap();

    // The last batch has 5,000 ids.
    let selected = UserExternalID::select_by_ids((0..35_000).collect(), 10_000, &pool)
        .await
        .unwrap();
    assert!(selected == users);
}

#[tokio::test]
async fn select_by_ids_orders_and_deduplicates_within_a_batch() {
    let pool = sqlite_mem().await;
    let users: Vec<UserExternalID> = (1..=3)
        .map(|id| UserExternalID {
            id,
            ..Default::default()
        })
        .collect();
    UserExternalID::insert_many(users, 0, &pool).await.unwrap();

    for (batch_size, expected) in [(0, vec![1, 2, 3]), (3, vec![2, 3, 1, 3])] {
        let selected = UserExternalID::select_by_ids(vec![3, 2, 3, 1, 3], batch_size, &pool)
            .await
            .unwrap();
        let ids: Vec<i64> = selected.iter().map(|user| user.id).collect();
        assert_eq!(ids, expected, "batch size {batch_size}");
    }
}
