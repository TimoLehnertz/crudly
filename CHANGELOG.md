# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Add the `IntoRowNulls` trait and `#[derive(IntoRowNulls)]`. They bind a `NULL` for every column of a
  row. This simplifies rows that have multiple variants. See the variants example.

### Fixed

