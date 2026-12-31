# Automation and updates

## Continuous integration

Enable Actions for this repository and allow the pinned GitHub-owned checkout and artifact actions. `CI` runs on pushes, pull requests and manual dispatches. Windows jobs use `windows-2025`, Rust's MSVC toolchain from `rust-toolchain.toml`, `rust-src`, and SHA-256-pinned Go and LLVM-MinGW archives. No publishing secrets, privileged PR events or persistent checkout credentials are needed. Do not expose privileged credentials to contributions from forks.

From a Windows x64 checkout with the tools in the README on `PATH`, use PowerShell 7.4 or later:

```powershell
./scripts/ci.ps1                # Both Rust configurations, Go, automation fixtures and release build
./scripts/automation-tests.ps1 # Offline workflow fixtures only
./scripts/update-mihomo.ps1    # Read-only upstream check
```

The release fixtures use temporary files and a mock GitHub CLI. They never upload or publish. A build checks that the Cargo and Go dependency locks have not changed.

## Mihomo stable updates

The `Mihomo stable updates` workflow runs at 03:17 UTC (11:17 China Standard Time) daily or via **Actions → Run workflow** on `main`. GitHub can delay scheduled runs or disable them after 60 days of public repository inactivity. Re-enable the workflow in Actions if needed.

Only a higher numeric `vX.Y.Z` from the official stable release endpoint qualifies. The job compares the tagged commit with Go proxy metadata, resolves and verifies the module graph and checks upstream replacements. The build script derives the embedded version from `native/mihomo/go.mod`. Candidate code runs on a read-only Windows runner. A separate job on the original trusted checkout can write only the proposed branch, PR or issue through the script. It does not merge, bump the app version or release anything.

For automatic PRs, check **Settings → Actions → General → Workflow permissions → Allow GitHub Actions to create and approve pull requests**. The script only creates PRs; it never approves them. Keep Issues enabled. If PR creation is denied, use the comparison link on the tracking issue to open a PR manually. Failed checks produce an issue instead of an upgrade branch. Existing PRs (including closed ones) suppress duplicate proposals. Scheduled runs skip previously reported versions. After addressing a failure, run manually; existing branches are not overwritten. Review the exact change, checks and third-party terms before merging. A workflow-created PR may not trigger another CI run, so the candidate is checked before proposal.

## Release management

1. On `main`, bump the package version in `Cargo.toml` to a fresh numeric `X.Y.Z`, update `Cargo.lock` and the bilingual changelog, and commit them together. An unchanged version does not trigger packaging. To rehearse manually, run **Build release draft** on `main`, leaving **Create an unpublished preview draft** unchecked. A manual draft requires an unused version and tag. Do not push a release tag first.
2. The read-only builder remaps local source paths, runs CI again, checks the executable for local paths and the embedded module, and records the unsigned status. It exports the exact Git revision with Cargo and Go sources, runtime source references, license inventory and offline instructions. Checksums cover all three attachments. The Actions artifact is retained for three days and is **not private** in a public repository. Review all inputs for public distribution before initiating a build. A rehearsal produces an artifact, not a GitHub Release.
3. The hosted Windows runner starts and closes the packaged executable, rebuilds from the source ZIP with empty dependency caches and checks the Go module identities, replacements and tags again. Only then does the artifact upload run. A separate write job checks filenames, hashes, archive paths and revision identities before creating a **draft pre-release**. It verifies the draft and uploaded digests via GitHub. A version bump alone never publishes. If an upload fails, inspect the partial draft in Releases. Never publish an incomplete draft. A maintainer must resolve it before retrying.
4. Inspect `RELEASE.json` in both ZIPs, all notices and `DEPENDENCIES.json`, including `missingNoticeFiles`. File discovery is not a legal determination. Resolve every outstanding obligation, including those for runtime libraries and artwork. Confirm the required sources are present, rebuild with `BUILD-OFFLINE.md`, test the exact executable on supported Windows versions, and complete the [release gates](core-integration.md). Check SHA-256, signing status, version, target commit and bilingual notes. Do not publish if any check fails.
5. In **Releases**, edit the verified draft, retain the preview flag for development versions and click **Publish release** only after human approval. GitHub creates the tag at the draft target. **Verify published release** downloads all four public assets without credentials and compares the archives with the tag checkout. Investigate any failure immediately; the verification job cannot retract a release.

For **v0.4.0 only**, the repository owner can instead explicitly approve a verified draft by pushing a new annotated `v0.4.0` tag at the tested `main` commit. The entire message must be `Approve Velora v0.4.0 preview from run <id>` with the numeric **Build release draft** run ID. The [confirmation job](../.github/workflows/confirm-040.yml) requires the original owner push, successful Windows CI and draft run, the retained artifact, matching draft identity and all four digests. It publishes only that draft as a non-latest pre-release and explicitly calls public verification. If confirmation fails, inspect the draft and tag manually; never move the tag or retry by deleting it. The previous v0.3.0 approval is not valid for this release.

For local rehearsal use a clean checkout, `rustup component add rust-src` and a fresh, absolute output path outside the source tree:

```powershell
$out = Join-Path $env:TEMP 'Velora-rehearsal'
pwsh -NoProfile -File ./scripts/package-release.ps1 -Version 0.4.0 -OutputDirectory $out
pwsh -NoProfile -File ./scripts/check-package.ps1 -Version 0.4.0 -Directory $out
```

Replace the example version with the current package version. Neither command creates a release. The first needs network access for cold Cargo and Go caches and the pinned public suffix sources. To use an offline source cache, set `VELORA_PSL_CACHE` to a directory with the exact `public_suffix_list.dat`, `LICENSE` and `gen.go` checked by [include-source.ps1](../compliance/go/include-source.ps1). The second rebuilds without downloading dependencies. Its `-SmokeTest` option is restricted to hosted Windows runners.

## Client trust and recovery

Settings → Updates checks the 100 most recent releases from `VincentLiu1999/Velora`. Checks on launch and preview releases are off by default. No idle polling, accounts or tokens are required. The request includes the application version and uses the OS trust store. Only a newer numeric tag is eligible. The stable channel excludes GitHub pre-releases, and neither channel accepts drafts or downgrades.

Downloading and installing are separate user actions. Exact repository asset URLs, HTTPS redirect hosts, response sizes, SHA-256 digests for both the manifest and executable, the matching manifest entry and the Windows x64 PE header are checked. The executable limit is 256 MiB. A checksum is not a code signature: this relies on GitHub and the repository's publishing permissions. A compromised publisher could replace both the binary and checksums. Protect write access and review every draft.

Run from a trusted, writable directory. The updater does not request elevation. It stages beside the executable and leaves the prior version as `.velora-update-*/previous.exe`. Dismissing an update discards its staged download. If creating the replacement process fails, Velora attempts to restore the previous file. It cannot detect a crash after a successful process launch. To recover from an interrupted update or failed startup, close all instances, preserve any failed image, and move the matching backup back to the original executable path. Delete the backup only once the new version works. A forced exit during download can leave a `.part` file; it is not resumed or executed.
