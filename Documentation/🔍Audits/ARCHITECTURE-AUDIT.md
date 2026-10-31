# 🔍 Architecture audit — PLUGIN.NDI (2026-10-30)

Audited against the APK.audio multi-repo architecture standard: coupling, boundaries, duplication, contracts.
← [Audits](INDEX.md) · Improvements: [🛣Roadmap/IMPROVEMENTS.md](../%F0%9F%9B%A3Roadmap/IMPROVEMENTS.md)

## Bounded context
NDI on the bench without the NDI SDK: Access Manager config (`ndi-config.v1.json`), Discovery Server health, mDNS/unicast source discovery and declared-stream route validation. Rust crate `apkaudio-ndi`, ~3,300 lines, 4 bins, 42 tests. Sampled: `SRC/Cargo.toml`, `SRC/config.ini`, `SRC/src/{agent,mqtt,lib}.rs`, `bin/apk-ndi.rs`, `bin/ndi-discovery.rs`, `Docker/docker-compose.yml`, CI, SMOKE; `access/discovery/validate.rs` by test count and headers only.

## Context map
| Talks to | How (topic / endpoint / file / import) | Relationship |
|---|---|---|
| APK.plugin.SDK (`apk-plugin-runner`, `apkaudio-contracts`) | git dep, `tag = "sdk-v0.5"` | Conformist / Shared Kernel (versioned) |
| Broker / shell / `/plugins` gateway | runner publishes `APK.audio/System/Protocols/ndi/{config,status,incoming/api}`; agent publishes `APK.audio/System/Vendors/NDI/Source/*`, `DiscoveryServer/*`, `_agent/online` (retained) | Published Language |
| DISCOVERY.Engine | compose `extends: ../../../DISCOVERY.Engine/Docker/plugin-base.yml`; built in the engine's Cargo workspace and the shared `apk-plugins:local` image | Customer–Supplier (file-level) |
| DATABASE.volume.Log-STORAGE | `apk-audio-logs` bind volume redeclared in this compose | Shared mutable volume |
| NDI vendor world | `ndi-config.v1.json`, mDNS `_ndi._tcp`, TCP 5959/5960 | Anti-Corruption Layer (`access.rs`, `discovery.rs`) |

## Scorecard
| Category | Score (0–3) | Finding |
|---|---|---|
| Coupling & Cohesion | 3 | Code deps versioned (SDK tag); compose `extends` is the recorded house pattern; shared volumes declared once (plugin-volumes.yml) |
| Boundary Integrity | 3 | NDI file/mDNS/TCP sit behind `access`/`discovery`/`validate`; MQTT entirely behind `mqtt.rs` (`Bus`, `Sink`) |
| Duplication Control | 3 | SDK `sanitize_segment`, runner `Session` (credentials, client id, backoff); no second hand-rolled session |
| Testing & Contracts | 2 | 47 unit tests incl. the published Source/Server key sets; no versioned schema in the SDK yet (handoff filed) |
| Change management | 3 | SDK and CI both pinned to `sdk-v0.5`; crate 0.1.0 |
Score key: 3 meets the standard · 2 minor gaps · 1 significant gaps · 0 absent / violated.

## Findings
1. **Good: versioned SDK dependency.** [`SRC/Cargo.toml`](../../SRC/Cargo.toml) takes `apk-plugin-runner` and `apkaudio-contracts` from `APK.plugin.SDK` at `tag = "sdk-v0.5"` — the standard's "communicate through a versioned SDK".
2. **Good: the vendor protocol has an anti-corruption layer.** `ndi-config.v1.json` is round-tripped whole as a document (`SRC/src/access.rs`, `AccessConfig`), and what cannot be known without libndi is enumerated and refused (`validate::UNDETERMINED_WITHOUT_SDK`, `SRC/src/validate.rs`) rather than guessed.
3. **Good: two trees, one writer each.** Findings go only under `TOPIC_ROOT = "APK.audio/System/Vendors/NDI"` ([`SRC/src/mqtt.rs`](../../SRC/src/mqtt.rs)); the runner owns `System/Protocols/ndi`. Absent fields publish empty retained payloads so stale values cannot linger.
4. **No schema for the vendor tree.** The published key sets are tested here (`mqtt.rs` tests) but not against a versioned schema the SDK owns (handoff to contracts filed).

The other 2026-10-30 findings (compose coupling, second session, adapter leak, address exposure, CI `@main`) are delivered or recorded as kept by design — see [🌍Publishing/DELIVERY.md](../%F0%9F%8C%8DPublishing/DELIVERY.md).
