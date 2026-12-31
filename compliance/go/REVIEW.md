# Go distribution review — Velora v0.3.0, Windows x64

Reviewed 2026-12-31 for the **offline** profile only. This is an engineering inventory of the code and notices to distribute, not a grant of rights over upstream components. Keep [NOTICES.md](NOTICES.md), the source, the license attachment and the release's source-access instructions together.

## Scope and evidence

[modules.json](modules.json) records 134 module pins from the Go vendor manifest. Its `source` identifies the resolved module, not just the import path. `license` summarizes applicable license families across the module and identified nested portions. `AND` records separate obligations, not a claim that every file bears every license. Other terms, exceptions and attributions remain in the original headers, module notices and [supplement](NOTICES.md). The `notices` paths are relative to the license ZIP.

| Scope | Count | Disposition |
| --- | ---: | --- |
| `windows` | 98 | In the Windows amd64 dependency graph, excluding standard-library packages and Velora's own Go adapter. Check the final executable with `go version -m` against these pins, replacements and build tags. |
| `source-only` | 32 | Vendored for other build constraints, dependencies or tools. Not linked into this executable. Preserve source headers and notices, including the Tailscale patent grant, CryptoGAMS BSD terms in the Tailscale WireGuard ARM assembly and Apache notices for go-iptables and wazero. |
| `excluded` | 4 | Only resolution metadata remains. No module directory, code, embedded payload or corresponding dependency in the executable. These rows describe upstream terms, not authorization to ship excluded material. |

The two distributed groups have 168 indexed module notice files, including `regexp2/ATTRIB` and nested grants. All 130 distributed modules have notices. The Go 1.26.12 runtime and standard library are separate: `go/LICENSE`, `go/PATENTS`, `go-runtime/` in the license ZIP, and `runtime-sources/go-src/` in the source ZIP. The provided runtime reference sources exclude unrelated tools, test data and compiled objects. Windows and Rust toolchain review is separate.

