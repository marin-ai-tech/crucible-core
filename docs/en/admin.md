# Administrator client

`crucible-admin` is a local console for a Crucible host. It starts and stops a configured process, shows its combined log, and reads simulation telemetry from SQLite. The console stays available while the host is stopped. It manages the child it launched. Optionally, it manages signed plugin packages for a host that you supply and shows a declarative panel from the selected package.

## Install the console

### Download the prebuilt client

Each GitHub release includes `crucible-admin-<version>-linux-x86_64.tar.gz` and a `SHA256SUMS` manifest. The prebuilt client runs on Linux x86_64 with glibc 2.39 or later. Run `ldd --version` to check the installed glibc version. Download both files, verify the archive, then extract it into a directory of its own. The archive contains `crucible-admin`, `LICENSE-MIT`, and `LICENSE-APACHE`.

```sh
version=0.2.1
base="https://github.com/marin-ai-tech/crucible-core/releases/download/v$version"
mkdir -p "$HOME/opt/crucible-admin" && cd "$HOME/opt/crucible-admin"
curl -fLO "$base/crucible-admin-$version-linux-x86_64.tar.gz"
curl -fLO "$base/SHA256SUMS"
sha256sum --ignore-missing -c SHA256SUMS
tar -xzf "crucible-admin-$version-linux-x86_64.tar.gz"
./crucible-admin --help
```

