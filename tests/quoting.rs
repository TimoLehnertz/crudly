//! Every statement quotes its column names, the id included, the way its database reads them.

#[path = "common/recorder.rs"]
mod recorder;

use crudly::{
    CrudlyDefault, DeleteById, IdExists, Insert, IntoRow, Schema, SelectAll, SelectById,
    SelectByIds, UpdateById, Upsert,
};
use recorder::Recorder;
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