The checked input is [Mihomo v1.19.36](https://github.com/MetaCubeX/mihomo/tree/d3dadabf36a8bc9b957f3b023e2b41d47cc17cd0) and the pinned `native/mihomo/go.mod` and `go.sum`. `google.golang.org/protobuf` v1.34.2 is replaced by [MetaCubeX/protobuf-go](https://github.com/MetaCubeX/protobuf-go/tree/7ceee0674686) at `v0.0.0-20260306035419-7ceee0674686`. Its files and notices remain under the original import path. No other replacement was identified.

## Release-only exclusions and modifications

On 2026-12-30 Velora contributors introduced [prepare.ps1](prepare.ps1), [tags.txt](tags.txt) and three dated GPL-3.0-only replacement files. These changes apply to an isolated vendor tree, not the module cache. The source attachment contains the resulting tree and the preparation inputs. Do not distribute an unfiltered build or a fresh, unfiltered `go mod vendor` snapshot as this release.

| Component | Decision and basis |
| --- | --- |
| EasyTier | `no_easytier` and directory exclusion. The upstream LGPLv3 module embeds a precompiled `easytier_core.wasm`; the original vendor tree alone does not supply its editable source. Omit that module and Mihomo's optional platform package. |
| NaiveProxy | `no_naive` and directory exclusion. Do not include this optional module's additional Chromium, QUICHE, BoringSSL or generated binary data. The distinct Mihomo listener package is not this module. |
| ZeroTier | `no_zerotier` and directory exclusion. Do not include this optional translation or the embedded planet file. |
| OpenVPN and go-lzo | Remove Mihomo's OpenVPN transport. [openvpn.go.in](openvpn.go.in) replaces the outbound constructor and returns an error. The [pinned go-lzo README](https://github.com/rasky/go-lzo/blob/96a758eda86e/README.md) specifies GPLv2 and supplies no clear later-version permission. Do not rely on a GPLv3-compatible grant; omit the module. |
| Wintun | The original amd64 DLL matches the [0.14.1 prebuilt distribution](https://www.wintun.net/builds/wintun-0.14.1.zip), SHA-256 `e5da8447dc2c320edc0fc52fa01885c103de8c118481f683643cacc3220dafce`. Its prebuilt license, notably section 3, is not the MIT source license. Omit **all** driver binaries, loader code and the original Wintun implementation. [disabled_windows.go.in](disabled_windows.go.in) replaces this internal package and refuses adapter creation. Retain MIT `winipcfg` and `winfw` source notices separately. |
| Realm server | No explicit license grant was found at the [source revision cited by Mihomo](https://github.com/apernet/hysteria-realm-server/tree/1ec22609705b5896df17d4ae4bfb2a1675cdb606). Omit `listener/hysteria2_realm` and replace the inbound constructor with [hysteria2_realm.go.in](hysteria2_realm.go.in), which returns an error. |

The tags disable optional outbounds. These omissions do not remove a supported preview feature: the fixed profile creates no user-defined proxy or inbound listener and does not enable TUN.

## Distribution terms

- **GPL.** Distribute the combined application under GPL version 3 only. Exercise the version 3 option for upstream GPL-3.0-or-later grants without removing upstream recipients' choices. Preserve all modification dates, copyright, license and warranty notices. Provide the exact preferred source, including modified vendor files and build scripts, with access equivalent to that of the binary at no extra cost. Include `LICENSE` and identify the corresponding source ZIP next to the executable. This is a portable application, not a hardware product with installation locks.
- **Juju ratelimit.** The uTLS internal package is Copyright 2014 Canonical Ltd., LGPLv3 with a static-linking exception. The [supplement](NOTICES.md) gives prominent notice and the full upstream terms. Include the library notice with the release, the GPL text, and the application and library sources. Do not restrict modification of this library or reverse engineering for debugging changes. The exception does not remove all LGPL obligations.
- **MPL.** The MPL-2.0 portions of HashiCorp golang-lru, mipstack, yamux, Xray-core, REALITY and the public suffix list remain available in source form under MPL-2.0. The reviewed sources did not declare themselves incompatible with secondary licenses; the standard Exhibit B template alone is not such a declaration. Retain their notices, distribute the covered source under MPL-2.0, and use the larger-work provisions of sections 3.2 and 3.3 for combination with GPLv3. Do not remove a recipient's rights to those files. `go/github.com/metacubex/mipstack/LICENSE` includes the full MPL-2.0 text. [Xray-core](https://github.com/XTLS/Xray-core/blob/cbade89ab11af26ba1e480a3688a6c205fa3c3f8/LICENSE) portions include Mihomo's `transport/vless/encryption` and `component/tls/utls.go`. uTLS `reality.go` is adapted from [REALITY](https://github.com/XTLS/REALITY/blob/e26ae2305463dd69cccc8a79a3576d7b68c4f3a4/LICENSE), Copyright (c) 2023 RPRX. All rights reserved.
- **Permissive terms.** Preserve the exact MIT, ISC, BSD, Unicode, CC0 and Apache terms and underlying file headers. Reproduce required attribution, conditions, disclaimers and notices with binaries, observe non-endorsement clauses and retain applicable patent grants. Apache-2.0 portions are combined under GPLv3, not GPLv2-only. Include the Apache text (for example, `go/github.com/google/btree/LICENSE`) and applicable NOTICE files. Preserve the source and any upstream notices of changes.

## Additional source references

The [supplement](NOTICES.md) covers nested portions whose full terms are not necessarily found by scanning filenames. Some license texts are already present in the license ZIP:

| Source portion | Notice or terms already supplied |
| --- | --- |
| Go-derived code in Mihomo, go-krypto, memconn, aegis, wazero, maxminddb-golang, and other ports | BSD terms in `go/LICENSE`, upstream file headers, and the component licenses. Keep `go/PATENTS` and all module `PATENTS` files. |
| Mihomo `common/orderedmap`, `common/xsync`, `common/lru`; sing `common/cache` | Apache-2.0, adapted from [go-ordered-map](https://github.com/wk8/go-ordered-map/blob/v2.1.8/LICENSE), [xsync](https://github.com/puzpuzpuz/xsync/blob/v4.5.0/LICENSE) and [lrucache](https://github.com/die-net/lrucache/blob/26322ba4bc230334e3d0f54eb45f76e97015c748/LICENSE). |
| Mihomo `component/resolver/ip4p.go`, bbolt `internal/common/verify.go`, sing-tun `internal/gtcpip` and `internal/fdbased_darwin` | Apache-2.0: [frp](https://github.com/heiher/frp/blob/f5650d8af9585cc4de901e4018ee5457e156649c/client/ip4p.go), Copyright 2022 hev, r@hev.cc; [etcd](https://github.com/etcd-io/etcd/blob/ebc79446e22b1771bc940bc5833cb7f5ecf01383/client/pkg/verify/verify.go), Copyright 2022 The etcd Authors; `go/github.com/metacubex/gvisor/LICENSE` and per-file gVisor notices. |
| Mihomo updater, Trojan options, sing_vless listener | GPL v3: [AdGuard Home](https://github.com/AdguardTeam/AdGuardHome/blob/595484e0b3fb4c457f9bb727a6b94faa78a66c5f/LICENSE.txt), [trojan-go](https://github.com/p4gefau1t/trojan-go/blob/v0.10.6/LICENSE). For [sing-vmess](https://github.com/SagerNet/sing-vmess/blob/3c1cf255413250b09a57e4ecdf1def1fa505e3cc/LICENSE), see the identical `go/github.com/metacubex/sing-vmess/LICENSE` grant. |
| Mihomo `transport/masque/client_h2.go`, uTLS `internal/quicvarint`, chacha sources | MIT: [connect-ip-go](https://github.com/Diniboy1123/connect-ip-go/blob/8d7bb0a858a2674046a7cb5538749e4c826c3538/LICENSE), [quic-go](https://github.com/quic-go/quic-go/blob/cc8ae60d615b5721eeb095894ec7463274a0c4d6/LICENSE) and [chacha20](https://github.com/aead/chacha20/blob/8b13a72661dae6e9e5dea04f344f0dc95ea29547/LICENSE). Identical texts appear under `go/github.com/metacubex/` in `connect-ip-go/LICENSE`, `quic-go/LICENSE` and `chacha/poly1305/LICENSE` respectively. Retain Copyright 2024 The quic-go Authors and Copyright (c) 2016–2017 Andreas Auernhammer. |
| uTLS and restls-client-go `u_prng.go` | Copyright (c) 2019, Psiphon Inc. All rights reserved. The source explicitly grants use under the uTLS BSD terms; retain both module licenses and `LICENSE-RESTLS`. |
| Other nested notices | `go/github.com/dlclark/regexp2/ATTRIB` covers .NET, Go and Mono portions. Keep the YAML MIT and Apache files, Linux ABI headers, nested mieru MIT licenses, CryptoGAMS source notices, and upstream public-domain statements for the referenced Rijndael and LibTomCrypt material. |

## Embedded files and reproduction

With [tags.txt](tags.txt), the Windows `go list -deps` embed inventory contains only the following:

- `github.com/metacubex/mihomo/component/ca/ca-certificates.crt` is a zero-byte placeholder at the reviewed pin. It contains no Mozilla root bundle.
- `google.golang.org/protobuf/internal/editiondefaults/editions_defaults.binpb` is 154 bytes of Protocol Buffers metadata, not a program. The exact input from the replacement module is vendored; the module's BSD license and Google descriptor notices accompany it. SHA-256: `c79ef4d8baed55566a8c8c9b18d25e96aee124020ca8e1913058ac491a63c6ed`.
- `golang.org/x/net/publicsuffix/data/{children,nodes,text}` are generated from [publicsuffix/list revision 63cbc63](https://github.com/publicsuffix/list/blob/63cbc63d470d7b52c35266aa96c4c98c96ec499c/public_suffix_list.dat). [include-source.ps1](include-source.ps1) checks the revision and SHA-256 of the original list, its MPL-2.0 terms, and the [Go generator](https://github.com/golang/net/blob/v0.35.0/publicsuffix/gen.go). The release source contains them under `runtime-sources/publicsuffix/`, alongside `LICENSE-generator` from x/net. The license ZIP carries both terms under `publicsuffix/`. The upstream Go project converted the list into these tables; Velora makes no edits to the input or generated tables. An offline regeneration using the generator's `-url=` stdin option and the archived list produced byte-identical copies of all three tables. The generated tables are themselves included; rebuilding Velora does not need to regenerate or download them.

Recheck this review if a module, build constraint, replacement, platform, embed input or distributed source set changes. In particular, do not infer any permission to re-enable the omitted payloads from a passing compilation or a missing-notice count of zero.
