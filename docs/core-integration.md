# In-process core decision

Scope: v0.3.0 offline validation preview. This design record is not release approval.

## Process and data boundary

Velora must own one in-process library session. Do not ship, extract or launch a separate core executable, install a service, discover a system binary or attach to another instance. A single download containing a child executable does not meet this requirement. Identify the component and version in the build inventory and keep it inspectable by Windows and device administrators.

The library shares Velora's permissions, memory and failure domain. The interface is not a sandbox. A fatal native fault can terminate the whole application; only a recoverable return can be reported to a still-running UI. A Rust panic boundary does not contain a foreign exception, process abort or hung library. Before enabling a backend, require bounded initialization and cancellation, safe repeated initialization, a documented shutdown guarantee and a review of process-global runtime state.

For v0.3.0, allow only a fixed validation configuration. Do not accept user profiles, environment overrides, shell hooks, credentials, subscription URLs, node selections or network logs. Do not enable traffic listeners, controller endpoints, downloads, DNS interception, TUN, Windows proxy changes or Windows sign-in startup. Preferences remain separate. Any required scratch space must be user-local, documented and reclaimed. No component may communicate completion by fabricating measurements.

## Lifecycle contract

- The default `mihomo` feature connects Settings to the library. `--no-default-features` omits Go and passes `None` to the controller; Settings then offers no action. Neither build searches for another core.
- The controller starts stopped. After reading preferences, the application issues one Start request if `auto_start_core` is enabled. Changing this option affects the next launch, not the active session. Manual Start and Stop remain available. Readiness comes from the backend, not thread creation. Only one worker may own the core; there is no idle polling.
- Both `auto_start_core` and `auto_system_proxy` default to true when absent. An explicitly malformed value disables the corresponding option. The latter is a preference, not a Windows status indicator: this reject-only session has no usable proxy listener. Do not apply it to Windows without a verified forwarding endpoint, user control and restoration of prior settings.
- Stop also cancels startup. A late or repeated readiness notification cannot turn a stopping session into a running one. A clean return without a stop request is an unexpected exit. Return only after cleanup; the controller joins the worker on exit and before reuse.
- Report only typed failures. A confirmed policy denial disables Start for the session. Do not infer a specific policy from generic access denial. Stop testing, report the failure and require administrative clarification before any further execution. Never retry automatically.

The application update client is independent of the core. Only a manual check or an explicitly enabled launch check contacts GitHub for metadata. Downloading a release requires a separate action. A core update is shipped as a new application build, never as a runtime replacement of the linked library. See [automation](automation.md).

## Static adapter

Cargo compiles `native/mihomo` as a Windows amd64 Go `c-archive` in its output directory. Use Go 1.26.12 and LLVM-MinGW 20261215 UCRT x64 with Rust 1.101.0 MSVC. The project selects Rust's bundled COFF linker because `link.exe` rejects the Go object's unwind table (LNK1223). Do not strip the table. The Go module and checksum files pin the graph, including upstream's protobuf replacement. Use `go -C native/mihomo mod tidy` only when maintaining the graph. Build-time module access is separate from runtime behavior.

The two session calls accept no configuration, addresses, paths or callbacks. Both workers share one static Go runtime initializer. The first Start request or local catalog read initializes it; a read does not start a Mihomo session. The adapter parses a constant profile with `executor.ParseWithBytes`, checks the resulting settings, keeps only the REJECT adapter and applies the configuration without recreating traffic ports. It checks Mihomo's tunnel status and evaluates the installed rule against empty metadata before returning success. No packets are submitted. Neither the CLI entry point, filesystem initialization nor the external controller is used.

Startup is synchronous on the worker. Cancellation is checked around the native call; it cannot preempt Go initialization or a stuck foreign function. A stop received during initialization suppresses late readiness. There is no independent server loop to monitor: the worker sleeps on the stop channel, and checks for unexpected suspension at teardown. Shutdown suspends the tunnel, calls the executor's cleanup and detaches the in-memory tunnel, rules, proxies and sniffer. A successful stop means session teardown, **not** unloading the library. Go runtime threads and process-global package state (including Mihomo's statistics ticker) persist until process exit. Upstream package initialization can inspect host defaults such as the home directory; they are not sources for the validation profile.

## Local catalog (development builds)

The default build also exports a separate reader, `VeloraProfile`. It consumes a bounded local buffer and returns only a JSON array of names and types or a numeric failure. It never feeds the document to the executor, registers a provider, resolves a host, interprets rules or changes the lifecycle of a session. The UI-only build does not load or modify the saved catalog. No subscription URL input is supported.

Use a regular local file, not a network share, link, cloud placeholder or device. The Windows picker asks the shell not to add the selection to Recent Documents; this is not a guarantee against shell history. Use a trusted file. Parsing is in-process, off the UI thread, with a 1 MiB input limit. The reader accepts one UTF-8 YAML document, rejects directives, duplicate or non-string mapping keys, aliases and merges, and checks depth (32) and syntax tree size (65,536 nodes) after decoding. It requires 1–512 inline `proxies`, each with a unique trimmed name (case-sensitive, 1–128 code points), a [recognized type](../native/mihomo/profile.go), a host and a decimal port (1–65535). This structural check is not full Mihomo validation. Remote providers alone, base64 lists and share links are not supported. Other settings are ignored, including authentication fields.

