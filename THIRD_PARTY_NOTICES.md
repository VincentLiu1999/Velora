# Third-party notices

Velora is licensed under [GNU GPL version 3 only](LICENSE). Third-party copyrights and licenses remain in force. Keep the version-matched source and licenses ZIPs with the binary; this overview is not a substitute for either attachment. See the [release requirements](docs/core-integration.md#licensing-and-distribution-review).

In the licenses ZIP, `DEPENDENCIES.json` maps reviewed versions and scopes to the packaged notices. `RELEASE.json` identifies the same build in both ZIPs. Preserve file headers, modification notices and these additional records:

- [Go modules and embedded data](compliance/go/REVIEW.md), [additional notices](compliance/go/NOTICES.md) and the [module inventory](compliance/go/modules.json). The public suffix list and generator sources are in `runtime-sources/publicsuffix/` in the source ZIP.
- [Windows build, runtime and artwork](compliance/windows/REVIEW.md), [Cargo license selections](compliance/windows/graph.json) and [supplemental Rust attribution](compliance/rust/README.md). Metadata-only pins do not represent linked libraries.
- `COPYRIGHT-library.html`, `rust-toolchain/`, `go/` and `go-runtime/` in the licenses ZIP cover standard-library notices. The source ZIP includes reference sources under `runtime-sources/` and build instructions in `BUILD-OFFLINE.md`.

## Mihomo (default build)

[MetaCubeX/mihomo v1.19.36](https://github.com/MetaCubeX/mihomo/tree/d3dadabf36a8bc9b957f3b023e2b41d47cc17cd0) is distributed under the [GNU General Public License v3](https://github.com/MetaCubeX/mihomo/blob/d3dadabf36a8bc9b957f3b023e2b41d47cc17cd0/LICENSE). The [GPL text](LICENSE) is included in this repository. Retain the notices of the upstream authors and contributors, including notices in individual files.

Velora links a modified Go module through its own [adapter](native/mihomo/main.go), not the upstream CLI. The [module manifest](native/mihomo/go.mod) mirrors upstream's protobuf replacement. The [preparation script](compliance/go/prepare.ps1) excludes optional backends and substitutes explicit errors for unavailable OpenVPN, Wintun and Hysteria2 realm functionality. The embedded version identifies the upstream base. Builds without default features omit Mihomo and the Go runtime.

**Juju ratelimit** (Copyright 2014 Canonical Ltd.) is included under LGPLv3 with a static-linking exception. See the [Go notices](compliance/go/NOTICES.md) and [GNU GPL v3](LICENSE).

This software is based in part on the work of the Independent JPEG Group. See the [IJG terms](compliance/windows/IJG-9a-README.txt).

## Windows tray and local catalog

Both builds use [windows-sys 0.61.2](https://crates.io/crates/windows-sys/0.61.2) for tray integration. Retain the MIT license selected from `MIT OR Apache-2.0`. Windows supplies the shell, menu and icon APIs, as well as the common dialog and Data Protection API used by the default build's local catalog.

For the default build, preserve the MIT and Apache-2.0 texts and attribution in `go/go.yaml.in/yaml/v3/LICENSE` and `NOTICE` for [go-yaml v3.0.5](https://pkg.go.dev/go.yaml.in/yaml/v3@v3.0.5).

## Slint

[Slint 1.19.1](https://crates.io/crates/slint/1.19.1) provides the UI runtime. [slint-build 1.19.1](https://crates.io/crates/slint-build/1.19.1) compiles the UI at build time.

Copyright © SixtyFPS GmbH <info@slint.dev>

Velora uses the [GPL-3.0-only](LICENSE) option of `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0` for these crates. See the [upstream source](https://github.com/slint-ui/slint/tree/v1.19.1).

## Update client

The update client uses [ureq 3.6.1](https://crates.io/crates/ureq/3.6.1) with native TLS, [serde 1.0.230](https://crates.io/crates/serde/1.0.230), [serde_json 1.0.157](https://crates.io/crates/serde_json/1.0.157), [semver 1.0.28](https://crates.io/crates/semver/1.0.28) and [sha2 0.11.3](https://crates.io/crates/sha2/0.11.3). These versions declare `MIT OR Apache-2.0`. Retain each package's own copyright and license notices from the release inventory. The Windows build uses the platform certificate store. See [Cargo.lock](Cargo.lock) for exact transitive versions.

## sys-locale

[sys-locale 0.3.2](https://crates.io/crates/sys-locale/0.3.2) supplies system locale detection. Velora selects MIT from `MIT OR Apache-2.0`.

```text
MIT License

Copyright (c) 2021 1Password

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Go runtime and standard library (default build)

[Go 1.26.12](https://github.com/golang/go/tree/go1.26.12) includes the following [license](https://github.com/golang/go/blob/go1.26.12/LICENSE). Additional notices may apply to individual packages.

```text
Copyright 2009 The Go Authors.

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are
met:

   * Redistributions of source code must retain the above copyright
notice, this list of conditions and the following disclaimer.
   * Redistributions in binary form must reproduce the above
copyright notice, this list of conditions and the following disclaimer
in the documentation and/or other materials provided with the
distribution.
   * Neither the name of Google LLC nor the names of its
contributors may be used to endorse or promote products derived from
this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
"AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
(INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
```
