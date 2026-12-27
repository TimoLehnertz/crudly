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
- On MySQL, column names are quoted with backticks. In double quotes MySQL reads them as string
  literals unless `ANSI_QUOTES` is set, so writes failed and selects returned the column names.
- The id column is quoted in every statement. On Postgres, ids with upper case letters in their column
  name (such as `userId`) could be inserted but not selected, updated or deleted.
- On SQLite, column names are quoted with backticks. In double quotes SQLite reads a name that is no
  column of the table as a string literal, so with a wrong id column `select_by_id`, `id_exists`,
  `update_by_id` and `delete_by_id` found nothing in place of an error.
- Column names may contain quotes.
