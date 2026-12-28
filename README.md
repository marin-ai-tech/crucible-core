# Crucible Core

<img src="docs/assets/crucible-core-icon.png" alt="Crucible Core icon" width="88" height="88" align="right">

Crucible Core is a Rust library workspace for building multiplayer simulations. It provides an entity-component-system world, typed data prototypes, tile maps, 2D physics, and a fixed-tick simulation loop. The workspace also contains an administrator client that supervises a host process, records its telemetry, and manages signed plugin packages for a host that supports them.

![A layered tile grid with three entity markers and traces between them](docs/assets/crucible-core-cover.jpg)

## On this page

- [Capabilities](#capabilities)
- [Quick start](#quick-start)
- [Prebuilt administrator client](#prebuilt-administrator-client)
- [Documentation](#documentation)
- [Development process](#development-process)
- [License](#license)

## Capabilities

| Area | Contents |
| --- | --- |
| World and data | `crucible-ecs`, `crucible-ecs-macros`, `crucible-proto`, `crucible-loc` |
| Simulation | `crucible-map`, `crucible-physics`, `crucible-loop`, `crucible-effects` |
| Integration | `crucible-ext`, `crucible-players`, `crucible-replication` |
| Test support | `crucible-testkit` |
| Administration | `crucible-admin` in `backend/apps/admin`: process control, logs, tick history, a round director panel, signed-plugin management, and declarative plugin panels |
| Plugin tools | Python scripts in `tools/plugin-preflight` that verify, stage, and select signed plugin packages for the administrator client |

The workspace does not include a plugin host. The administrator client manages a package store for a host that you supply. See [Administrator client](docs/en/admin.md#manage-signed-packages).

## Quick start

Use Rust 1.100.0 and a C compiler and linker on Linux. Rustup selects the pinned toolchain from `backend/rust-toolchain.toml`.

```sh
cd backend
cargo test --workspace --locked
```

## Prebuilt administrator client

Each GitHub release provides the source archive, a prebuilt `crucible-admin` for Linux x86_64, and a `SHA256SUMS` manifest. The prebuilt client requires glibc 2.39 or later; run `ldd --version` to check your system. On other systems, [build the client from source](docs/en/admin.md#install-the-console).

## Documentation

- [User guide](docs/en/user-guide.md) covers the toolchain, checks, API documentation, and the release downloads.
- [Architecture](docs/en/architecture.md) explains the workspace and how data moves through a simulation tick.
- [Simulation loop](docs/en/simulation-loop.md) traces the work done inside a tick and the data passed to the host.
- [Simulation metrics](docs/en/metrics.md) documents counters, tick timings, and integration with host monitoring.
- [Administrator client](docs/en/admin.md) covers installation, host control, logs, tick history, the round director panel, signed-plugin management, and plugin panels.
- [Core capabilities](docs/en/mechanics.md) lists the implemented systems with release source and test references.
- [Extend the engine](docs/en/extensions.md) shows how to register and connect a module in a minimal Rust host and how the core version range is checked.
- [Run Crucible Core](docs/en/running.md) explains the UI boundary and Linux background service setup.
- [Worked example](docs/en/examples/load-a-map.md) follows the map-loading scenario from input to assertions.
- [Development and releases](docs/en/development.md) covers OpenSpec, SkillForge and the SDLC release stages.
- [Documentation index](docs/en/README.md) links the full set of guides and reference material.

## Development process

The core uses [OpenSpec](https://github.com/Fission-AI/OpenSpec) for specifications and SkillForge for project and agent skills. Release preparation follows the [SDLC project's](https://github.com/marin-ai-tech/sdlc) practices for verifying a fixed source snapshot, independent review and owner approval. The [CI workflow](.github/workflows/ci.yml) runs formatting, lint, tests, and the dependency policy for every push to `main` and every pull request.

See the [contribution guide](CONTRIBUTING.md), [versioning policy](VERSIONING.md), and [changelog](CHANGELOG.md).

## License

Crucible Core is available under either the [MIT license](LICENSE-MIT) or the [Apache License 2.0](LICENSE-APACHE). Source files adapted from other projects carry their original notices. See [third-party notices](backend/THIRD_PARTY_NOTICES.md).
