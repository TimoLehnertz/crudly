# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased](https://github.com/TimoLehnertz/crudly/compare/v0.6.0...main)

### Added

- Allow `flatten` together with `try_from` / `try_into` in `#[derive(IntoRow)]` and
  `#[derive(Schema)]`. The columns then come from the named row type, and the field is converted
  to it with `TryInto` before binding. `#[sqlx(flatten, try_from = "Row")]` thereby works for both
  sqlx's `FromRow` and crudly's `IntoRow`, for example to store an enum as one flat row. See variants example.

### Fixed

- On Postgres, `insert` and `insert_or_ignore` for database-assigned ids failed for `serial` and
  `smallserial` id columns: the returned id was decoded as `i64` but sent as `int4` / `int2`. It is
  now cast to `int8` in the `RETURNING` clause.
- Fields with a raw identifier such as `r#type` map to the column `type`, like in sqlx's `FromRow`,
  instead of `r#type`.
- `select_by_ids` failed on SQLite with "Expression tree is too large" when the ids made more than 1000
  batches. All ids now go into one `IN (...)` list, which is also faster on all three databases;
  `batch_size` has no effect anymore.
