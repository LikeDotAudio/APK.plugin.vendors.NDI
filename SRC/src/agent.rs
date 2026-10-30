// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The standing NDI watch — what `ndi-discovery --publish` does once, done
//! every `interval_s` for as long as the container lives (PLAN-3405.01).
//!
//! Owns: one broker session with the `_agent/online` last will, the set of
//! sources seen on the previous pass, and the decision that a source which
//! stopped answering is marked offline. Must not: write anything outside
//! [`crate::mqtt::TOPIC_ROOT`] — the runner owns this module's config, status
//! and `incoming/api` under `System/Protocols/ndi`.
//!
//! ONE PASS: browse mDNS for `window_s`, sweep each `sweep` subnet, merge,
//! publish every source retained, mark every source from the last pass that is
//! not in this one offline, probe and publish every Discovery Server, tick the
//! runner. The pass is the unit of liveness: a pass that never finishes is a
//! missed tick, and the runner's watchdog exits the process for it.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::Value;

use crate::access::{self, AccessConfig};
use crate::discovery::{self, Cidr, DiscoveryServer, SWEEP_PORTS};
use crate::mqtt;
use crate::self_test::MODULE;

/// The compiled-in `config.ini`. Compiled in because the image holds binaries,
/// not source trees; `APK_PLUGIN_CONFIG` overlays a file on it, as the runner
/// does for the copy it publishes, so the two never disagree.
pub const CONFIG_INI: &str = include_str!("../config.ini");

/// Every `[ndi]` key this agent reads, read HERE and nowhere else.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub interval: Duration,
    pub window: Duration,
    pub timeout: Duration,
    pub servers: Vec<DiscoveryServer>,
    pub sweeps: Vec<Cidr>,
    pub workers: usize,
}

impl Settings {
    /// Parse the `[ndi]` section. Every key is required; a missing one is an
    /// error that names it, never a default chosen here.
    pub fn from_ini(text: &str) -> Result<Self, String> {
        let config = apk_plugin_runner::ini_to_json(text);
        let section = config
            .as_object()
            .and_then(|s| s.iter().find(|(name, _)| name.eq_ignore_ascii_case(MODULE)))
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        const KEYS: [&str; 6] = ["interval_s", "window_s", "timeout_ms", "servers", "sweep", "workers"];
        let missing: Vec<&str> = KEYS.iter().copied().filter(|k| section.get(*k).and_then(Value::as_str).is_none()).collect();
        if !missing.is_empty() {
            return Err(format!("[{MODULE}] is missing {}", missing.join(", ")));
        }
        let v = |k: &str| section.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
        let number = |k: &str| -> Result<f64, String> {
            v(k).parse::<f64>().map_err(|_| format!("[{MODULE}] {k} = {:?} is not a number", v(k)))
        };
        let list = |k: &str| -> Vec<String> {
            v(k).split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
        };
        let interval = number("interval_s")?;
        if interval <= 0.0 {
            return Err(format!("[{MODULE}] interval_s must be above 0"));
        }
        Ok(Settings {
            interval: Duration::from_secs_f64(interval),
            window: Duration::from_secs_f64(number("window_s")?.max(0.0)),
            timeout: Duration::from_millis(number("timeout_ms")?.max(1.0) as u64),
            servers: list("servers").iter().map(|raw| DiscoveryServer::parse(raw)).collect(),
            sweeps: list("sweep").iter().map(|raw| Cidr::parse(raw)).collect::<Result<_, _>>()?,
            workers: (number("workers")? as usize).max(1),
        })
    }

    /// The compiled-in config with `APK_PLUGIN_CONFIG`'s file laid over it.
    pub fn load() -> Result<Self, String> {
        let overlay = std::env::var("APK_PLUGIN_CONFIG").ok().and_then(|p| std::fs::read_to_string(p).ok());
        Self::from_ini(&format!("{CONFIG_INI}\n{}", overlay.unwrap_or_default()))
    }

    /// The servers to probe this pass: the configured ones, else whatever the
    /// Access Manager config on this machine names (re-read every pass, so an
    /// edit to it is seen without a restart).
    fn servers_now(&self) -> Vec<DiscoveryServer> {
        if !self.servers.is_empty() {
            return self.servers.clone();
        }
        access::find_config()
            .and_then(|path| AccessConfig::load(&path).ok())
            .map(|cfg| cfg.discovery_servers().iter().map(|raw| DiscoveryServer::parse(raw)).collect())
            .unwrap_or_default()
    }
}

