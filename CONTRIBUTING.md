# Contributing

Describe the intended behavior and include a small reproduction or scenario. For changes to a public API, include the affected APIs, compatibility impact, and migration guidance. The [development guide](docs/en/development.md) explains how those decisions fit into the OpenSpec workflow.

Keep comments, documentation, diagnostics, and test fixtures in English. Preserve the exact copyright and license notices in adapted files. Provide the upstream path and revision for any new adaptation. See the [third-party notices](backend/THIRD_PARTY_NOTICES.md) for examples.

The maintainers run the [Linux checks](docs/en/user-guide.md#checks) on the development server and attach the results to the reviewed commit. The [CI workflow](.github/workflows/ci.yml) runs the same checks for every push to `main` and every pull request. CI covers the Rust workspace only. For changes to the Python tools in `tools/plugin-preflight`, describe how you tested them with Python 3.11 or later and OpenSSL 3.0 or later on Linux. The [versioning policy](VERSIONING.md) explains when an API change needs a new version.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Crucible Core by you, as defined in the Apache-2.0 license, shall be dual licensed under the [MIT license](LICENSE-MIT) and the [Apache License 2.0](LICENSE-APACHE), without any additional terms or conditions.
