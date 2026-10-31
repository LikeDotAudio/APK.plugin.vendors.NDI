# PLUGIN.NDI architecture

A standing agent (`apk-ndi`, on `apk-plugin-runner`) and three SDK-free command-line tools over one
library crate, `apkaudio-ndi` — a member of the plugin workspace `DISCOVERY.Engine/SRC/Cargo.toml`.

← [Manual and Artifacts](INDEX.md) · [Repo README](../../README.md)

## Use

```sh
cd PODS/POD.THICK/DISCOVERY.Engine/SRC
cargo test -p apkaudio-ndi && cargo build -p apkaudio-ndi --bins
COMPOSE_PROFILES=vendors docker compose -f ../../PLUGINS/PLUGIN.NDI/Docker/docker-compose.yml up -d   # Plugin-NDI
docker exec Plugin-NDI ndi-validate --target 10.0.0.20                                               # a tool, in the container
target/debug/ndi-access show                       # the Access Manager config in force
target/debug/ndi-access diff --policy policy.json  # exit 1 on drift
target/debug/ndi-discovery --window 3 --sweep 10.0.0.0/24
target/debug/ndi-validate --format 1920x1080p60 --class hb --target 10.0.0.20
```

Unknown flags print the usage line; there is no `--help`.

## Inside

| Binary | Library | Flow |
|---|---|---|
| `apk-ndi` | `src/agent.rs`, `src/self_test.rs` | `apk_plugin_runner::main!` (token `ndi`) → the runner publishes `[ndi]` config, last will, `incoming/api`, answers `selftest_run` → `run_discovery_agent`: `Settings::load` (compiled-in `config.ini` + `APK_PLUGIN_CONFIG`) → one broker session, `mqtt::Bus::agent` = the runner's `Session` (unique client id, no will of its own, backoff-paced drain, restating the `AgentReport` on every CONNACK); every publish goes through the `mqtt::Sink` trait, so `rumqttc` appears only in `mqtt.rs` → every `interval_s`: `tick` → `browse_mdns` + `sweep` per `sweep` CIDR → `merge` → `publish_source` + `presence::seen(source_sighting)` each → `publish_offline` + `presence::gone` for each `departed` → `probe` + `publish_server` per server (`servers`, else the Access Manager config) → `AgentReport` (`listening`/`partial`/`unavailable`) → `tick` |
| `ndi-access` | `src/access.rs` | `find_config` (`$NDI_CONFIG_FILE`, `~/.ndi/…`, Windows paths) → `AccessConfig` (whole JSON) → `difference` / `apply` against a `Policy` → write back with unknown keys intact |
| `ndi-discovery` | `src/discovery.rs`, `src/mqtt.rs` | `browse_mdns` (`_ndi._tcp`, 3 s) + `DiscoveryServer::probe` (TCP 5959) for each server the config names + optional `sweep` (ports from 5960) → `merge` → print; with `--publish`, retained topics under `APK.audio/System/Vendors/NDI/` |
| `ndi-validate` | `src/validate.rs` | declared `Format` × `Class` → bandwidth → `PathCheck` per target (reachable, routed per `is_routed`) → `Verdict`; ends by printing `UNDETERMINED_WITHOUT_SDK` |

## Bus (from `apk-ndi` every pass, and from `ndi-discovery --publish`)

| Topic | Retained |
|---|---|
| `APK.audio/System/Vendors/NDI/Source/{id}/{key}` — the ten `SOURCE_KEYS` | yes; absent field = empty payload |
| `APK.audio/System/Vendors/NDI/DiscoveryServer/{host}/{reachable,host,port,rtt_ms,last_seen}` | yes |
| `APK.audio/System/Protocols/ndi/Agent/{state,detail,interface}` + `incoming/…` — `AgentReport` (`apk-ndi` only) | yes; the runner's will says `unavailable` |
| `APK.audio/Discovery/ndi/{id}` — presence, by the runner's tracker (`apk-ndi` only) | yes |

`{id}` is the D2 device id `ndi:{name}` (`source_id`, from `identity::device_id_for` via `Sighting`), whose key charset turns the `/` NDI names carry into `-`.
