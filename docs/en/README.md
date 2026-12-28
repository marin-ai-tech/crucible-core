# Crucible Core documentation

## Start here

- [User guide](user-guide.md) explains how to build the workspace, run tests, read the Rust API documentation, and download and verify release assets.
- [Glossary](glossary.md) defines the terms used in the guides.

## Guides by topic

- [Architecture](architecture.md) describes the world, data, simulation loop, and state replication.
- [Simulation loop](simulation-loop.md) explains what each tick phase computes, when the host processes network work, how changes between ticks and short stalls are handled, and how rules act on what a player saw.
- [Simulation metrics](metrics.md) shows how to read loop counters and measure tick duration.
- [Administrator client](admin.md) explains the prebuilt Linux client (glibc 2.39 or later), process control, logs, historical telemetry, the round director panel, signed-plugin management, and declarative plugin panels. The workspace includes no plugin host.
- [Core capabilities](mechanics.md) lists the implemented systems and points to their source and tests.
- [Extend the engine](extensions.md) shows how to write, register, and select a small extension and a core module, and how the `core` version range is checked.
- [Run Crucible Core](running.md) explains the client boundary and shows how to run the demo host as a background service.
- [Development and releases](development.md) explains how OpenSpec and SkillForge were used and how the release follows SDLC practices.
- [Contributing](../../CONTRIBUTING.md) covers proposals, fixes, language, and attribution.

## Worked examples

- [Load a tile map](examples/load-a-map.md) traces a real integration test from prototype and map input to ECS state.

## Release reference

- [Versioning](../../VERSIONING.md)
- [Changelog](../../CHANGELOG.md)
- [CI workflow](../../.github/workflows/ci.yml) runs formatting, lint, tests, and the dependency policy for every push to `main` and every pull request.
- [Release workflow](../../.github/workflows/release.yml) publishes an approved draft release.
- [Third-party notices](../../backend/THIRD_PARTY_NOTICES.md)
