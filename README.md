# APK:plugin:NDI

**Documentation:** [Manual](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/MANUAL.md) · [Contracts](Documentation/%F0%9F%A4%9DStandards%20and%20Protocols/CONTRACTS.md) · [Character](Documentation/%F0%9F%8F%9BPhilosophy/CHARACTER.md) · [Development ideas](Documentation/%F0%9F%92%A1Notes%20and%20Ideas/DEVELOPMENT-IDEAS.md)

NDI — Access Manager configuration, Discovery Server management and SDK-free stream validation.

**Wiki:** [Documentation/README.md](Documentation/README.md) — principles, architecture, delivery.

| | |
|---|---|
| **Recipe** | `Docker/docker-compose.yml` — `Plugin-NDI`, extends `plugin-host` from `DISCOVERY.Engine/Docker/plugin-base.yml`, profile `vendors`, runs `apk-ndi` from the shared `apk-plugins:local` image |
| **Source** | `SRC/` (this repository — https://github.com/LikeDotAudio/APK.plugin.vendors.NDI.git) — crate `apkaudio-ndi`, bins `apk-ndi` (the standing watch, on `apk-plugin-runner`), `ndi-access`, `ndi-discovery`, `ndi-validate` |
| **Workspace** | a member of the plugin workspace `DISCOVERY.Engine/SRC/Cargo.toml` (its lockfile, no `Cargo.lock` here). `SRC/config.ini` `[ndi]` is the agent's settings, published by the runner at `APK.audio/System/Protocols/ndi/config`, with `incoming/api` beside it |
| **Talks to** | NDI's own `ndi-config.v1.json`; mDNS `_ndi._tcp`; TCP to sources (from port 5960) and Discovery Servers (5959); the broker from `apk-ndi` every `interval_s`, and from `ndi-discovery --publish` |

Was `Vendors/NDI/` in the retired VENDORS repository. It is filed as a plugin because it is one-per-vendor like the other `APK:plugin:*` stacks. Since PLAN-3405.01 it is a container: `apk-ndi` runs the discovery pass on a loop, and the three tools ride in the same image (`docker exec Plugin-NDI ndi-validate …`).

There is no NDI SDK here, on purpose: libndi is a proprietary redistributable
that is not on this bench and not vendored. Everything this crate does is
reachable with a socket, an mDNS query and a JSON file; what is not
(`validate::UNDETERMINED_WITHOUT_SDK`, including the embedded audio channel
count) is listed and refused, never estimated.

## The three tools

| Bin | Library | Does |
|---|---|---|
| `ndi-access show\|diff\|apply\|set [--config PATH] [--policy PATH] [--discovery A,B] [--ips A,B] [--send-groups A,B] [--recv-groups A,B] [--dry-run]` | `src/access.rs` | reads and edits the Access Manager's `ndi-config.v1.json` (`$NDI_CONFIG_FILE`, else `~/.ndi/ndi-config.v1.json`, else the Windows `ProgramData`/`APPDATA` locations). `set`/`apply` rewrite only the keys given and keep every other key, including unknown ones. `diff` exits 1 on drift, so it works as a check |
| `ndi-discovery [--window S] [--sweep CIDR]… [--force] [--timeout MS] [--workers N] [--server HOST[:PORT]]… [--config PATH] [--publish] [--mqtt-host H] [--mqtt-port N]` | `src/discovery.rs` | browses `_ndi._tcp` for 3 s and probes every Discovery Server the local config names; `--sweep` adds a unicast pass over a subnet to find sources mDNS cannot reach. Exits 1 when a configured Discovery Server did not answer |
| `ndi-validate [--window S] [--timeout MS] [--format 1920x1080p60] [--class hb\|hx2\|hx3] [--budget-mbps N] [--concurrent N] [--target HOST[:PORT]]… [--sweep CIDR] [--force]` | `src/validate.rs` | says whether a route can carry the declared stream; `--format` and `--class` are declared, not measured, and every run ends by printing what could not be determined without the SDK. Exits 1 on any failure |

The binaries take no `--help`; an unknown flag prints the usage line above.

## What `ndi-discovery --publish` puts on the bus

Under `APK.audio/System/Vendors/NDI/`, deliberately not `System/Protocols/`:
this is research with no caller, and a research agent publishing into a
shipping subtree would be a second writer.

| Topic | Retained |
|---|---|
| `Source/{id}/{key}` — the ten `SOURCE_KEYS`: `online`, `full_name`, `machine`, `stream`, `host`, `addresses`, `port`, `groups`, `seen_by`, `last_seen` | yes; an absent optional field is an **empty** retained payload, so an old value cannot linger. A source that goes is marked `online = false`, keeping its identity keys |
| `DiscoveryServer/{host}/{reachable,host,port,rtt_ms,last_seen}` | yes |

`{id}` is the source's D2 device id, `ndi:{name}` by
`apkaudio_contracts::identity` (`source_id`, `src/lib.rs`): NDI has no serial,
and its name is the protocol's own address, so a source that moves IP keeps
its id. D2's key charset turns the `/` NDI names routinely carry into `-`.

`apk-ndi` also states itself as the contract's `AgentReport` (`listening` /
`partial` / `unavailable`, token `ndi`) on every connect and after every pass,
with the runner's will (`unavailable`) behind it — there is no `_agent/online`
leaf any more — and reports every source through the runner's presence
(`presence_protocols = ndi`), so each one is also
`APK.audio/Discovery/ndi/{id}`.

## Build, test

```sh
cd PODS/POD.THICK/DISCOVERY.Engine/SRC        # the workspace it is a member of
cargo test -p apkaudio-ndi                    # 48 passed, 2026-10-30
cargo build -p apkaudio-ndi --bins
```

## Philosophy

What this code actually does, and where it does it.

* **Refusal over fabrication.** No SDK means no decoded frame, so the things
  only a frame could tell are listed and refused — `UNDETERMINED_WITHOUT_SDK`,
  `src/validate.rs`; `src/lib.rs`.
* **Somebody else's file is round-tripped whole.** `ndi-config.v1.json` is held
  as the document it is; only the keys asked for change — `AccessConfig`,
  `src/access.rs`.
* **A check is an exit code.** `diff`, `ndi-discovery` and `ndi-validate` exit 1
  on drift, a silent Discovery Server or a failed route — `src/bin/*.rs`.
* **Say what mDNS cannot see.** A unicast sweep finds sources on the far side of
  a router, and the difference is reported — `src/discovery.rs`.
* **Findings stay in the vendor tree.** What it finds is published under
  `System/Vendors/NDI`, never `System/Protocols/`; only the runner's own
  config, status and `incoming/api` sit at `System/Protocols/ndi` — `src/mqtt.rs`,
  `SRC/config.ini`.
* **A source that stopped answering is marked offline the next pass.** Each
  pass compares with the last and publishes `online = false` for what left —
  `departed`, `src/agent.rs`.
* **Retained state carries its age.** Every retained record has `last_seen`,
  and absent fields are published empty — `src/mqtt.rs`.

---

*© 2026 — Written & Maintained by Anthony P. Kuzub. MIT Licence.*

<!-- wiki:smoke -->
**Smoke test** — ✅ PASS 2/2 since 2026-10-30 14:13 EDT — [results](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/SMOKE.md)
<!-- /wiki:smoke -->
