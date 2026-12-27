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

### Changed

- **Breaking:** `select_by_ids` runs one `SELECT` per batch, as `insert_many` does, instead of one
  statement for all batches. With a `batch_size` it can therefore take more ids than fit into one
  statement. Rows are ordered by id only within a batch, and an id that is given twice returns its row
  twice if the two are in different batches. A `batch_size` of `0` still runs one statement for all ids.
  The executor has to be a `ReusableExecutor` (a pool, a connection, a transaction or a `&mut` of one)
  instead of any `Executor`. This applies to `SelectByIds` and `generic_select_by_ids`.

### Fixed

- On Postgres, `insert` and `insert_or_ignore` for database-assigned ids failed for `serial` and
  `smallserial` id columns: the returned id was decoded as `i64` but sent as `int4` / `int2`. It is
  now cast to `int8` in the `RETURNING` clause.
- Fields with a raw identifier such as `r#type` map to the column `type`, like in sqlx's `FromRow`,
  instead of `r#type`.
- `select_by_ids` failed on SQLite with "Expression tree is too large" when the ids made more than 1000
  batches, and with "too many SQL variables" for more than 32,766 ids. See "Changed".
- On MySQL, column names are quoted with backticks. In double quotes MySQL reads them as string
  literals unless `ANSI_QUOTES` is set, so writes failed and selects returned the column names.
- The id column is quoted in every statement. On Postgres, ids with upper case letters in their column
  name (such as `userId`) could be inserted but not selected, updated or deleted.
- `#[derive(Schema)]` accepts `rename_all` and `default` in `#[crudly(...)]` on the struct, as
  `#[derive(IntoRow)]` does, and can be derived alone on a struct with `#[sqlx(...)]` attributes.
- On SQLite, column names are quoted with backticks. In double quotes SQLite reads a name that is no
  column of the table as a string literal, so with a wrong id column `select_by_id`, `id_exists`,
  `update_by_id` and `delete_by_id` found nothing in place of an error.
- Column names may contain quotes.
- The error type of a `try_from` / `try_into` conversion no longer has to implement `std::error::Error`:
  whatever converts into a boxed error works, such as `String`, like in sqlx's `FromRow`.