/// The runner's entry point: blocks for the life of the process.
///
/// Returns only when the config does not load, which the runner reports as an
/// agent that returned and exits non-zero — a container that restarts naming
/// the key is the honest outcome of a broken config.ini.
pub fn run_discovery_agent(mqtt_host: &str, mqtt_port: u16) {
    let settings = match Settings::load() {
        Ok(s) => s,
        Err(why) => {
            eprintln!("🛑 [{MODULE}] config: {why}");
            return;
        }
    };
    let (client, mut connection) = mqtt::connect("apk-ndi", mqtt_host, mqtt_port);

    // rumqttc writes on this iterator, so it runs on its own thread for the life
    // of the process. On every (re)connect the agent says it is online again:
    // the broker published the will's `false` when the last session dropped.
    // try_publish, because this thread is the one that drains the request
    // queue — a blocking publish here could wait on itself.
    let online = client.clone();
    std::thread::spawn(move || {
        for event in connection.iter() {
            match event {
                Ok(rumqttc::Event::Incoming(rumqttc::Packet::ConnAck(_))) => {
                    let _ = online.try_publish(mqtt::AGENT_ONLINE_TOPIC, rumqttc::QoS::AtLeastOnce, true, b"true".to_vec());
                }
                Ok(_) => {}
                Err(e) => {
                    eprintln!("⚠️ [{MODULE}] broker: {e}");
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        }
    });

    let mut previous: BTreeSet<String> = BTreeSet::new();
    loop {
        apk_plugin_runner::tick();
        previous = one_pass(&client, &settings, &previous);
        apk_plugin_runner::tick();
        std::thread::sleep(settings.interval);
    }
}

/// Browse, sweep, publish, mark the departed offline, probe the servers.
/// Returns the source segments seen this pass.
fn one_pass(client: &rumqttc::Client, settings: &Settings, previous: &BTreeSet<String>) -> BTreeSet<String> {
    let mdns = discovery::browse_mdns(settings.window).unwrap_or_else(|e| {
        eprintln!("⚠️ [{MODULE}] {e}");
        Vec::new()
    });
    let mut swept = Vec::new();
    for cidr in &settings.sweeps {
        match discovery::sweep(cidr, &SWEEP_PORTS, settings.timeout, settings.workers) {
            Ok(found) => swept.extend(found),
            Err(e) => eprintln!("⚠️ [{MODULE}] sweep: {e}"),
        }
    }
    let sources = discovery::merge(mdns, swept);
    let seen: BTreeSet<String> = sources.iter().map(crate::source_segment).collect();
    for source in &sources {
        mqtt::publish_source(client, source);
    }
    for gone in departed(previous, &seen) {
        mqtt::publish_offline(client, &gone);
    }
    for server in settings.servers_now() {
        mqtt::publish_server(client, &server.probe(settings.timeout));
    }
    seen
}

/// The sources the last pass saw and this one did not.
fn departed(previous: &BTreeSet<String>, now: &BTreeSet<String>) -> Vec<String> {
    previous.difference(now).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_compiled_in_config_loads() {
        let s = Settings::from_ini(CONFIG_INI).expect("config.ini parses");
        assert!(s.interval < Duration::from_secs(120), "a pass must tick inside the runner's stall window");
        assert!(s.servers.is_empty() && s.sweeps.is_empty());
    }

    #[test]
    fn a_missing_key_is_named_not_defaulted() {
        let err = Settings::from_ini("[ndi]\ninterval_s = 30\n").unwrap_err();
        assert!(err.contains("window_s") && err.contains("servers"), "{err}");
    }

    #[test]
    fn lists_parse_and_a_wide_sweep_is_left_to_the_guard() {
        let s = Settings::from_ini(
            "[ndi]\ninterval_s = 5\nwindow_s = 1\ntimeout_ms = 100\nservers = a, b:6000\nsweep = 10.0.0.0/24\nworkers = 8\n",
        )
        .unwrap();
        assert_eq!(s.servers, vec![DiscoveryServer::parse("a"), DiscoveryServer::parse("b:6000")]);
        assert_eq!(s.sweeps.len(), 1);
    }

    #[test]
    fn a_source_that_left_is_marked_and_one_that_stayed_is_not() {
        let before: BTreeSet<String> = ["A", "B"].iter().map(|s| s.to_string()).collect();
        let now: BTreeSet<String> = ["B", "C"].iter().map(|s| s.to_string()).collect();
        assert_eq!(departed(&before, &now), vec!["A".to_string()]);
    }
}
