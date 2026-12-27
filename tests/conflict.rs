//! Conflict handling: `insert_or_ignore`, `insert_many_or_ignore`, `upsert`, `upsert_many`.

use common::sqlite;
use crudly::sql::{ConflictSql, OnConflict, OnConflictSyntax};
use crudly::{
    CrudlyDefault, InsertManyNoIdOrIgnore, InsertManyOrIgnore, InsertManyWithoutIdsOrIgnore,
    InsertNoIdOrIgnore, InsertOrIgnore, InsertWithoutIdOrIgnore, IntoRow, Schema, SelectAll,
    SelectAllNoId, SelectById, Upsert, UpsertMany,
};
use sqlx::{FromRow, MySql, Postgres, Sqlite, SqlitePool};

mod common;

#[derive(FromRow, IntoRow, Schema, Clone, PartialEq, Debug)]
#[crudly(external_ids, table = "users")]
struct ExternalUser {
    #[crudly(id)]
    id: i64,
    name: String,
}
impl CrudlyDefault for ExternalUser {}

fn ext(id: i64, name: &str) -> ExternalUser {
    ExternalUser {
        id,
        name: name.to_string(),
    }
}

#[derive(FromRow, IntoRow, Schema, Clone, PartialEq, Debug)]
#[crudly(table = "users")]
struct DbUser {
    #[crudly(id)]
    id: i64,
    name: String,
}
impl CrudlyDefault for DbUser {}

fn db(name: &str) -> DbUser {
    DbUser {
        id: 0,
        name: name.to_string(),
    }
}

#[derive(FromRow, IntoRow, Schema, Clone, PartialEq, Debug)]
#[crudly(table = "tags")]
struct Tag {
    name: String,
}
impl CrudlyDefault for Tag {}

fn tag(name: &str) -> Tag {
    Tag {
        name: name.to_string(),
    }
}

/// `name` is unique so that DB-assigned ids can conflict on something.
async fn users_db() -> SqlitePool {
    sqlite::memory_with_schema(
        "CREATE TABLE users (id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL UNIQUE);",
    )
    .await
}

async fn tags_db() -> SqlitePool {
    sqlite::memory_with_schema("CREATE TABLE tags (name TEXT NOT NULL UNIQUE);").await
}

// ------------------------------------ or ignore ------------------------------------

#[tokio::test]
async fn insert_or_ignore_external_id() {
    let pool = users_db().await;
    assert!(ext(1, "a").insert_or_ignore(&pool).await.unwrap());
    // Same id: skipped, existing row untouched.
    assert!(!ext(1, "b").insert_or_ignore(&pool).await.unwrap());
    // Different id but same unique name: also skipped (DO NOTHING has no target).
    assert!(!ext(2, "a").insert_or_ignore(&pool).await.unwrap());

    assert_eq!(
        ExternalUser::select_all(&pool).await.unwrap(),
        vec![ext(1, "a")]
    );
}

#[tokio::test]
async fn insert_or_ignore_db_assigned_id() {
    let pool = users_db().await;
    assert_eq!(db("a").insert_or_ignore(&pool).await.unwrap(), Some(1));
    // A skipped row must not report a (stale) id.
    assert_eq!(db("a").insert_or_ignore(&pool).await.unwrap(), None);
    // The returned id is the one of the newly inserted row. Skipped rows may still consume an
    // AUTOINCREMENT value (they do in SQLite, Postgres and MySQL), so ids can have gaps.
    let b_id = db("b").insert_or_ignore(&pool).await.unwrap().unwrap();
    let b = DbUser::select_by_id(&b_id, &pool).await.unwrap().unwrap();
    assert_eq!(b.name, "b");
}

#[tokio::test]
async fn insert_or_ignore_no_id() {
    let pool = tags_db().await;
    assert!(tag("x").insert_or_ignore(&pool).await.unwrap());
    assert!(!tag("x").insert_or_ignore(&pool).await.unwrap());
    assert_eq!(Tag::select_all(&pool).await.unwrap(), vec![tag("x")]);
}

#[tokio::test]
async fn insert_many_or_ignore_external_ids() {
    for batch_size in [0, 1, 2] {
        let pool = users_db().await;
        ext(2, "existing").insert_or_ignore(&pool).await.unwrap();

        let users = vec![
            ext(1, "a"),
            ext(2, "b"),
            ext(3, "c"),
            ext(3, "dup in batch"),
        ];
        ExternalUser::insert_many_or_ignore(users, batch_size, &pool)
            .await
            .unwrap();

        assert_eq!(
            ExternalUser::select_all(&pool).await.unwrap(),
            vec![ext(1, "a"), ext(2, "existing"), ext(3, "c")],
            "batch_size = {batch_size}"
        );
    }
}

