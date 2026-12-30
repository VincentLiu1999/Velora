# In-process core decision

Status: interface implemented, library not linked. This is not a v0.3.0 release approval.

## Process and data boundary

Velora must own one in-process library session. Do not ship, extract or launch a separate core executable, install a service, discover a system binary or attach to another instance. A single download containing a child executable does not meet this requirement. Identify the component and version in the build inventory and keep it inspectable by Windows and device administrators.

The library shares Velora's permissions, memory and failure domain. The interface is not a sandbox. A fatal native fault can terminate the whole application; only a recoverable return can be reported to a still-running UI. A Rust panic boundary does not contain a foreign exception, process abort or hung library. Before enabling a backend, require bounded initialization and cancellation, safe repeated initialization, a documented shutdown guarantee and a review of process-global runtime state.

For v0.3.0, allow only a fixed validation configuration. Do not accept user profiles, environment overrides, shell hooks, credentials, subscription URLs, node selections or network logs. Do not enable traffic listeners, controller endpoints, downloads, DNS interception, TUN, proxy changes or automatic startup. Preferences remain separate. Any required scratch space must be user-local, documented and reclaimed. No component may communicate completion by fabricating measurements.

## Lifecycle contract

- `Controller::new(None, ...)` is the only application wiring today. It publishes no sample transitions and the Settings panel offers no action. There is no build flag to enable a real library yet.
- An approved `EmbeddedCore` starts stopped. Only an explicit Start creates a session. Readiness comes from the backend, not thread creation. Only one worker may own the core; there is no idle polling.
- Stop also cancels startup. A late or repeated readiness notification cannot turn a stopping session into a running one. A clean return without a stop request is an unexpected exit. Return only after cleanup; the controller joins the worker on exit and before reuse.
- Report only typed failures. A confirmed policy denial disables Start for the session. Do not infer a specific policy from generic access denial. Stop testing, report the failure and require administrative clarification before any further execution. Never retry automatically.

## Licensing and distribution review

| Component | Version reviewed | Terms and decision |
| --- | --- | --- |
| [Mihomo](https://github.com/MetaCubeX/mihomo/tree/v1.19.36) | v1.19.36, review candidate only | [GNU GPL v3](https://github.com/MetaCubeX/mihomo/blob/v1.19.36/LICENSE). Treat the linked result as a combined work, not an aggregate. Do not distribute until the owner approves compatible terms for the whole work. |
| [Slint](https://crates.io/crates/slint/1.19.1) and [slint-build](https://crates.io/crates/slint-build/1.19.1) | 1.19.1 | GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0. Review the GPL option for the combined distribution, including generated code and runtime dependencies. |
| [sys-locale](https://crates.io/crates/sys-locale/0.3.2) | 0.3.2 | MIT OR Apache-2.0. Preserve the copyright and permission notice if using MIT. |
| Velora | 0.2.0 development tree | No project distribution license selected here. A private repository is not permission to relicense it. |

Prior to packaging, pin the exact upstream source revision, toolchain and dependencies. Review the actual linked dependency graph, artwork and runtime licenses; retain copyright, license, modification and warranty notices. Include the GPL text. For a downloadable GPL build, plan equivalent access for recipients to the exact complete Corresponding Source, including the client, adapter, modifications, build and installation scripts and required dependency sources, at no extra charge. Supply installation information if required. An upstream tag alone does not satisfy this review. No core artifact or third-party source is included in this change.

## Evidence required before release

`cargo test --locked --release --test core` exercises the Rust contract with offline fixtures. It neither loads Mihomo nor verifies network behavior. The preview tests check status text across locale changes. These checks are necessary but not sufficient.

On an approved Windows x64 system, record the tested revision and library identity. Compare Windows user proxy, PAC and WinHTTP settings before and after without retaining private values. Confirm no core process, service, network listener or download at startup or during validation. Check cancellation, repeated start/stop, invalid configuration, recoverable failure, exit during startup and exit while running. Verify readiness independently, responsiveness, resource cleanup and the absence of automatic retries. Record a fatal host failure separately from a recoverable session exit.

The initial standalone evaluation returned access denied at process creation. The cause was not established. Execution stopped without retry. No in-process runtime or real-core acceptance result is claimed.
