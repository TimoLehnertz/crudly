//! One table, several kinds of rows: shared columns plus a set of columns per variant.
//!
//! `Vehicle` maps the shared columns and keeps the rest in the `VehicleKind` enum. Each variant
//! fills its own columns and leaves the columns of the other variants `NULL`.
//!
//! An `INSERT` names every column, so the absent variants still have to bind something for theirs.
//! [`IntoRowNulls`] binds those `NULL`s with the SQL type of each column. That matters on Postgres:
//! there a `NULL` bound as one fixed type, such as `Option::<i64>::None`, is sent as `int8`, which
//! Postgres refuses to assign to columns of other types (enums, timestamps, json, ...).
//!
//! The example runs on SQLite, which accepts any `NULL`, but the code is the same for Postgres.

use crudly::{CrudlyDefault, HasColumns, Insert, IntoRow, IntoRowNulls, Schema, SelectAll};
use sqlx::sqlite::SqliteRow;
use sqlx::{Database, Encode, FromRow, Row, SqlitePool, Type, query};

const CREATE_VEHICLES_TABLE_SQL: &str = "CREATE TABLE vehicles (
    id INTEGER PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    seats INTEGER NULL,
    payload_kg REAL NULL,
    trailer TEXT NULL
);";

#[derive(Clone, FromRow, IntoRow, Schema, Debug, PartialEq)]
#[crudly(external_ids)]
struct Vehicle {
    // ----- Shared columns -----
    #[crudly(id)]
    id: i64,
    name: String,
    /// The columns that exactly one of the variants has
    #[sqlx(flatten)]
    kind: VehicleKind,
}

impl CrudlyDefault for Vehicle {}

#[derive(Clone, Debug, PartialEq)]
enum VehicleKind {
    Car(Car),
    Truck(Truck),
}

/// The columns only cars fill.
#[derive(Clone, FromRow, IntoRow, IntoRowNulls, Debug, PartialEq)]
struct Car {
    seats: i64,
}

/// The columns only trucks fill.
#[derive(Clone, FromRow, IntoRow, IntoRowNulls, Debug, PartialEq)]
struct Truck {
    payload_kg: f64,
    trailer: Option<String>,
}

/// The `kind` discriminator column, then the columns of every variant.
impl HasColumns for VehicleKind {
    fn columns() -> Vec<&'static str> {
        let mut columns = vec!["kind"];
        columns.extend(Car::columns());
        columns.extend(Truck::columns());
        columns
    }
}

/// Binds the discriminator, then each variant as an `Option`: the present one binds its values,
/// the absent ones bind typed `NULL`s through [`IntoRowNulls`].
impl<DB: Database> IntoRow<DB> for VehicleKind
where
    &'static str: for<'q> Encode<'q, DB> + Type<DB>,
    Option<Car>: IntoRow<DB>,
    Option<Truck>: IntoRow<DB>,
{
    fn bind_arguments(self, arguments: &mut DB::Arguments) -> sqlx::Result<()> {
        use sqlx::Arguments as _;
        let (kind, car, truck) = match self {
            VehicleKind::Car(car) => ("car", Some(car), None),
            VehicleKind::Truck(truck) => ("truck", None, Some(truck)),
        };
        arguments.add(kind).map_err(sqlx::Error::Encode)?;
        // IntoRow is implemented for `Option<T>` where `T: IntoRow + IntoRowNulls`.
        car.bind_arguments(arguments)?;
        truck.bind_arguments(arguments)?;
        Ok(())
    }
}

/// Reads the discriminator to pick the variant whose columns to decode.
impl<'r> FromRow<'r, SqliteRow> for VehicleKind {
    fn from_row(row: &'r SqliteRow) -> sqlx::Result<Self> {
        let kind: String = row.try_get("kind")?;
        match kind.as_str() {
            "car" => Ok(VehicleKind::Car(Car::from_row(row)?)),
            "truck" => Ok(VehicleKind::Truck(Truck::from_row(row)?)),
            other => Err(sqlx::Error::Decode(
                format!("unknown vehicle kind {other:?}").into(),
            )),
        }
    }
}

#[tokio::main]
async fn main() {
    let pool = SqlitePool::connect("sqlite::memory:").await.unwrap();
    query(CREATE_VEHICLES_TABLE_SQL)
        .execute(&pool)
        .await
        .unwrap();

    // ------------------- Inserting -------------------

    let car = Vehicle {
        id: 0,
        name: "Hatchback".to_string(),
        kind: VehicleKind::Car(Car { seats: 5 }),
    };
    let truck = Vehicle {
        id: 1,
        name: "Hauler".to_string(),
        kind: VehicleKind::Truck(Truck {
            payload_kg: 12_000.0,
            trailer: Some("flatbed".to_string()),
        }),
    };

    Vehicle::insert(car.clone(), &pool).await.unwrap();
    Vehicle::insert(truck.clone(), &pool).await.unwrap();

    // --------------- Reading them back ---------------

    let vehicles = Vehicle::select_all(&pool).await.unwrap();
    assert_eq!(vehicles, vec![car, truck]);
}
