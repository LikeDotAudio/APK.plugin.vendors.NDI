# PLUGIN.NDI contracts

← [Standards and Protocols](INDEX.md) · [Wiki home](../README.md) · [Repo README](../../README.md)

Every contract that this code keeps. Paths are under `SRC/`.

## MQTT topics

The root is `vendors_ndi::TOPIC_ROOT` from `apkaudio-contracts`, `APK.audio/System/Vendors/NDI` (`src/mqtt.rs:22`).

| Topic | Retained | Payload |
|---|---|---|
| `…/NDI/Source/{id}/{key}` | yes; an absent field is an empty payload | `online`, `full_name`, `machine`, `stream`, `host`, `addresses`, `port`, `groups`, `seen_by`, `last_seen` (`contracts/rust/src/vendors_ndi.rs:33`) |
| `…/NDI/DiscoveryServer/{host}/{reachable,host,port,rtt_ms,last_seen}` | yes | server probe |
| `APK.audio/System/Protocols/ndi/Agent/{state,detail,interface}` | yes | `listening`, `partial`, `unavailable` |
| `APK.audio/Discovery/ndi/{id}` | yes | presence |

`{id}` is `ndi:{name}`. The `/` of an NDI name becomes `-`. The identity is the NDI source name, never the IP address (`src/lib.rs:37`).

## Network

| Item | Value | Kept by |
|---|---|---|
| mDNS service | `_ndi._tcp.local.` | `src/discovery.rs:20` |
| Discovery Server port | TCP 5959 | `src/discovery.rs:23` |
| First NDI port | 5960 | `src/discovery.rs:30` |
| Sweep ports | 11 ports | `src/discovery.rs:38` |
| Widest sweep | /22 without `--force` | `src/discovery.rs:384` |

## Files

`ndi-config.v1.json` (`src/access.rs:15`), found at `$NDI_CONFIG_FILE`, `$HOME/.ndi/`, or on Windows `%ProgramData%\NDI\`, `%ProgramData%\NewTek\NDI\` and `%APPDATA%\NewTek\NDI\` (`src/access.rs:282-297`). List keys and flag keys: `ndi.machinename`, `ndi.networks.discovery`, `ndi.networks.ips`, `ndi.groups.send`, `ndi.groups.recv`, `ndi.multicast.*`, `ndi.unicast.send.enable`, `ndi.rudp.send.enable`, `ndi.tcp.send.enable` (`src/access.rs:21`).

## Command-line tools

```
ndi-access show|diff|apply|set [--config PATH] [--policy PATH] [--discovery A,B] [--ips A,B] [--send-groups A,B] [--recv-groups A,B] [--dry-run]
ndi-discovery [--window S] [--sweep CIDR]... [--force] [--timeout MS] [--workers N] [--server HOST[:PORT]]... [--config PATH] [--publish] [--mqtt-host H] [--mqtt-port N]
ndi-validate [--window S] [--timeout MS] [--format 1920x1080p60] [--class hb|hx2|hx3] [--budget-mbps N] [--concurrent N] [--target HOST[:PORT]]... [--sweep CIDR] [--force]
```

## Planning figures

At 1080p60: High Bandwidth 125 Mbps, HX2 12 Mbps, HX3 20 Mbps (`src/validate.rs:134`). High Bandwidth scales with the square root of the pixel rate, HX linearly (`required_mbps`).

## Configuration keys (`config.ini`, `[ndi]`)

`raise` = `compose`, `interval_s` = 30, `window_s` = 3, `timeout_ms` = 300, `servers`, `sweep`, `workers` = 64, `presence_protocols` = `ndi`, `presence_inactive_after_s` = 300. The six agent keys have no default in code (`src/agent.rs:67`).

## Shared runner contracts

The binary is built on `apk-plugin-runner` (the `APK.plugin.SDK` repository). The runner keeps these contracts for this module. File paths are those of the monorepo engine tree.

| Contract | Value | Kept by |
|---|---|---|
| Broker | `MQTT_HOST`, `MQTT_PORT`, `APK_MQTT_USERNAME`, `APK_MQTT_PASSWORD` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:363` (usage text), `Docker/plugin-base.yml` |
| Config, retained | `APK.audio/System/Protocols/ndi/config` (the compiled-in `config.ini` as JSON), `/status` = `online`, `/host` on a broker the bench owns | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:181` |
| Last will, retained | `APK.audio/System/Protocols/ndi/incoming/state` = `unavailable` | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:36` |
| Tick | `APK.audio/System/Protocols/ndi/incoming/telemetry`: `uptime_s`, `pid`, `last_tick_age_s`, `image_rev`, `counters` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:409` |
| API description | `APK.audio/System/Protocols/ndi/incoming/api` (retained); asked again on `APK.audio/System/Protocols/ndi/outgoing/api_get` | `DISCOVERY.Engine/SRC/RUNNER/src/api.rs:262`, `wire.rs:152` |
| Self test | `APK.audio/System/Protocols/ndi/outgoing/selftest` and `/outgoing/selftest_run`; the result comes back in the `incoming/` family | `DISCOVERY.Engine/SRC/RUNNER/src/wire.rs:159`, `wire.rs:337` |
| Override | `APK_PLUGIN_CONFIG` = a `config.ini` file that replaces the compiled-in one | `DISCOVERY.Engine/SRC/RUNNER/src/group.rs:34` |
| Watchdog | `APK_PLUGIN_STALL_SECS` (default 120), `APK_PLUGIN_DRAIN_SECS` (default 8), `APK_POD` | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:369` |
| Command line | no arguments runs; `--help`, `--version` print and exit; anything else exits 2 | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:355` |
| Disable | `enabled = false` in the module section: the process idles and reports `stub`, "disabled in config" | `DISCOVERY.Engine/SRC/RUNNER/src/lib.rs:446` |
| Health check | `apk-plugin-health` reads the file the tick writes | `DISCOVERY.Engine/Docker/plugin-base.yml` |
| Loopback telemetry | `GET /status` and `GET /telemetry` on `127.0.0.1:8202`; `APK_TELEMETRY_PORT` moves it, `0` turns it off | `SRC` `agent.toml` `[telemetry]`, `DISCOVERY.Engine/SRC/RUNNER/src/loopback.rs:53` |
| Presence, retained | `APK.audio/Discovery/ndi/{deviceId}`, plus a `presence_topic` leaf beside each device | `DISCOVERY.Engine/SRC/RUNNER/src/presence/mod.rs:4` |

*Part of APK.audio. MIT Licence.*
