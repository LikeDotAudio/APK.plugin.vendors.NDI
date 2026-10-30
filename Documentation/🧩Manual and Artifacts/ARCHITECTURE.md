# PLUGIN.NDI architecture

Three SDK-free command-line tools over one library crate, `apkaudio-ndi` (its own Cargo workspace in
`SRC/`).

← [Manual and Artifacts](INDEX.md) · [Repo README](../../README.md)

> PLAN-3405.01, in flight in another session, adds a standing agent (`apk-ndi`, on
> `apk-plugin-runner`). This page describes the committed tools; refresh it when that lands.

## Use

```sh
cd PODS/POD.THICK/PLUGINS/PLUGIN.NDI/SRC
cargo test && cargo build --bins
target/debug/ndi-access show                       # the Access Manager config in force
target/debug/ndi-access diff --policy policy.json  # exit 1 on drift
target/debug/ndi-discovery --window 3 --sweep 10.0.0.0/24
target/debug/ndi-validate --format 1920x1080p60 --class hb --target 10.0.0.20
```

Unknown flags print the usage line; there is no `--help`.

## Inside

| Tool | Library | Flow |
|---|---|---|
| `ndi-access` | `src/access.rs` | `find_config` (`$NDI_CONFIG_FILE`, `~/.ndi/…`, Windows paths) → `AccessConfig` (whole JSON) → `difference` / `apply` against a `Policy` → write back with unknown keys intact |
| `ndi-discovery` | `src/discovery.rs`, `src/mqtt.rs` | `browse_mdns` (`_ndi._tcp`, 3 s) + `DiscoveryServer::probe` (TCP 5959) for each server the config names + optional `sweep` (ports from 5960) → `merge` → print; with `--publish`, retained topics under `APK.audio/System/Vendors/NDI/` |
| `ndi-validate` | `src/validate.rs` | declared `Format` × `Class` → bandwidth → `PathCheck` per target (reachable, routed per `is_routed`) → `Verdict`; ends by printing `UNDETERMINED_WITHOUT_SDK` |

## Bus (only with `ndi-discovery --publish`)

| Topic | Retained |
|---|---|
| `APK.audio/System/Vendors/NDI/Source/{name}/{key}` — the ten `SOURCE_KEYS` | yes; absent field = empty payload |
| `APK.audio/System/Vendors/NDI/DiscoveryServer/{host}/{reachable,host,port,rtt_ms,last_seen}` | yes |
| `APK.audio/System/Vendors/NDI/_agent/online` | session state |

`{name}` goes through `sanitize_segment` because NDI names carry `/`.
