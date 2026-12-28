# Changelog

All notable changes to Crucible Core. Versions follow [Semantic Versioning](https://semver.org/) as described in the [versioning policy](VERSIONING.md); while the major version is 0, a minor version may change behavior.

## 0.3.0 — 2026-12-28

The engine libraries catch up with the code that runs a full multiplayer host: change history and tick stamping in the world, map metadata and staged map loading, sensor events, stall-tolerant ticks, lag compensation inputs and finer replication controls. The administrator client gains a round director panel. Extensions must declare a Core 0.3 version range.

### Added

- **Entity world:** an opt-in, bounded change journal (`World::enable_change_journal`, `changes_since` with `ChangeCursor`), a structural change cursor, a prototype revision counter, and typed component readers.
- **Maps:** grid gravity (`Gravity`, `GravityAffected`), authored rooms with sector identifiers (`MapRoom`), paused and unlit maps, parsing separated from loading (`ParsedMap`, `load_parsed`), loads that record the SHA-256 of their source (`SourceLoadedMap`), prototype listings for admission checks, inert loading of unknown prototypes, grid lifetime epochs, and a shared cache for repeated radius queries.
- **Physics:** sensor contact events (`StartSensorCollide`, `EndSensorCollide`) separate from hard collisions. Sensor contacts stay out of the impulse solver, and their start or end does not wake bodies.
- **Ticks and rounds:** a catch-up reserve that pays overdue ticks after a short stall, single-step delivery for consumers that must see every frame, a real-time clock reset after manual stepping, and staged round maps (`PreparedRoundMaps::stage`) that validate and commit one tick after preparation.
- **Extensions:** in-memory prototype documents for the active extension (`Launcher::with_extension_prototype_document`).
- **Replication and input:** lag compensation inputs (`ViewDelays`, `InputView`, `active_input_view`), authoritative per-tick input capture (`RoundInputs`), input assignment captured on admission, opt-in out-of-order input for redundant transports, session-bound client events (`BoundClientEventPreparing`), targetless floor use (`FloorUseReceived`), presentation prototype overrides for full frames, sealed containers and private container viewers, and map state serializers with grid epochs.
- **Test support:** conversion between a test server and its runtime and bound input submission (`send_bound_input`).
- **Administrator client:** a Director panel that shows a host's round director (preset, budget, history and candidate events) and sends pause, resume, skip and force commands that the host applies and reports.

### Changed

- **Breaking for extensions:** Core 0.3.0 rejects an extension whose `extension.toml` declares `core = "^0.2"`. Verify your extension against this release and change the range to `core = "^0.3"`. The included launch fixtures use the new range.
- **Behavior:** changes made between ticks, for example by console commands or network handlers after the replication phase of tick T, are now stamped with tick T+1. Before, they were stamped T and a delta from an acknowledged tick T could omit them. `World::change_tick` and `World::set_change_tick` expose the stamp.
- **Breaking for struct literals:** public structs gained public fields, so code that builds them with a struct literal must set the new fields: `ObjectiveOutcome` (`private_role_name`, `description`), `LoadedMap` (`inert_prototypes`), `DueInput` (`assignment`), `InputCommandReceived` (`client_tick`, `origin`), `ClientEventReceived` (`origin`, `context_handled`) and `ContactEvent` (`sensor`). `ObjectiveOutcome::objective` now holds an objective key or localization key; the readable text moves to `description`.
- Several public enums gained variants, which affects exhaustive `match` expressions.
- Staging or installing a 17th version of a plugin entry now fails with "plugin version limit reached; remove an old version first", which fixes the known issue in 0.2.1.

### Fixed

- A release build of `crucible-ext` as a dependency no longer warns that the prototype reload field is never read.

### Security

- Updated `serde_json` to 1.0.157 for RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659. The administrator client parses JSON request bodies and director state with it.
- Updated `serde` to 1.0.230 and `pin-project-lite` to 0.2.19; the locked versions had been yanked from crates.io.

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
