use common::mock_db::{MockArguments, MockDB};
use crudly::{HasColumns, InsertManyNoId, IntoRow, IntoRowNulls, Schema};
use serde::Serialize;

mod common;

fn bind_mock<R: IntoRow<MockDB>>(row: R, args: &mut MockArguments) -> sqlx::Result<()> {
    IntoRow::<MockDB>::bind_arguments(row, args)
}

fn nulls_mock<R: IntoRowNulls<MockDB>>(args: &mut MockArguments) -> sqlx::Result<()> {
    R::bind_nulls(args)
}

#[test]
fn binds_one_null_per_column() {
    #[derive(IntoRow, IntoRowNulls)]
    #[sqlx(rename_all = "camelCase")]
    struct Row {
        #[crudly(id)]
        _id: String,
        first_name: String,
        #[sqlx(rename = "nick")]
        nickname: Option<String>,
        #[sqlx(skip)]
        _skipped: String,
    }

    assert_eq!(Row::columns(), vec!["firstName", "nick"]);
    let mut args = MockArguments::default();
    nulls_mock::<Row>(&mut args).unwrap();
    assert_eq!(args.values, vec![None, None]);
}

/// Neither field type implements `Encode` for the mock database: this only compiles if the `NULL`s
/// are bound as the type `IntoRow` binds (`String` for `try_into = "String"`, `Json<T>` for `json`).
#[test]
fn nulls_use_the_bound_type() {
    #[derive(Serialize)]
    struct Payload {
        _value: i32,
    }

    struct Code(u8);

    impl std::fmt::Display for Code {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "code-{}", self.0)
        }
    }

    #[derive(IntoRow, IntoRowNulls)]
    struct Row {
        #[crudly(try_into = "String")]
        code: Code,
        #[crudly(json)]
        payload: Payload,
        #[crudly(json(nullable))]
        maybe_payload: Option<Payload>,
    }

    assert_eq!(Row::columns(), vec!["code", "payload", "maybe_payload"]);
    let mut args = MockArguments::default();
    nulls_mock::<Row>(&mut args).unwrap();
    assert_eq!(args.values, vec![None, None, None]);
}

#[test]
fn flatten_delegates_to_inner_into_row_nulls() {
    #[derive(IntoRow, IntoRowNulls)]
    struct Inner {
        b: String,
        c: String,
    }

    #[derive(IntoRow, IntoRowNulls)]
    struct Outer {
        a: String,
        #[crudly(flatten)]
        inner: Inner,
    }

    assert_eq!(Outer::columns(), vec!["a", "b", "c"]);
    let mut args = MockArguments::default();
    nulls_mock::<Outer>(&mut args).unwrap();
    assert_eq!(args.values, vec![None, None, None]);
}

#[derive(IntoRow, IntoRowNulls)]
struct Extra {
    color: String,
    note: Option<String>,
}

#[test]
fn option_binds_row_or_nulls() {
    assert_eq!(
        <Option<Extra> as HasColumns>::columns(),
        vec!["color", "note"]
    );

    let mut args = MockArguments::default();
    bind_mock(
        Some(Extra {
            color: "red".into(),
            note: None,
        }),
        &mut args,
    )
    .unwrap();
    bind_mock(None::<Extra>, &mut args).unwrap();
    assert_eq!(args.values, vec![Some("red".into()), None, None, None]);
}

#[test]
fn nested_option_binds_nulls() {
    let mut args = MockArguments::default();
    nulls_mock::<Option<Option<Extra>>>(&mut args).unwrap();
    assert_eq!(args.values, vec![None, None]);
}

#[derive(IntoRow, Schema)]
#[crudly(table = "things")]
struct Thing {
    name: String,
    #[crudly(flatten)]
    extra: Option<Extra>,
}

impl crudly::CrudlyDefault for Thing {}

#[tokio::test]
async fn flattened_option_inserts_values_or_nulls() {
    let pool = common::sqlite::memory_with_schema(
        "CREATE TABLE things (name TEXT NOT NULL, color TEXT NULL, note TEXT NULL);",
    )
    .await;

    assert_eq!(<Thing as Schema>::columns(), vec!["name", "color", "note"]);
    Thing::insert_many(
        vec![
            Thing {
                name: "with".into(),
                extra: Some(Extra {
                    color: "red".into(),
                    note: Some("shiny".into()),
                }),
            },
            Thing {
                name: "without".into(),
                extra: None,
            },
        ],
        10,
        &pool,
    )
    .await
    .unwrap();

    let rows: Vec<(String, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT name, color, note FROM things ORDER BY name")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        rows,
        vec![
            ("with".into(), Some("red".into()), Some("shiny".into())),
            ("without".into(), None, None),
        ]
    );
}