`sha256sum` must report `OK` for the archive. If it reports `FAILED`, delete the download and do not run the binary. The [user guide](user-guide.md#verify-a-release-download) explains how to confirm that `SHA256SUMS` itself is the approved manifest.

### Build from source

On other systems, build the client from the released `backend` directory. The binary is written to `backend/target/release/crucible-admin`.

```sh
cd backend
cargo build --locked --release -p crucible-admin
```

## Open the console

Choose an executable host and its working directory. This example uses the binary built in the [extension walkthrough](extensions.md) and runs `crucible-admin` from the directory that contains it. Adjust the paths for your installation.

```sh
mkdir -p "$HOME/.local/state/crucible"
./crucible-admin \
  --server "$HOME/src/crucible-demo-host/target/release/crucible-demo-host" \
  --workdir "$HOME/src/crucible-demo-host" \
  --metrics-db "$HOME/.local/state/crucible/ticks.sqlite" \
  --log "$HOME/.local/state/crucible/host.log"
```

Open `http://127.0.0.1:9400/` and choose **Start engine**. The **Stop engine** action writes `quit` to the child and waits up to five seconds before terminating a host that is still running.

| Option | Meaning |
| --- | --- |
| `--server <executable>` | Required. The host executable to start. |
| `--workdir <dir>` | Required. The host's working directory. |
| `--metrics-db <path>` | Required. SQLite tick history. The console passes this path to the host as `CRUCIBLE_METRICS_DB`. Do not repeat it after `--`. |
| `--log <path>` | Required. File that receives the host's stdout and stderr. It must differ from `--metrics-db`. |
| `--bind <address:port>` | Numeric loopback address and port for the console. The default is `127.0.0.1:9400`. Other addresses are rejected. |
| `--plugins-config <path>` | Plugin configuration file. Use together with `--plugin-controller`. |
| `--plugin-controller <script>` | Path to `tools/plugin-preflight/admin_controller.py`. Use together with `--plugins-config`. |
| `--plugin-python <executable>` | Python interpreter for the controller. The default is `/usr/bin/python3`. |
| `-- <arguments>` | Everything after `--` is passed to the host. |

Relative paths are resolved against the directory where you start the console. The interface listens on loopback only. On a remote machine, forward its port from your workstation and open the forwarded address locally.

```sh
ssh -N -L 9400:127.0.0.1:9400 user@server
```

## Read the dashboard

- **Process and log.** See whether the child is running, its process ID, last exit status, and the most recent 64 KiB of stdout and stderr.
- **Tick history.** Each five-second window shows mean, p95, p99, maximum, and counts for executed or skipped ticks. Page back through the SQLite history to inspect earlier runs. History retains up to seven days.
- **Extensions and mechanics.** An instrumented host reports its active extension and enabled modules. The latest window lists measured ECS updates and named phase handlers with call counts, total time, and maximum time.
- **Plugins.** When plugin management is configured, the console lists each package version with its SHA-256 digest, the version selected for the next start, and the version the running host reports as loaded.

The example in the extension walkthrough reports its active extension, the counter module, and the counter system's timings. The first tick history window appears after about five seconds.

## Manage signed packages

Crucible Core includes no plugin host or loader. The console and the tools in `tools/plugin-preflight` verify packages, keep them in a package store, and record which version the host should load next. They never load native code. Loading the selected package is the job of a host that you supply, which reads the same store.

### Prerequisites

- Linux. The tools rely on `/proc/self/fd` and `flock`.
- Python 3.11 or later and OpenSSL 3.0 or later. The tools use `hashlib.file_digest` and `openssl pkeyutl -rawin` for Ed25519, and run `openssl` from the console's `PATH`.
- One service account that runs the console. The controller runs as that account.
- A private store and inbox for each plugin entry. Both directories must be owned by the service account with mode `0700`. The tools reject a store or inbox that other users can access.
- A configuration file and a trusted Ed25519 public key in PEM format, supplied by the operator. Both must be regular files owned by root or the service account and must not be writable by group or others.

### Configure the console

Start the console with these additional arguments before the host-argument separator `--`.

```sh
--plugins-config /srv/crucible/admin/plugins.json \
--plugin-controller /srv/crucible/core/tools/plugin-preflight/admin_controller.py
```

The configuration lists up to eight plugin entries. All paths must be absolute. Each entry needs its own store, separate from its inbox.

```json
{
  "format": 1,
  "plugins": [
    {
      "id": "example",
      "store": "/srv/crucible/store/example",
      "inbox": "/srv/crucible/inbox/example",
      "trusted_key": "/srv/crucible/keys/example.pem",
      "core": "0.2.1",
      "abi": 1,
      "os": "linux",
      "arch": "x86_64",
      "schema_sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "modules": ["rounds"]
    }
  ]
}
```

`core`, `abi`, `os`, `arch`, `schema_sha256`, and `modules` describe your host. Replace the illustrative values with the values published for it; a package is accepted only if it matches them. An optional `reserve_bytes` field sets the free space, in bytes, that staging and selection must leave on the store's file system. The default is 536870912 (512 MiB).

### Stage, select, and roll back

Copy signed `.tar` archives into the inbox. Archive names start with a letter or digit and use only letters, digits, `_`, `.`, and `-`. Keep at most 32 archives and 256 entries in an inbox; with more, the console reports the inbox as unavailable. The same limit of 256 entries applies to a store's `versions` directory.

1. **Stage** an archive from the inbox. The controller verifies the signature, manifest, platform, core version, schema, and module requirements, then copies the package into the store. The current selection stays in place, and the host can keep running.
2. **Stop engine** before selecting a prepared version. **Select** records the next version under the store lock. If another operator changed the selection, refresh and review the latest state.
3. **Start engine** and wait for the host to report the loaded package. Check the package identity and log before admitting clients.
4. If the new version fails, return to a stopped host and choose **Roll back** to select the exact previous package. If recovery also needs the game state, follow the host's checkpoint procedure.

### Version limit and manual pruning

The console lists at most 16 versions per plugin entry. Staging does not check this limit. If the store holds more than 16 versions, the entry shows an error instead of its inventory, and you cannot select or roll back from the console until you prune it. Crucible Core has no pruning command. To prune a store:

1. Stop the host, make sure that nobody is staging a package, and work as the service account that owns the store (its mode is `0700`).
2. Read `active` and `previous` from the store's `state.json`. Keep those two versions and any version you plan to select next.
3. Delete enough other version directories from the store's `versions` directory to leave at most 16 in total, for example `rm -rf -- /srv/crucible/store/example/versions/<identity>`.

### Store layout

A host that loads packages reads this layout. Each package identity has the form `<id>--<version>--<sha256>`, where the digest is the SHA-256 of the package archive.

| Path in the store | Contents |
| --- | --- |
| `state.json` | `{"format": 1, "id": ..., "active": <identity>, "previous": <identity or null>}`. `active` is the version selected for the next start. |
| `versions/<identity>/package.tar` | The verified archive, read-only. |
| `versions/<identity>/payload/...` | The signed payload files extracted from the archive, read-only. |
| `.install.lock` | Lock file. Selection holds an exclusive `flock` on it and reports that the store is busy while another process holds a lock. |

The controller verifies a version again before it selects it. Your host should verify the package it loads.

### Package format

The package format is a draft (format 1) and does not define a stable plugin ABI. A package is an uncompressed tar archive of regular files with no extended headers, links, or directory entries. It contains:

- `manifest.json`: UTF-8 JSON with exactly the fields `format`, `id`, `version`, `abi`, `core_min`, `core_max_exclusive`, `os`, `arch`, `schema_sha256`, `modules`, `native_library`, and `files`.
- `manifest.ed25519`: the 64-byte raw Ed25519 signature of the exact bytes of `manifest.json`.
- The payload files under `payload/`. Each one is listed in `files` with its `path`, `size`, and lowercase hex `sha256`. The archive must not contain other files.

A package is accepted when `core_min` is less than or equal to the configured `core` and `core` is less than `core_max_exclusive`. `abi`, `os`, `arch`, and `schema_sha256` must equal the configured values, and every name in the package's `modules` must appear in the configured `modules`. `native_library` must name a listed `.so` file. Versions must be stable `major.minor.patch` values. Limits: 512 MiB per archive, 256 MiB of payload, 64 MiB per file, and 10,000 archive members.

A valid signature shows only that the holder of the trusted key signed the manifest. Native code in a package runs with the host's privileges once a host loads it.

## Declare a plugin panel

An optional signed payload file `payload/admin/panel.json` declares the panel. List it in the manifest's `files` like any other payload file. The console renders its labels and values as text.

```json
{
  "schema": "admin.panel.v1",
  "title": "Example simulation",
  "description": "Package details and live host state",
  "fields": [
    {"label": "Supported preset", "source": "literal", "value": "Example"},
    {"label": "Version", "source": "package.version"},
    {"label": "Round phase", "source": "host.round_phase"}
  ]
}
```

Other supported sources are `package.sha256`, `host.round_number`, and `host.player_count`. A `literal` field requires `value`; other fields must not have one. The descriptor is limited to 8 KiB, a 96-character title, a 240-character description, and eight fields with labels of up to 60 characters and literal values of up to 128 characters. All text must be printable. The console shows a message instead of the panel when the schema is unsupported or the descriptor is invalid. Packages with no panel remain visible in the package inventory.

Until the running host reports a loaded package, the console shows the panel of the selected version, and `host.*` fields have no value.

## Report the loaded package

When plugin management is configured, the console sets `CRUCIBLE_PLUGIN_STATUS_FILE` for each process it starts. The path points into a private temporary directory that the console removes when the process exits. After the host verifies and loads a package, it can atomically replace that file with a JSON object of up to 4 KiB.

```json
{
  "identity": "example--1.0.0--0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "round_phase": "Active",
  "round_number": 1,
  "player_count": 2
}
```

Use the actual store identity for the loaded package. Only `identity` is required. `round_phase` is text of up to 32 bytes with no control characters, and the two counts are non-negative integers. The console ignores a file that has other fields. A Rust host can write the file with `crucible_admin::plugins::Loaded::publish`.

The console resolves live fields when the running process reports the identity of a verified version in the store. After the child stops, the console continues to show the selection for the next start.

## Connect a host to telemetry

The client passes `CRUCIBLE_METRICS_DB` to the managed process. A host can read that path, initialize `crucible_admin::collector::Collector` with its metadata and the current `GameLoop::metrics()`, and attach its observations to the tick and work observer hooks. Call `Collector::poll` after each clock-driven iteration to enqueue complete windows and `Collector::finish` on orderly shutdown.

Each host should use its own database and log paths. The SQLite writer runs separately from the simulation. The client reads the same database while the host is running or stopped. [Metrics API](metrics.md) · [Collector source](../../backend/apps/admin/src/collector.rs)
