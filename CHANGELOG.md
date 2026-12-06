# Changelog

All notable changes to Crucible Core. Versions follow [Semantic Versioning](https://semver.org/) as described in the [versioning policy](VERSIONING.md); while the major version is 0, a minor version may change behavior.

## 0.2.1 — 2026-12-06

Documentation update. The code of the libraries and the administrator client is unchanged from 0.2.0, apart from the workspace version.

### Changed

- Updated the README, documentation index, administrator, running, extensions, user and architecture guides for the 0.2 feature set: the prebuilt Linux administrator and how to verify it, plugin management prerequisites (Python 3.11 or later, OpenSSL 3.0 or later, private store and inbox, key and configuration ownership), the 0.2 extension version range check, and the glossary. Documented the CI and release workflows.
- Documented that Core ships no plugin host, the store layout and the draft package format.

### Known issues

- Staging does not enforce the limit of 16 versions per plugin entry. After a 17th version, the console shows an error instead of that entry's version inventory until you remove versions that are neither selected nor the rollback target; the administrator guide describes the manual cleanup. Staging will refuse instead in a later release.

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
