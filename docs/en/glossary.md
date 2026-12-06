# Glossary

| Term | Meaning |
| --- | --- |
| ECS | Entity-component-system architecture. An entity identifies an object, components hold data, and systems process that data. |
| Prototype | A typed named data definition that can provide defaults and inherit from another prototype. |
| Grid | A map entity that stores tiles at integer coordinates and has its own transform. |
| Tick | One fixed step of the simulation. |
| Replication | Projection of world state and events into per-player data for a transport layer. |
| Core module | A reusable mechanic compiled into the host, such as a system, component, or prototype kind. |
| Extension | Rust code that a host selects at startup to choose modules, register its own behavior, and provide content. Its `extension.toml` manifest declares the supported core version range. |
| Plugin package | A signed tar archive with a manifest and payload files, managed by the administrator client for a host that can load it. |
| Package store | A private directory that holds verified package versions and the selection for the next host start. |
| Package identity | The name of a stored version, `<id>--<version>--<sha256>`, where the digest is the SHA-256 of the package archive. |
| Plugin panel | A declarative descriptor in a package that the administrator client renders as labeled text. |
| Source provenance | The upstream project, revision, path, and licensing record for adapted code. |
| Release tree | The exact set of versioned files inspected, tested, and approved for publication. |
