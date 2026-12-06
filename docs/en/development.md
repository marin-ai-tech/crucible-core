# Development and releases

## From a requirement to evidence

Crucible used [OpenSpec](https://github.com/Fission-AI/OpenSpec) to record proposed behavior, design decisions, implementation tasks, and acceptance scenarios. Project and agent skills came from SkillForge. Integration tests and fixture-based scenarios capture concrete behavior. The [map-loading example](examples/load-a-map.md) traces one scenario through its inputs and assertions.

## Release stages

Release preparation follows the [SDLC change lifecycle](https://github.com/marin-ai-tech/sdlc/blob/master/docs/en/05-guide.md#53-lifecycle-of-a-change).

1. **Define the release.** Select the workspace version, document changes and compatibility, and identify the exact source tree.
2. **Verify.** Run formatting, lint, test, dependency policy, and source-provenance checks on the development server. Associate the evidence with that tree.
3. **Review.** Independently inspect the release contents and the verification evidence. Repeat affected checks when the tree changes.
4. **Approve and release.** The owner approves the exact tree and staged archives. The annotated tag matches the workspace version and points to the approved public commit on `main`. Only repository administrators can create release tags. Use the [release workflow](../../.github/workflows/release.yml) to publish the approved draft and attach notes from the tagged changelog.
5. **Confirm.** Fetch the published tag and download the assets on the development server. Compare the tag and tree to the approved commit and verify the assets against the approved checksum manifest. Ship any correction under a new version.

See [Versioning](../../VERSIONING.md) for tag and compatibility rules and [Changelog](../../CHANGELOG.md) for release notes.

## Prepare the release assets

From the audited public checkout on the development server, run the [Linux checks](user-guide.md#checks). Then collect the two archives and their manifest. This example assumes the reviewed version is `0.2.1`. Use the audited checkout's toolchain and lockfile.

```sh
version=0.2.1
commit="$(git rev-parse HEAD)"
test -z "$(git status --porcelain)"
bundle="$(mktemp -d)"
candidate="$(mktemp -d)"
source_archive="crucible-core-$version.tar.gz"
admin_archive="crucible-admin-$version-linux-x86_64.tar.gz"

git archive --format=tar.gz --prefix="crucible-core-$version/" \
  -o "$bundle/$source_archive" "$commit"
(cd backend && cargo build --locked --release -p crucible-admin --target-dir "$candidate/target")
install -m 0755 "$candidate/target/release/crucible-admin" "$candidate/crucible-admin"
git show "$commit:LICENSE-MIT" > "$candidate/LICENSE-MIT"
git show "$commit:LICENSE-APACHE" > "$candidate/LICENSE-APACHE"
chmod 0644 "$candidate/LICENSE-MIT" "$candidate/LICENSE-APACHE"
tar -C "$candidate" --sort=name --mtime=@0 --owner=0 --group=0 --numeric-owner \
  -cf - crucible-admin LICENSE-MIT LICENSE-APACHE | gzip -n > "$bundle/$admin_archive"
(cd "$bundle" && sha256sum "$source_archive" "$admin_archive" > SHA256SUMS)
```

The administrator binary links dynamically against the glibc of the build system, so it runs only on systems with that glibc version or later. The 0.2 binaries require glibc 2.39. If the build system changes, update the documented minimum before release. Run the administrator smoke check using the archived binary on the development server. Give the reviewer the public commit, its tree object, the exact assets and checksum manifest, and the verification results. Make the verified bundle available to the owner for approval.

## Publish the approved draft

The owner performs these steps from the standalone public repository. Set `bundle` to the reviewed directory of assets and use the exact approved public commit.

```sh
tag="v$version"
tree="$(git rev-parse "$commit^{tree}")"
manifest_sha="$(sha256sum "$bundle/SHA256SUMS" | cut -d ' ' -f 1)"
message="$(mktemp)"
printf 'Crucible Core %s\n\nReviewed-Tree: %s\nApproved-Checksums-SHA256: %s\n' \
  "$version" "$tree" "$manifest_sha" > "$message"
git tag -a "$tag" "$commit" -F "$message"
git push origin refs/heads/main:refs/heads/main
run="$(gh run list --repo marin-ai-tech/crucible-core --workflow ci.yml --commit "$commit" -L 1 \
  --json databaseId --jq '.[0].databaseId')"
gh run watch "$run" --repo marin-ai-tech/crucible-core --exit-status
git push origin "refs/tags/$tag:refs/tags/$tag"
gh release create "$tag" "$bundle/$source_archive" "$bundle/$admin_archive" "$bundle/SHA256SUMS" \
  --repo marin-ai-tech/crucible-core --verify-tag --draft --title "Crucible Core $version" --notes ""
gh workflow run release.yml --repo marin-ai-tech/crucible-core --ref main -f "tag=$tag"
```

Push the tag only after the [CI workflow](../../.github/workflows/ci.yml) passes on the pushed commit. If `run` is empty, the run has not started yet; repeat the `gh run list` command. The protected tag binds approval to the tree and the manifest digest. The publishing job checks the draft asset list and hashes against the tag before it opens the draft. Release builds and product checks run on the development server; CI repeats the formatting, lint, test and dependency policy checks on GitHub.

After the publishing job succeeds, verify the remote tag and release assets from the development server.

```sh
test "$(git ls-remote --tags origin "refs/tags/$tag^{}" | cut -f 1)" = "$commit"
download="$(mktemp -d)"
gh release download "$tag" --repo marin-ai-tech/crucible-core --dir "$download"
cmp "$bundle/SHA256SUMS" "$download/SHA256SUMS"
(cd "$download" && sha256sum -c SHA256SUMS)
```
