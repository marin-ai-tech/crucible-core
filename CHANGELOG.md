# Changelog

All notable changes to Crucible Core. Versions follow [Semantic Versioning](https://semver.org/) as described in the [versioning policy](VERSIONING.md); while the major version is 0, a minor version may change behavior.

## 0.2.0 — 2026-12-06

Plugin management and declarative panels in the administrator client, and a prebuilt Linux administrator. The engine library APIs are unchanged; extensions must declare a Core 0.2 version range.

### Added

- Optional signed-plugin management in the administrator client, with a version inventory, package staging, explicit selection and rollback.
- Declarative panels from verified plugin packages, with optional live fields reported by the managed host for the loaded package.
- A prebuilt Linux x86_64 administrator client alongside the source archive.

### Changed

- **Breaking for extensions:** Core 0.2.0 rejects an extension whose `extension.toml` declares `core = "^0.1"`, because a `^0.1` range does not include 0.2. To migrate, verify your extension against this release and change the range to `core = "^0.2"`. The included launch fixtures use the new range.

## 0.1.0 — 2026-11-19

The first source release of the Crucible Core Rust workspace and its administrator client.

### Added

- Entity and component storage, prototype loading, and localization.
- Tile maps, 2D physics, fixed-tick simulation, and effects with conditions.
- Engine integration interfaces, player sessions, state replication, and test utilities.
- Administrator client for local process control, logs, SQLite tick history, and per-handler measurements.
