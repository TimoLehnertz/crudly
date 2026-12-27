//! Every statement quotes its column names, the id included, the way its database reads them.

#[path = "common/recorder.rs"]
mod recorder;
#[path = "common/sqlite.rs"]
mod sqlite;

use crudly::{
    CrudlyDefault, DeleteById, IdExists, Insert, IntoRow, Schema, SelectAll, SelectById,
    SelectByIds, UpdateById, Upsert,
};
use recorder::Recorder;
use sqlite::memory_with_schema;
use sqlx::{FromRow, MySql, Postgres};

#[derive(FromRow, IntoRow, Schema)]
#[crudly(external_ids, table = "users")]
#[sqlx(rename_all = "camelCase")]
struct User {
    #[crudly(id)]
    user_id: i64,
    full_name: String,
}
impl CrudlyDefault for User {}

fn user() -> User {
    User {
        user_id: 1,
        full_name: "Jane".to_string(),
    }
}

/// The SQL of every statement a [`User`] has.
macro_rules! statements {
    ($db:ty) => {{
        let db = Recorder::<$db>::new();
        let mut out = Vec::new();
        user().insert(&db).await.unwrap();
        out.push(db.sql());
        user().upsert(&db).await.unwrap();
        out.push(db.sql());
        user().update_by_id(&db).await.unwrap();
        out.push(db.sql());
        User::select_all(&db).await.unwrap();
        out.push(db.sql());
        User::select_by_id(&1, &db).await.unwrap();
        out.push(db.sql());
        User::select_by_ids(vec![1, 2], 0, &db).await.unwrap();
        out.push(db.sql());
        User::id_exists(&1, &db).await.unwrap();
        out.push(db.sql());
        User::delete_by_id(&1, &db).await.unwrap();
        out.push(db.sql());
        out
    }};
}

/// Unquoted, Postgres would fold `userId` to `userid`.
#[tokio::test]
async fn postgres() {
    assert_eq!(
        statements!(Postgres),
        [
            r#"INSERT INTO users ("userId","fullName") VALUES ($1,$2)"#,
            r#"INSERT INTO users ("userId","fullName") VALUES ($1,$2) ON CONFLICT ("userId") DO UPDATE SET "fullName"=excluded."fullName""#,
            r#"UPDATE users SET "fullName"=$1 WHERE "userId" = $2"#,
            r#"SELECT "userId","fullName" FROM users ORDER BY "userId" ASC;"#,
            r#"SELECT "userId","fullName" FROM users WHERE "userId" = $1;"#,
            r#"SELECT "userId","fullName" FROM users WHERE "userId" IN ($1,$2) ORDER BY "userId" ASC;"#,
            r#"SELECT 1 FROM users WHERE "userId" = $1;"#,
            r#"DELETE FROM users WHERE "userId" = $1"#,
        ]
    );
}

/// In double quotes, MySQL would read the names as string literals.
#[tokio::test]
async fn mysql() {
    assert_eq!(
        statements!(MySql),
        [
            "INSERT INTO users (`userId`,`fullName`) VALUES (?,?)",
            "INSERT INTO users (`userId`,`fullName`) VALUES (?,?) ON DUPLICATE KEY UPDATE `fullName`=VALUES(`fullName`)",
            "UPDATE users SET `fullName`=? WHERE `userId` = ?",
            "SELECT `userId`,`fullName` FROM users ORDER BY `userId` ASC;",
            "SELECT `userId`,`fullName` FROM users WHERE `userId` = ?;",
            "SELECT `userId`,`fullName` FROM users WHERE `userId` IN (?,?) ORDER BY `userId` ASC;",
            "SELECT 1 FROM users WHERE `userId` = ?;",
            "DELETE FROM users WHERE `userId` = ?",
        ]
    );
}

/// In double quotes, SQLite would read a name that is no column as a string literal and find nothing.
#[tokio::test]
async fn sqlite_reports_a_missing_id_column() {
    let db = memory_with_schema("CREATE TABLE users (id INTEGER PRIMARY KEY, fullName TEXT)").await;
    let errors = [
        User::select_by_id(&1, &db).await.map(|_| ()),
        User::select_by_ids(vec![1], 0, &db).await.map(|_| ()),
        User::id_exists(&1, &db).await.map(|_| ()),
        user().update_by_id(&db).await.map(|_| ()),
        User::delete_by_id(&1, &db).await.map(|_| ()),
    ]
    .map(|result| result.unwrap_err().to_string());
    for error in errors {
        assert!(error.contains("no such column: userId"), "{error}");
    }
}

#[tokio::test]
async fn sqlite_columns_may_contain_quotes() {
    #[derive(Debug, PartialEq, Clone, FromRow, IntoRow, Schema)]
    #[crudly(external_ids, table = "lengths")]
    struct Length {
        #[crudly(id)]
        id: i64,
        #[sqlx(rename = "in\"")]
        inches: i64,
        #[sqlx(rename = "ft`")]
        feet: i64,
    }
    impl CrudlyDefault for Length {}

    let db = memory_with_schema(
        "CREATE TABLE lengths (id INTEGER PRIMARY KEY, [in\"] INTEGER, [ft`] INTEGER)",
    )
    .await;
    let length = Length {
        id: 1,
        inches: 24,
        feet: 2,
    };
    length.clone().insert(&db).await.unwrap();
    assert_eq!(Length::select_all(&db).await.unwrap(), [length]);
}
