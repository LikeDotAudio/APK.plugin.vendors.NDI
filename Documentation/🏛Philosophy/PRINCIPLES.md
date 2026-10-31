# Principles PLUGIN.NDI keeps

Each rule is pointed at the code that keeps it; where the code bends one, it says so. Ecosystem
rules live in the root: [Refusal over fabrication](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Doctrine/readme.Refusal%20over%20fabrication.md),
[Doctrine](../../../../../../Documentation/%F0%9F%8F%9BPhilosophy/Doctrine/readme.Doctrine.md).

← [Philosophy](INDEX.md) · [Repo README](../../README.md)

| Principle | Kept by |
|---|---|
| **Refusal over fabrication.** No NDI SDK is vendored, so nothing a decoded frame would tell (audio channel count among them) is estimated: it is listed and printed at the end of every run. | `UNDETERMINED_WITHOUT_SDK`, [`SRC/src/validate.rs:23`](../../SRC/src/validate.rs); crate header [`SRC/src/lib.rs`](../../SRC/src/lib.rs). |
| **Somebody else's file is round-tripped whole.** `ndi-config.v1.json` is held as the JSON document it is; `set`/`apply` change only the keys named and keep unknown keys. | `AccessConfig`, [`access.rs:61`](../../SRC/src/access.rs); `apply`, `access.rs:419`. |
| **A check is an exit code.** `ndi-access diff` exits 1 on drift, `ndi-discovery` on a silent Discovery Server, `ndi-validate` on any failed route. | `difference`, `access.rs:387`; [`src/bin/`](../../SRC/src/bin/). |
| **Say what mDNS cannot see.** A unicast TCP sweep (`--sweep CIDR`) finds sources beyond a router; `merge` reports which path saw each. | `browse_mdns`, [`discovery.rs:174`](../../SRC/src/discovery.rs); `sweep`, `:391`; `merge`, `:513`. |
| **Findings stay in the vendor tree.** Sources and Discovery Servers publish under `System/Vendors/NDI`, never `System/Protocols/`; only the runner's config, status and `incoming/api` for the module sit at `System/Protocols/ndi`. | `TOPIC_ROOT`, [`mqtt.rs:20`](../../SRC/src/mqtt.rs); no `topic` key in [`SRC/config.ini`](../../SRC/config.ini). |
| **No default in code.** Every `[ndi]` key the agent reads is in `config.ini`; a missing key stops the agent and names the key. | `Settings::from_ini`, [`agent.rs`](../../SRC/src/agent.rs). |
| **A pass is the unit of liveness.** `apk-ndi` ticks the runner before and after each pass, so a pass that hangs is a stall the runner's watchdog exits for. | `run_discovery_agent`, [`agent.rs`](../../SRC/src/agent.rs). |
| **Retained state carries its age and no ghosts.** Every retained record has `last_seen`; an absent optional field is published as an empty retained payload so an old value cannot linger. | `publish_source`, `mqtt.rs:81`; test at `mqtt.rs:187`. |

## Where the code bends a rule

* **Unreachable is dead** (the ecosystem rule that nothing unverified is trusted):
  sources stay *retained* and a gone source is marked `online = false` (`publish_offline`,
  `mqtt.rs:112`) rather than erased. `apk-ndi` does that on the first pass that misses it
  (`departed`, `agent.rs`); a one-shot `ndi-discovery --publish` only knows what one run saw.
* The sweep's port list is a wire constant (`SWEEP_PORTS`, `discovery.rs:38`), not config.
* **The compose file reaches into DISCOVERY.Engine by relative path (kept by design).**
  `extends: ../../../DISCOVERY.Engine/Docker/plugin-base.yml` is the house plugin pattern — one
  plugin image, one capability floor — and the shared volumes are now one declaration, `include:`d
  from `plugin-volumes.yml` (audit 2026-10-30), not a copy kept byte-identical by convention.
* **Addresses are published without this crate checking the broker is local (kept by design).**
  `Source/{id}/addresses` and `host` go to the broker the runner hands `run_discovery_agent`. Which
  broker that may be is decided once, in the runner and LIB.MQTT (`MQTT_HOST`, `is_local_host`), not
  re-decided by each hunter — a second check here would be a second rule to drift.
