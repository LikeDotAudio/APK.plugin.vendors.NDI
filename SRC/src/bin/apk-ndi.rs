// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apk-ndi` — the standing NDI watch as its own container (PLAN-3405.01):
//! `agent::run_discovery_agent` on apk-plugin-runner, which adds the config
//! publish, the last will, the self test, `incoming/api` and the watchdog.
//! The three command-line tools (`ndi-access`, `ndi-discovery`,
//! `ndi-validate`) are unchanged and ship in the same image.
//!
//! `manifest = "agent.toml"` (ROAD-3472): the manifest is compiled in, and the
//! runner serves `GET /status` / `GET /telemetry` on 127.0.0.1:8202 — `running`
//! until the first NDI answer, `serving` after.

apk_plugin_runner::main!(token = "ndi", lib = apkaudio_ndi, run = [run_discovery_agent], manifest = "agent.toml");
