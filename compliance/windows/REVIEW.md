# Windows x64 dependency and artwork review

Scope: Velora 0.4.0, `x86_64-pc-windows-msvc`, Rust 1.101.0, 2026-12-31.
This is a release engineering record, not a legal opinion. It covers the Rust
dependency graph, artwork and Windows build support. Go module review is separate.
Distribute the license and source attachments alongside the executable.

## Rust dependency decisions

The catalog now directly uses the existing `windows-sys` 0.61.2 runtime pin
under MIT for the system file picker, local file checks and user DPAPI.
Windows supplies these APIs. No new crate pins or artwork were added.

Development tray integration uses the same MIT `windows-sys` pin in both
builds for shell notifications, window messages, menus and GDI icon handles.
The OS supplies the libraries. The icon reuses Velora's own SVG. Enabling
Slint's `unstable-winit-030` accessor for window focus adds an edge to the
existing GPL-3.0-only `i-slint-backend-winit` 1.19.1, not a new package.

[graph.json](graph.json) records all 556 locked crates.io package identities,
their original archive SHA-256, declared expression, chosen terms and scope.
The app itself is GPL-3.0-only and is not counted. The union of the default
and `--no-default-features` Cargo trees is:

| Scope | Packages | Meaning |
| --- | ---: | --- |
| `runtime` | 206 | Reachable on normal edges with proc macros excluded |
| `build` | 63 | Additional packages on normal/build edges, including proc macros |
| `test` | 0 | Additional packages on development edges |
| `metadata` | 287 | Inactive on these Windows graphs; no upstream implementation shipped |

This is dependency reachability, not a claim that every function or module
survives optimization. `filter-vendor.ps1` compares these trees before and
after projection. It refuses changed versions, archive digests, declarations
or target scopes. Re-review before updating the inventory, not after release.

For the 269 active packages the choices are MIT (219), Unicode-3.0 (25),
GPL-3.0-only (10), Apache-2.0 (6), BSD-2-Clause (1), BSD-3-Clause (2),
Boost Software License 1.0 (2), Zlib (2), Apache-2.0 **and** MIT for `dpi`,
and MIT **and** Unicode-3.0 for `unicode-ident`. Legacy `/` alternatives
are treated as OR. The Slint GPL option is used, not either proprietary
alternative. These choices allow a GPLv3 distribution with the associated
conditions; they do not replace file-specific or upstream grants.

Keep `DEPENDENCIES.json`, `rust/`, the supplemental notices in
`compliance/rust/` and this directory in the license attachment. Preserve
source copyright, modification, permission, non-endorsement, disclaimer,
patent and NOTICE text, including when an upstream license has no copyright
line of its own. Of the 53 supplemental pin records, 10 are runtime, one
is build-only and 42 are metadata-only. A metadata record's terms identify
the original package, not a permission to redistribute excluded SDK material.

## Rebuild scope and omissions

The corresponding source is a **Windows rebuild tree**, not a cross-platform
crate mirror. Inactive packages retain normalized manifests, notice files
and zero-byte library markers where Cargo may infer a target. This avoids
redistributing inactive implementations such as Apple SDK-derived bindings,
unrelated `.dll` tests, non-target import libraries and platform fonts.
`COPYING.LIB` in Wayland metadata is an LGPL text, not an object library.

The packaging projection also omits 155 files from active crates: the
non-Windows Inter fallback in `i-slint-common` (used only on wasm/QNX), the
CLion logo in `base64`, Tuffy and other test/example `.ttf`, `.png`, `.der`,
`.pem`, `.gz` and `.bin` data, and `ureq`'s transport test certificate and
key. These are not required by the Windows build or Velora tests. The DER
algorithm identifiers compiled into `rustls-pki-types` remain. Cargo-generated
per-file inventories reflect these omissions and markers; upstream package
checksums and the project lockfile are unchanged. No active crate source code
is rewritten. Use the pinned upstream crates to run their own fixture suites.

## Artwork, data and file-specific notices

* Velora's 11 SVGs in `assets/` entered this project in `8de8546` and
  `354327c`. They contain vector geometry, gradients and local references,
  with no external resource links or separate license headers. They are
  treated as project artwork under the repository license. System fonts are
  not packaged. This finding relies on repository provenance, not an
  independent chain-of-title determination.
