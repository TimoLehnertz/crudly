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
