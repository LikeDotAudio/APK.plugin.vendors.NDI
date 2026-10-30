# APK:plugin:NDI

NDI — Access Manager configuration, Discovery Server management and SDK-free stream validation.

**Wiki:** [Documentation/README.md](Documentation/README.md) — principles, architecture, delivery.

| | |
|---|---|
| **Recipe** | none yet — no `Docker/`. The crate has three command-line binaries and nothing builds them into an image or runs them |
| **Source** | `SRC/` (this repository — https://github.com/LikeDotAudio/APK.plugin.vendors.NDI.git) — crate `apkaudio-ndi`, bins `ndi-access`, `ndi-discovery`, `ndi-validate` |
| **Workspace** | its own (`SRC/Cargo.toml` carries `[workspace]` and `SRC/Cargo.lock`) — NOT a member of the plugin workspace, so the shared plugin image does not compile it. No `config.ini`, so no runner and no config publication |
| **Talks to** | NDI's own `ndi-config.v1.json`; mDNS `_ndi._tcp`; TCP to sources (from port 5960) and Discovery Servers (5959); the broker **only** with `ndi-discovery --publish` |

Was `Vendors/NDI/` in the retired VENDORS repository. It is filed as a plugin because it is one-per-vendor like the other `APK:plugin:*` stacks; it becomes a container when one of its binaries has a headless role and a line in the discovery engine's compose.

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
| `Source/{name}/{key}` — the ten `SOURCE_KEYS`: `online`, `full_name`, `machine`, `stream`, `host`, `addresses`, `port`, `groups`, `seen_by`, `last_seen` | yes; an absent optional field is an **empty** retained payload, so an old value cannot linger. A source that goes is marked `online = false`, keeping its identity keys |
| `DiscoveryServer/{host}/{reachable,host,port,rtt_ms,last_seen}` | yes |
| `_agent/online` | the session's state |

`{name}` passes through `sanitize_segment` — NDI names routinely carry `/`.

## Build, test

```sh
cd PODS/POD.THICK/PLUGINS/PLUGIN.NDI/SRC
cargo test            # 34 passed, 2026-10-30
cargo build --bins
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
* **Research stays out of the shipping tree.** It publishes only on request,
  under `System/Vendors/NDI`, and carries no `config.ini` so nothing registers
  it as a module — `src/mqtt.rs`, `SRC/Cargo.toml`.
* **Retained state carries its age.** Every retained record has `last_seen`,
  and absent fields are published empty — `src/mqtt.rs`.

---

*© 2026 — Written & Maintained by Anthony P. Kuzub. MIT Licence.*

<!-- wiki:smoke -->
**Smoke test** — ✅ PASS 1/1 since 2026-10-30 12:51 EDT — [results](Documentation/%F0%9F%A7%A9Manual%20and%20Artifacts/SMOKE.md)
<!-- /wiki:smoke -->
