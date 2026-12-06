# User guide

## Requirements

The source release is verified on Linux with Rust 1.100.0. Install a C compiler and linker, and use Rustup to select the toolchain in `backend/rust-toolchain.toml`. Run Cargo commands from the workspace directory.

```sh
cd backend
cargo build --workspace --locked
```

## Checks

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked --no-fail-fast
cargo deny check
```

Install [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) to run the last command. It checks the dependency policies in `backend/deny.toml`. The test suite includes self-contained fixtures and recorded physics trajectories. The [CI workflow](../../.github/workflows/ci.yml) runs the same four commands for every push to `main` and every pull request. It does not run the Python plugin tools in `tools/plugin-preflight`.

## API documentation

```sh
cargo doc --workspace --no-deps --locked
```

Open `target/doc/crucible_ecs/index.html` under the workspace directory to start with entity and component APIs. The [architecture guide](architecture.md) lists the other crates and their responsibilities. The [map-loading example](examples/load-a-map.md) shows how the libraries work together.

Use the [extension walkthrough](extensions.md) to attach a module and run a headless host. The [running guide](running.md) explains where the UI lives and how to keep the host running as a service.

## Release downloads

Each [GitHub release](https://github.com/marin-ai-tech/crucible-core/releases) has three assets:

| Asset | Contents |
| --- | --- |
| `crucible-core-<version>.tar.gz` | The source tree in a `crucible-core-<version>` directory. |
| `crucible-admin-<version>-linux-x86_64.tar.gz` | The prebuilt [administrator client](admin.md) for Linux x86_64 with glibc 2.39 or later, with the license files. |
| `SHA256SUMS` | SHA-256 checksums of the two archives. |

### Verify a release download

Download the archives you need and `SHA256SUMS` into one directory, then check them before you extract anything.

```sh
version=0.2.1
base="https://github.com/marin-ai-tech/crucible-core/releases/download/v$version"
curl -fLO "$base/crucible-core-$version.tar.gz"
curl -fLO "$base/crucible-admin-$version-linux-x86_64.tar.gz"
curl -fLO "$base/SHA256SUMS"
sha256sum -c SHA256SUMS
```

Each archive must report `OK`. Add `--ignore-missing` when you downloaded only one archive. The annotated release tag records the SHA-256 of the approved `SHA256SUMS` file. To confirm that your manifest is the approved one, compare the two values from a clone of the repository.

```sh
git fetch origin "refs/tags/v$version:refs/tags/v$version"
git cat-file tag "v$version" | sed -n 's/^Approved-Checksums-SHA256: //p'
sha256sum SHA256SUMS
```
