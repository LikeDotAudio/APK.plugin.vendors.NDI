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
| **Research stays out of the shipping tree.** It publishes only with `--publish`, under `System/Vendors/NDI`, never `System/Protocols/`. | `TOPIC_ROOT`, [`mqtt.rs:20`](../../SRC/src/mqtt.rs). |
| **Retained state carries its age and no ghosts.** Every retained record has `last_seen`; an absent optional field is published as an empty retained payload so an old value cannot linger. | `publish_source`, `mqtt.rs:81`; test at `mqtt.rs:187`. |

## Where the code bends a rule

* **Unreachable is dead** (the ecosystem rule that nothing unverified is trusted):
  `--publish` keeps sources *retained* and marks a gone source `online = false` (`publish_offline`,
  `mqtt.rs:112`) rather than letting it fall off the bus. It is a one-shot research tool, so the retained
  tree is only as fresh as its last run.
* The sweep's port list is a wire constant (`SWEEP_PORTS`, `discovery.rs:38`), not config.
