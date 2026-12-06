# Administrator client

`crucible-admin` is a local console for a Crucible host. It starts and stops a configured process, shows its combined log, and reads simulation telemetry from SQLite. The console stays available while the host is stopped. It manages the child it launched.

## Build and open the console

The Linux x86_64 release includes a prebuilt administrator client. Verify the file against `SHA256SUMS` before extracting it. For other build environments, build the client from the released `backend` directory.

```sh
cargo build --locked --release -p crucible-admin
```

Choose an executable host and its working directory. This example uses the binary built in the [extension walkthrough](extensions.md). Adjust the paths for your installation.

```sh
mkdir -p "$HOME/.local/state/crucible"
./target/release/crucible-admin \
  --server "$HOME/src/crucible-demo-host/target/release/crucible-demo-host" \
  --workdir "$HOME/src/crucible-demo-host" \
  --metrics-db "$HOME/.local/state/crucible/ticks.sqlite" \
  --log "$HOME/.local/state/crucible/host.log"
```

Open `http://127.0.0.1:9400/` and choose **Start engine**. Pass optional host arguments after `--` when launching the client. The **Stop engine** action writes `quit` to the child and waits up to five seconds before terminating a host that is still running.

The interface listens on loopback. On a remote machine, forward its port from your workstation and open the forwarded address locally.

```sh
ssh -N -L 9400:127.0.0.1:9400 user@server
```

## Read the dashboard

- **Process and log.** See whether the child is running, its process ID, last exit status, and the most recent 64 KiB of stdout and stderr.
- **Tick history.** Each five-second window shows mean, p95, p99, maximum, and counts for executed or skipped ticks. Page back through the SQLite history to inspect earlier runs. History retains up to seven days.
- **Extensions and mechanics.** An instrumented host reports its active extension and enabled modules. The latest window lists measured ECS updates and named phase handlers with call counts, total time, and maximum time.
- **Plugins.** When configured for a compatible host, the console shows package versions, SHA-256 digests, the version selected for the next start and the loaded version confirmed by the process.

The example in the extension walkthrough reports its active extension, the counter module, and the counter system's timings. The first tick history window appears after about five seconds.

## Manage signed packages

Package management uses the Linux installer tools included in the source archive under `tools/plugin-preflight`. Make Python 3.11 or later and OpenSSL 3.0 or later available to the service account; the tools use `hashlib.file_digest` and `openssl pkeyutl -rawin` for Ed25519. Core 0.2.0 ships no plugin host: the console manages the package store for a host you supply that reads the same store. Start the console with the following additional arguments before the host-argument separator `--`.

```sh
--plugins-config /srv/crucible/admin/plugins.json \
--plugin-controller /srv/crucible/core/tools/plugin-preflight/admin_controller.py
```

`--plugin-python` selects the absolute path to the Python interpreter when it differs from `/usr/bin/python3`. Each plugin entry uses a private store owned by the service account. Create the store and the inbox with mode `0700`; the controller rejects an inbox that other users can access. The configuration file and trusted key must be owned by root or the service account and must not be writable by group or others. Populate the inbox with signed archives and use a trusted public key supplied by the operator. Each plugin entry keeps at most 16 versions. The console has no pruning command in 0.2.0; with the host stopped, remove versions that are neither the selected nor the previous (rollback) version from the store's `versions` directory before staging more.

```json
{
  "format": 1,
  "plugins": [
    {
      "id": "example",
      "store": "/srv/crucible/store/example",
      "inbox": "/srv/crucible/inbox/example",
      "trusted_key": "/srv/crucible/keys/example.pem",
      "core": "0.2.0",
      "abi": 1,
      "os": "linux",
      "arch": "x86_64",
      "schema_sha256": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
      "modules": ["rounds"]
    }
  ]
}
```

Replace the illustrative compatibility fields with the values published for your host. The host must use the same package store. Treat this as an operator configuration and connect to the loopback console through the SSH tunnel described above.

1. **Stage** a signed archive from the inbox. The installer verifies the signature, manifest, platform, core version, schema, and module requirements. The current selection stays in place while the host keeps running.
2. **Stop engine** before selecting a prepared version. **Select** records the next version under the store lock. If another operator changed the selection, refresh and review the latest state.
3. **Start engine** and wait for the host to report the loaded package. Check the package identity and log before admitting clients.
4. If the new version fails, return to a stopped host and choose **Roll back** to select the exact previous package. If recovery also needs the game state, follow the host's checkpoint procedure.

## Declare a plugin panel

An optional signed payload file `payload/admin/panel.json` declares the panel. The console renders its labels and values as text.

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

Other supported sources are `package.sha256`, `host.round_number`, and `host.player_count`. Include the descriptor's size and SHA-256 in the signed manifest. Plugins with no supported panel remain visible in the package inventory.

The console supplies `CRUCIBLE_PLUGIN_STATUS_FILE` to each managed process. A host can atomically replace that file with a bounded JSON object after it verifies and loads a package.

```json
{
  "identity": "example--0.2.0--0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
  "round_phase": "Active",
  "round_number": 1,
  "player_count": 2
}
```

Use the actual store identity for the loaded package. Only `identity` is required. The console resolves live fields when the running process reports a matching verified identity. After the child stops, the console continues to show the selection for the next start.

## Connect a host to telemetry

The client passes `CRUCIBLE_METRICS_DB` to the managed process. A host can read that path, initialize `crucible_admin::collector::Collector` with its metadata and the current `GameLoop::metrics()`, and attach its observations to the tick and work observer hooks. Call `Collector::poll` after each clock-driven iteration to enqueue complete windows and `Collector::finish` on orderly shutdown.

Each host should use its own database and log paths. The SQLite writer runs separately from the simulation. The client reads the same database while the host is running or stopped. [Metrics API](metrics.md) · [Collector source](../../backend/apps/admin/src/collector.rs)
