// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apk-ndi` — the standing NDI watch as its own container (PLAN-3405.01):
//! `agent::run_discovery_agent` on apk-plugin-runner, which adds the config
//! publish, the last will, the self test, `incoming/api` and the watchdog.
//! The three command-line tools (`ndi-access`, `ndi-discovery`,
//! `ndi-validate`) are unchanged and ship in the same image.

apk_plugin_runner::main!(token = "ndi", lib = apkaudio_ndi, run = [run_discovery_agent]);
