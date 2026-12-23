//! `flatten` together with `try_from` / `try_into`: the field is converted to another row type,
//! which provides the columns and the binding.

use common::mock_db::{MockArguments, MockDB};
use crudly::{CrudlyDefault, HasColumns, InsertManyWithoutIds, IntoRow, Schema, SelectAll};
use sqlx::FromRow;

mod common;

/// The stored form: one nullable column per variant field.
#[derive(FromRow, IntoRow, Debug, PartialEq)]
struct ShapeRow {
    kind: String,
    radius: Option<String>,
    side: Option<String>,
}

#[derive(Debug, PartialEq)]
enum Shape {
    Circle { radius: String },
    Square { side: String },
}

impl From<Shape> for ShapeRow {
    fn from(shape: Shape) -> Self {
        match shape {
            Shape::Circle { radius } => ShapeRow {
                kind: "circle".into(),
                radius: Some(radius),
                side: None,
            },
            Shape::Square { side } => ShapeRow {
                kind: "square".into(),
                radius: None,
                side: Some(side),
            },
        }
    }
}

impl TryFrom<ShapeRow> for Shape {
    type Error = String;

    fn try_from(row: ShapeRow) -> Result<Self, Self::Error> {
        match (row.kind.as_str(), row.radius, row.side) {
            ("circle", Some(radius), _) => Ok(Shape::Circle { radius }),
            ("square", _, Some(side)) => Ok(Shape::Square { side }),
            (kind, _, _) => Err(format!("invalid {kind} row")),
        }
    }
}

#[derive(FromRow, IntoRow, Schema, Debug, PartialEq)]
#[crudly(table = "drawings")]
struct Drawing {
    #[crudly(id)]
    id: i64,
    name: String,
    #[sqlx(flatten, try_from = "ShapeRow")]
    shape: Shape,
}

impl CrudlyDefault for Drawing {}

fn bind_mock<R: IntoRow<MockDB>>(row: R, args: &mut MockArguments) -> sqlx::Result<()> {
    IntoRow::<MockDB>::bind_arguments(row, args)
}

#[test]
fn columns_come_from_the_row_type() {
    assert_eq!(
        <Drawing as HasColumns>::columns(),
        vec!["name", "kind", "radius", "side"]
    );
    assert_eq!(
        <Drawing as Schema>::columns(),
        vec!["id", "name", "kind", "radius", "side"]
    );
}

#[test]
fn binds_the_converted_row() {
    let mut args = MockArguments::default();
    bind_mock(
        Drawing {
            id: 0,
            name: "sketch".into(),
            shape: Shape::Square { side: "2".into() },
        },
        &mut args,
    )
    .unwrap();
    assert_eq!(
        args.values,
        vec![
            Some("sketch".into()),
            Some("square".into()),
            None,
            Some("2".into())
        ]
    );
}

#[test]
fn crudly_try_into_is_the_same_as_sqlx_try_from() {
    #[derive(IntoRow)]
    struct Plain {
        #[crudly(flatten, try_into = "ShapeRow")]
        shape: Shape,
    }

    assert_eq!(Plain::columns(), vec!["kind", "radius", "side"]);
}

/// A conversion that fails surfaces as an encode error.
#[test]
fn failed_conversion_is_an_encode_error() {
    struct Odd;

    #[derive(Debug)]
    struct NoRow;

    impl std::fmt::Display for NoRow {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("no row for Odd")
        }
    }

    impl std::error::Error for NoRow {}

    impl TryFrom<Odd> for ShapeRow {
        type Error = NoRow;

        fn try_from(_: Odd) -> Result<Self, Self::Error> {
            Err(NoRow)
        }
    }

    #[derive(IntoRow)]
    struct WithOdd {
        #[crudly(flatten, try_into = "ShapeRow")]
        odd: Odd,
    }

    let mut args = MockArguments::default();
    let error = bind_mock(WithOdd { odd: Odd }, &mut args).unwrap_err();
    assert!(matches!(error, sqlx::Error::Encode(_)), "{error:?}");
    assert_eq!(
        error.to_string(),
        "error occurred while encoding a value: no row for Odd"
    );
    assert!(args.values.is_empty());
}

#[tokio::test]
async fn round_trips_through_sqlite() {
    let pool = common::sqlite::memory_with_schema(
        "CREATE TABLE drawings (
            id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
            name TEXT NOT NULL,
            kind TEXT NOT NULL,
            radius TEXT NULL,
            side TEXT NULL
        );",
    )
    .await;

    let drawings = vec![
        Drawing {
            id: 0,
            name: "coin".into(),
            shape: Shape::Circle { radius: "1".into() },
        },
        Drawing {
            id: 0,
            name: "tile".into(),
            shape: Shape::Square { side: "2".into() },
        },
    ];
    Drawing::insert_many(drawings, 10, &pool).await.unwrap();

    assert_eq!(
        Drawing::select_all(&pool).await.unwrap(),
        vec![
            Drawing {
                id: 1,
                name: "coin".into(),
                shape: Shape::Circle { radius: "1".into() },
            },
            Drawing {
                id: 2,
                name: "tile".into(),
                shape: Shape::Square { side: "2".into() },
            },
        ]
    );
}