#[tokio::test]
async fn insert_many_or_ignore_db_assigned_ids() {
    let pool = users_db().await;
    db("b").insert_or_ignore(&pool).await.unwrap();

    DbUser::insert_many_or_ignore(vec![db("a"), db("b"), db("c")], 2, &pool)
        .await
        .unwrap();

    let mut names: Vec<String> = DbUser::select_all(&pool)
        .await
        .unwrap()
        .into_iter()
        .map(|u| u.name)
        .collect();
    names.sort();
    assert_eq!(names, vec!["a", "b", "c"]);
}

#[tokio::test]
async fn insert_many_or_ignore_no_id() {
    let pool = tags_db().await;
    Tag::insert_many_or_ignore(vec![tag("x"), tag("y"), tag("x")], 0, &pool)
        .await
        .unwrap();
    assert_eq!(
        Tag::select_all(&pool).await.unwrap(),
        vec![tag("x"), tag("y")]
    );
}

// ------------------------------------ upsert ------------------------------------

#[tokio::test]
async fn upsert_inserts_then_updates() {
    let pool = users_db().await;
    ext(1, "a").upsert(&pool).await.unwrap();
    ext(1, "renamed").upsert(&pool).await.unwrap();
    ext(2, "b").upsert(&pool).await.unwrap();

    assert_eq!(
        ExternalUser::select_all(&pool).await.unwrap(),
        vec![ext(1, "renamed"), ext(2, "b")]
    );
}

#[tokio::test]
async fn upsert_conflict_on_other_unique_column_still_fails() {
    // The conflict target is the id column; other unique constraints keep failing on
    // Postgres and SQLite (MySQL would update instead).
    let pool = users_db().await;
    ext(1, "a").upsert(&pool).await.unwrap();
    assert!(ext(2, "a").upsert(&pool).await.is_err());
}

#[tokio::test]
async fn upsert_many() {
    for batch_size in [0, 1, 2] {
        let pool = users_db().await;
        ext(1, "old 1").upsert(&pool).await.unwrap();
        ext(2, "old 2").upsert(&pool).await.unwrap();

        ExternalUser::upsert_many(
            vec![ext(2, "new 2"), ext(3, "new 3"), ext(1, "new 1")],
            batch_size,
            &pool,
        )
        .await
        .unwrap();

        assert_eq!(
            ExternalUser::select_all(&pool).await.unwrap(),
            vec![ext(1, "new 1"), ext(2, "new 2"), ext(3, "new 3")],
            "batch_size = {batch_size}"
        );
    }
}

#[tokio::test]
async fn upsert_many_duplicate_id_in_batch_last_wins_on_sqlite() {
    let pool = users_db().await;
    ExternalUser::upsert_many(vec![ext(1, "first"), ext(1, "second")], 0, &pool)
        .await
        .unwrap();
    assert_eq!(
        ExternalUser::select_all(&pool).await.unwrap(),
        vec![ext(1, "second")]
    );
}

// ------------------------------------ generated SQL ------------------------------------

fn update_by_id() -> OnConflict {
    OnConflict::Update {
        target: vec!["id"],
        columns: vec!["name", "email"],
    }
}

#[test]
fn conflict_sql_postgres_and_sqlite() {
    let postgres = (
        <Postgres as OnConflictSyntax>::conflict_sql as fn(&_) -> _,
        r#" ON CONFLICT ("id") DO UPDATE SET "name"=excluded."name","email"=excluded."email""#,
    );
    let sqlite = (
        <Sqlite as OnConflictSyntax>::conflict_sql as fn(&_) -> _,
        " ON CONFLICT (`id`) DO UPDATE SET `name`=excluded.`name`,`email`=excluded.`email`",
    );
    for (sql, update) in [postgres, sqlite] {
        assert_eq!(sql(&OnConflict::Fail), ConflictSql::none());
        assert_eq!(
            sql(&OnConflict::DoNothing),
            ConflictSql {
                insert_into: "INSERT INTO",
                suffix: " ON CONFLICT DO NOTHING".to_string(),
            }
        );
        assert_eq!(
            sql(&update_by_id()),
            ConflictSql {
                insert_into: "INSERT INTO",
                suffix: update.to_string(),
            }
        );
    }
}

