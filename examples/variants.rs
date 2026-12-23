//! One table, several kinds of rows: shared columns plus columns that only some kinds fill.
//!
//! `Vehicle` holds the columns every vehicle has and keeps the rest in the `VehicleKind` enum. In
//! the table those are plain nullable columns, described by `VehicleRow`. The enum converts to and
//! from `VehicleRow`, and `#[sqlx(flatten, try_from = "VehicleRow")]` makes both sqlx (reading)
//! and crudly (writing) go through it.
//!
//! A column can belong to several kinds: cars and trucks both have `seats`, trucks and trailers
//! both have `payload_kg`.

use crudly::{CrudlyDefault, InsertMany, IntoRow, Schema, SelectAll};
use sqlx::{FromRow, SqlitePool, query};

const CREATE_VEHICLES_TABLE_SQL: &str = "CREATE TABLE vehicles (
    id INTEGER PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    seats INTEGER NULL,
    payload_kg REAL NULL
);";

#[derive(FromRow, IntoRow, Schema, Clone, Debug, PartialEq)]
#[crudly(table = "vehicles", external_ids)]
struct Vehicle {
    #[crudly(id)]
    id: i64,
    name: String,
    #[sqlx(flatten, try_from = "VehicleKindFlat")]
    kind: VehicleKind,
}

impl CrudlyDefault for Vehicle {}

#[derive(Clone, Debug, PartialEq)]
enum VehicleKind {
    Car { seats: i64 },
    Truck { seats: i64, payload_kg: f64 },
    Trailer { payload_kg: f64 },
}

/// The kind-dependent columns as stored: a discriminator plus every other column, nullable.
#[derive(FromRow, IntoRow)]
struct VehicleKindFlat {
    kind: String,
    seats: Option<i64>,
    payload_kg: Option<f64>,
}

impl From<VehicleKind> for VehicleKindFlat {
    fn from(kind: VehicleKind) -> Self {
        match kind {
            VehicleKind::Car { seats } => VehicleKindFlat {
                kind: "car".to_string(),
                seats: Some(seats),
                payload_kg: None,
            },
            VehicleKind::Truck { seats, payload_kg } => VehicleKindFlat {
                kind: "truck".to_string(),
                seats: Some(seats),
                payload_kg: Some(payload_kg),
            },
            VehicleKind::Trailer { payload_kg } => VehicleKindFlat {
                kind: "trailer".to_string(),
                seats: None,
                payload_kg: Some(payload_kg),
            },
        }
    }
}

impl TryFrom<VehicleKindFlat> for VehicleKind {
    type Error = String;

    fn try_from(row: VehicleKindFlat) -> Result<Self, Self::Error> {
        let missing = |column: &str| format!("{column} is NULL for a {}", row.kind);
        match row.kind.as_str() {
            "car" => Ok(VehicleKind::Car {
                seats: row.seats.ok_or_else(|| missing("seats"))?,
            }),
            "truck" => Ok(VehicleKind::Truck {
                seats: row.seats.ok_or_else(|| missing("seats"))?,
                payload_kg: row.payload_kg.ok_or_else(|| missing("payload_kg"))?,
            }),
            "trailer" => Ok(VehicleKind::Trailer {
                payload_kg: row.payload_kg.ok_or_else(|| missing("payload_kg"))?,
            }),
            other => Err(format!("unknown vehicle kind {other:?}")),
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

    let vehicles = vec![
        Vehicle {
            id: 1,
            name: "Hatchback".to_string(),
            kind: VehicleKind::Car { seats: 5 },
        },
        Vehicle {
            id: 2,
            name: "Hauler".to_string(),
            kind: VehicleKind::Truck {
                seats: 3,
                payload_kg: 12_000.0,
            },
        },
        Vehicle {
            id: 3,
            name: "Flatbed".to_string(),
            kind: VehicleKind::Trailer {
                payload_kg: 20_000.0,
            },
        },
    ];

    // All kinds in one batch: each fills its own columns and leaves the others NULL.
    Vehicle::insert_many(vehicles.clone(), 100, &pool)
        .await
        .unwrap();

    assert_eq!(Vehicle::select_all(&pool).await.unwrap(), vehicles);
}