Compare only the projected fields: a different server behind the same name and type appears unchanged. The candidate stays in memory until canceled, saved or closed. Applying a different list replaces the current catalog and saves one previous snapshot, including its selection. Selecting a node does not consume the rollback point. Restoring consumes it; clearing replaces both with an empty state. These are not secure-erasure operations. Names are untrusted display text and can themselves contain personal information.

The default build protects the snapshots together with current-user Windows DPAPI under `%LOCALAPPDATA%\Velora\catalog-v1.dat`. This does not protect against other processes running as the same user. No raw YAML, source path or separate server or credential fields are written to the catalog or diagnostics. A failed read, parse or save does not replace the active catalog. If the saved file cannot be opened or decrypted, imports are disabled. Close all instances and move the file aside in a private location before retrying. Use one instance when editing; simultaneous edits are not coordinated.

## Licensing and distribution review

| Component | Version reviewed | Terms and decision |
| --- | --- | --- |
| [Mihomo](https://github.com/MetaCubeX/mihomo/tree/d3dadabf36a8bc9b957f3b023e2b41d47cc17cd0) | v1.19.36, d3dadabf36a8bc9b957f3b023e2b41d47cc17cd0 | [GNU GPL v3](https://github.com/MetaCubeX/mihomo/blob/v1.19.36/LICENSE). Treat the linked result as a combined work, not an aggregate. |
| [Go runtime](https://go.dev/LICENSE) | 1.26.12 | BSD-style terms; include the license, copyright and disclaimer. Audit linked runtime support and transitive modules separately. |
| [Slint](https://crates.io/crates/slint/1.19.1) and [slint-build](https://crates.io/crates/slint-build/1.19.1) | 1.19.1 | Select GPL-3.0-only from the available alternatives. Check generated code and runtime dependencies separately. |
| [sys-locale](https://crates.io/crates/sys-locale/0.3.2) | 0.3.2 | Select MIT from MIT OR Apache-2.0. Retain the copyright and permission notice. |
| Velora | Current source tree | [GPL-3.0-only](../LICENSE), including the Rust client and Go adapter. This decision does not relicense dependencies. |

The [third-party notices](../THIRD_PARTY_NOTICES.md) link to the Windows graph, upstream supplements and Go review. The source export includes the prepared Go vendor tree and retains only resolution metadata, notices and empty discovery markers for inactive Cargo packages. Compare the actual linked graph against the pinned sources and toolchains. Review artwork, generated code and runtime licenses; retain copyright, license, modification and warranty notices. Include the GPL text. Block publication if any terms remain unresolved.

For downloads under GPL section 6(d), provide equivalent access at no extra charge to the complete Corresponding Source of the exact executable. Include the client, adapter, modifications, build and installation scripts and required dependency sources. Publish clear source access instructions next to the binary, test them without maintainer credentials and keep the source available as required. Supply installation information if applicable. Neither an upstream tag nor a repository archive missing required sources is sufficient.

## Evidence required before release

Run `./scripts/ci.ps1` in PowerShell 7.4 or later. `cargo test --locked --release --test core` exercises the Rust contract with offline fixtures. `--test mihomo` exercises the linked library through the controller. Go tests use the same isolation, vendor preparation and build tags as Cargo to check parser rejection, exclusive ownership, installed state, unexpected suspension and cleanup directly. The preview tests check status text across locale changes. These checks are necessary but not sufficient.

On an approved Windows x64 system, record the tested revision and library identity. Compare Windows user proxy, PAC and WinHTTP settings before and after without retaining private values. Confirm no core process, service, network listener or download at startup or during validation. Check cancellation, repeated start/stop, invalid configuration, recoverable failure, exit during startup and exit while running. Verify readiness independently, responsiveness, resource cleanup and the absence of automatic retries. Record a fatal host failure separately from a recoverable session exit.

The earlier standalone evaluation returned access denied at process creation. The cause was not established. Do not retry that executable or infer a policy decision from this result.

### Development evidence before startup preferences (58c2875, 2026-12-30)

On Windows 11 x64 (build 26200), the locked release executable reported Go 1.26.12 and Mihomo v1.19.36 via `go version -m`. No separate core DLL appeared in the PE imports. The Rust integration test completed five start/stop cycles, immediate cancellation and drop while running. User proxy, PAC and WinHTTP snapshots matched before and after that test. The Go test completed ten cycles and checked malformed and non-offline input, a second owner, forced tunnel suspension and removal of the session graph.

In Settings the application started stopped and remained responsive while running. A running-state sample showed no TCP or UDP endpoints, child processes or services associated with the application PID. Switching language and theme preserved the running state. Tab, Enter and Space reached, stopped and restarted the core. Closing while running ended the application; reopening preserved preferences but did not restart Mihomo. This is a point-in-time check, not a continuous network trace, Windows 10 validation, a hard startup timeout guarantee or permission to redistribute.