* Slint compiler widget artwork is included with the build sources. Retain
  the original artwork, credits below and the corresponding legal codes. See
  [Slint's pinned REUSE declarations](https://github.com/slint-ui/slint/blob/5d235f5fbf237c74d18c1c6af4dd1821fe46acd0/REUSE.toml).
  The two `common/MadeWithSlint-*` SVGs are © SixtyFPS GmbH, [CC BY-ND
  4.0](https://creativecommons.org/licenses/by-nd/4.0/), unchanged.
  The 19 [Fluent icons](https://github.com/microsoft/fluentui-system-icons/blob/acc9fdaa5aa29883ff9acf9b5c944c18d2eb7331/LICENSE)
  are © 2020 Microsoft Corporation ([MIT](Fluent-MIT.txt)). The 43 SVGs
  under `material/`, `cupertino/` and `qt/` are credited to [Material
  Icons](https://github.com/material-icons/material-icons/blob/master/LICENSE)
  (Apache-2.0). The 13 [Cosmic Icons](https://github.com/pop-os/cosmic-icons)
  by System76 retain [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).
  Velora does not modify these vendored assets. The license ZIP includes
  `rust/i-slint-compiler-1.19.1/LICENSES/` and `rust-toolchain/CC-BY-SA-4.0.txt`.
* `keyboard-types` and `winit` documentation illustrations are John Nunley's
  modifications of [ANSI US QWERTY (Windows)](https://commons.wikimedia.org/wiki/File:ANSI_US_QWERTY_(Windows).svg)
  by Tomiĉo, CC BY-SA 4.0. Preserve the upstream `ATTRIBUTION.md` files.
  The `crossbeam-channel` example `matching.rs` is based on Stefan Nilsson's
  `matching.go` under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/);
  its credits and `LICENSE-THIRD-PARTY` remain. These are independent
  documentation/example works in the archive, not application UI assets.
* This software is based in part on the work of the Independent JPEG Group.
  `image` 0.25.10 includes a Rust translation of the forward DCT from
  `jfdctint.c` in [IJG 9a](https://www.ijg.org/files/jpegsrc.v9a.tar.gz),
  not the entire C library. Velora does not change that translation.
  Retain the [original IJG README](IJG-9a-README.txt) and its terms.
* [Source notices](SOURCE-NOTICES.txt) preserve NeuQuant (`color_quant`),
  Google entities (`pulldown-cmark`), CORE-MATH, Sun and FreeBSD math terms
  (`libm`), and the [fastblur](https://github.com/fschutt/fastblur/blob/3c3b9db112ad463a8d401fbca4b4f896feb8d5e1/LICENSE-MIT)
  and [gaussianiir](https://imagescript.dev/media/THIRD_PARTY_NOTICES.md#gaussianiir)
  credits for `resvg` filters. Preserve `dpi/LICENSE-LIBM-MIT`, `cfg_aliases/NOTICES.md`,
  `muda`'s MIT and Apache texts and source headers, `tracing-core/src/spin/LICENSE`,
  and the Unicode notices for the ICU data and Unicode-derived tables.

## Build and system libraries

* Keep the Rust distribution's `COPYRIGHT-library.html` and `rust-toolchain/`
  legal texts with its library source references. Use the installed matching
  Rust compiler and Windows SDK to rebuild; these tools are not themselves
  shipped. For the cgo compiler and possible support code, retain the
  [LLVM license and exceptions](LLVM-LICENSE.txt) and [MinGW-w64 runtime
  notices](MinGW-w64-runtime.txt) from LLVM-MinGW UCRT x64 20261215.
  These are conservative notices, not evidence that all listed routines
  were linked. No MinGW compiler, MSVC SDK or redistributable installer is
  included in the release.
* The Cargo source tree retains one Windows import archive:
  `windows_x86_64_msvc-0.52.6/lib/windows.0.52.0.lib`, SHA-256
  `24d8cbc445955b0d48041948a3c71ce2cddb948c089b25ec7106fadd9f3efde0`.
  [Microsoft's upstream crate](https://github.com/microsoft/windows-rs/tree/db06b51c2ebb743efb544d40e3064efa49f28d38/crates/targets/x86_64_msvc)
  supplies import records for Windows DLLs; retain its MIT notice. This is
  not a bundled copy of the Windows libraries. The Windows x64 rehearsal
  executable imports platform APIs, Universal CRT and `VCRUNTIME140.dll`;
  these must be supplied by the host. Recheck the final import list and
  review any additional bundled runtime or third-party files before shipping.
