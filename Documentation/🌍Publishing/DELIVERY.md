# PLUGIN.NDI delivery

← [Publishing](INDEX.md) · [Repo README](../../README.md)

## Built and tested

As a member of the plugin workspace `DISCOVERY.Engine/SRC`: `cargo test -p apkaudio-ndi` there, and
the shared `apk-plugins:local` image (`DISCOVERY.Engine/Docker/Dockerfile`) compiles all four binaries
with every other plugin.

## Shipped

As `Plugin-NDI` from `Docker/docker-compose.yml` (profile `vendors`, host network), running `apk-ndi`
from `apk-plugins:local`. It starts with the other plugins: `DISCOVERY.Engine/Docker/docker-compose.yml`
`include:`s that file. There is no live URL. The repository
(https://github.com/LikeDotAudio/APK.plugin.vendors.NDI.git) is pushed with every other submodule by
`.apk.scripts/deploy_all.py`.

## Not automated

* CI: `.github/workflows/ci.yml` calls the SDK's `plugin-ci.yml@sdk-v0.9`, which carries `Session` and `plugin-volumes.yml`.
* The tools run inside `Plugin-NDI` by `docker exec`; nothing installs them on a node outside it.

## Delivered from the 2026-10-30 audit

Part of the shared plugin image (`apk-plugins:local`, container `Plugin-NDI`).

- **One session, the runner's** — `mqtt::connect` (hand-built `MqttOptions`, credentials, `{id}-{pid}` client id — pid is 1 in every container) and agent.rs's own drain/ConnAck loop are gone: `mqtt::Bus::agent` wraps `Session::new("ndi", "discovery").spawn_drained_with(…)` and restates the held `AgentReport` on every CONNACK; `ndi-discovery --publish` uses `Bus::once` (`Session …connect()`, publish, disconnect, drain). No last will of its own. Standalone build needs the next SDK tag (publishing tags = needs owner).
- **`rumqttc` kept inside the adapter** — `agent.rs` and the tools name no `rumqttc` type; `publish_source`/`publish_offline`/`clear_source`/`publish_server` and `one_pass` take `&impl mqtt::Sink`.
- **Published key set tested** (this repo's side) — `a_source_publishes_exactly_its_keys_retained`, `offline_and_clear_touch_only_the_published_set`, `a_server_publishes_exactly_its_keys` record what is actually published. The versioned SDK schema for `Vendors/NDI/*` and `incoming/api` is still open (see IMPROVEMENTS).
- **CI pinned** — `ci.yml` → `plugin-ci.yml@sdk-v0.5`.
- **Compose volumes have one owner** — the copied `apk-audio-logs`/`mac-lookup-cache` block is `include: ../../../DISCOVERY.Engine/Docker/plugin-volumes.yml` (`docker compose config` byte-identical before/after). The relative `extends` is Kept by design (house plugin pattern, PRINCIPLES.md).
- **Addresses published without a local-broker check** — Kept by design: the broker choice is the runner's/LIB.MQTT's single rule (PRINCIPLES.md).

Verified: `cargo test -p apkaudio-ndi` 47 passed (was 44); all four binaries build without warnings.

### Final round (2026-10-30)

- **Versioned schema for the vendor tree adopted** (was IMPROVEMENTS #1, waiting on contracts — delivered by contracts 4d8aa6d43) — `TOPIC_ROOT`, `SOURCE_KEYS`, `SERVER_KEYS` are re-exports of `apkaudio_contracts::vendors_ndi`; every topic is built by `vendors_ndi::source_field` / `server_field` / `server_segment`, and offline keeps `vendors_ndi::OFFLINE_KEEPS`. `the_tree_is_the_contracts_vendors_ndi_schema` checks schema version, key sets and a built topic against `contracts/vectors/vendors_ndi.json` (read at run time; skipped with a line in a standalone checkout). `incoming/api` stays the runner's shape (W02's api-shape check, per contracts). `cargo test -p apkaudio-ndi` 48 passed. Standalone build needs the next SDK tag.
- **SDK tag `sdk-v0.7`** (37457f6 → 783f24e) — `SRC/Cargo.toml` (runner and contracts) and `.github/workflows/ci.yml` (`plugin-ci.yml@sdk-v0.7`). v0.7 carries the runner's `session`, `unkept` and `docker/plugin-volumes.yml`, so the standalone build the items above waited on now works. Verified 2026-10-31: `git archive HEAD`, extracted alone, `cd SRC && cargo test` 48 passed.
- **SDK `sdk-v0.9`** (PLAN-3432.01) — `SRC/Cargo.toml` takes the SDK at `tag = "sdk-v0.9"`; `.github/workflows/ci.yml` calls `plugin-ci.yml@sdk-v0.9`. Verified 2026-10-31: the tree alone (`git archive`, no `.cargo` patch) against GitHub, `cargo test --workspace --locked` in `SRC` — 48 pass; one `apkaudio-contracts` in the lock.

## Delivered 2026-11-11 – 2026-11-12

From this repository's own commits (the commit message is the record):

- pin sdk-v2.4 (ROAD-3731: contracts 2.4.0 published) (`398bb4b`)
- ROAD-3731: error/warn prints go through apk_plugin_runner::elog! (6 lines) so they reach System/Log/<token>/<level> (`83e3bd9`)

## Releases
- **Released `2.0.0`, tag `v2.0.0`** (2026-11-01, ROAD-3452, the owner's V2) — on `sdk-v2.0` (contracts 2.0.0); every manifest says 2.0.0; GitHub release `v2.0.0`.