#[test]
fn conflict_sql_mysql() {
    assert_eq!(MySql::conflict_sql(&OnConflict::Fail), ConflictSql::none());
    assert_eq!(
        MySql::conflict_sql(&OnConflict::DoNothing),
        ConflictSql {
            insert_into: "INSERT IGNORE INTO",
            suffix: String::new(),
        }
    );
    assert_eq!(
        MySql::conflict_sql(&update_by_id()),
        ConflictSql {
            insert_into: "INSERT INTO",
            suffix: r#" ON DUPLICATE KEY UPDATE `name`=VALUES(`name`),`email`=VALUES(`email`)"#
                .to_string(),
        }
    );
}

// ------------------------------- entities with only an id -------------------------------

#[derive(FromRow, IntoRow, Schema, Clone, PartialEq, Debug)]
#[crudly(external_ids, table = "badges")]
struct ExternalBadge {
    #[crudly(id)]
    id: i64,
}
impl CrudlyDefault for ExternalBadge {}

#[derive(FromRow, IntoRow, Schema, Clone, PartialEq, Debug)]
#[crudly(table = "badges")]
struct DbBadge {
    #[crudly(id)]
    id: i64,
}
impl CrudlyDefault for DbBadge {}

async fn badges_db() -> SqlitePool {
    sqlite::memory_with_schema("CREATE TABLE badges (id INTEGER PRIMARY KEY AUTOINCREMENT);").await
}

#[tokio::test]
async fn id_only_external_or_ignore_and_upsert() {
    let pool = badges_db().await;
    let badge = ExternalBadge { id: 7 };
    assert!(badge.clone().insert_or_ignore(&pool).await.unwrap());
    assert!(!badge.clone().insert_or_ignore(&pool).await.unwrap());
    // No column to update: upserting an existing id keeps the row.
    badge.clone().upsert(&pool).await.unwrap();
    ExternalBadge::upsert_many(vec![badge.clone(), ExternalBadge { id: 8 }], 0, &pool)
        .await
        .unwrap();
    assert_eq!(
        ExternalBadge::select_all(&pool).await.unwrap(),
        vec![badge, ExternalBadge { id: 8 }]
    );
}

#[tokio::test]
async fn id_only_db_assigned_or_ignore_uses_default_values() {
    let pool = badges_db().await;
    let id = DbBadge { id: 0 }.insert_or_ignore(&pool).await.unwrap();
    assert_eq!(id, Some(1));
    DbBadge::insert_many_or_ignore(vec![DbBadge { id: 0 }, DbBadge { id: 0 }], 0, &pool)
        .await
        .unwrap();
    assert_eq!(DbBadge::select_all(&pool).await.unwrap().len(), 3);
}

#[test]
fn conflict_sql_update_without_columns() {
    let update_nothing = OnConflict::Update {
        target: vec!["id"],
        columns: vec![],
    };
    assert_eq!(
        Postgres::conflict_sql(&update_nothing),
        ConflictSql {
            insert_into: "INSERT INTO",
            suffix: r#" ON CONFLICT ("id") DO NOTHING"#.to_string(),
        }
    );
    assert_eq!(
        Sqlite::conflict_sql(&update_nothing),
        ConflictSql {
            insert_into: "INSERT INTO",
            suffix: " ON CONFLICT (`id`) DO NOTHING".to_string(),
        }
    );
    assert_eq!(
        MySql::conflict_sql(&update_nothing),
        ConflictSql {
            insert_into: "INSERT INTO",
            suffix: r#" ON DUPLICATE KEY UPDATE `id`=`id`"#.to_string(),
        }
    );
}

#[test]
fn conflict_sql_sqlite_default_values() {
    // SQLite rejects `DEFAULT VALUES ON CONFLICT ...`.
    assert_eq!(
        Sqlite::defaults_conflict_sql(&OnConflict::DoNothing),
        ConflictSql {
            insert_into: "INSERT OR IGNORE INTO",
            suffix: String::new(),
        }
    );
    // Postgres accepts it.
    assert_eq!(
        Postgres::defaults_conflict_sql(&OnConflict::DoNothing),
        Postgres::conflict_sql(&OnConflict::DoNothing)
    );
}
