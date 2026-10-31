// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The standing NDI watch — what `ndi-discovery --publish` does once, done
//! every `interval_s` for as long as the container lives (PLAN-3405.01).
//!
//! Owns: one broker session for the vendor tree (no will of its own — the
//! runner's `incoming/state = unavailable` is the will), the set of sources
//! seen on the previous pass, and the decision that a source which stopped
//! answering is marked offline. Writes: the vendor tree under
//! [`crate::mqtt::TOPIC_ROOT`], this agent's account of itself as
//! `AgentReport` (`listening` / `partial` / `unavailable`, token `ndi`) on
//! every CONNACK and after every pass, and each source's presence through the
//! runner (`presence::seen` / `gone`, `presence_protocols = ndi`), so the
//! sources land at `APK.audio/Discovery/ndi/{id}` like every other hunter's.
//! The runner owns this module's config, status and `incoming/api`.
//!
//! ONE PASS: browse mDNS for `window_s`, sweep each `sweep` subnet, merge,
//! publish every source retained and say it seen, mark every source from the
//! last pass that is not in this one offline and gone, probe and publish
//! every Discovery Server, state the agent, tick the runner.
//!
//! The session is drained by `broker_backoff::drain`, so a refused or absent
//! broker is paced and said once rather than retried on a fixed 2 s sleep. The pass is the unit of liveness: a pass that never finishes is a
//! missed tick, and the runner's watchdog exits the process for it.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use apkaudio_contracts::agent_state::AgentReport;
use apkaudio_contracts::topics::TopicError;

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

    // This agent's account of itself, kept in hand: restated on every CONNACK
    // (a broker restart forgets nothing retained, but a fresh broker does) and
    // replaced after every pass. Until the first pass ends it says what it is
    // about to do.
    let state: Arc<Mutex<Vec<(String, Vec<u8>, bool)>>> = Arc::new(Mutex::new(publications_of(
        AgentReport::listening(crate::PROTO, "starting the first pass"),
    )));

    // rumqttc writes on this iterator, so it runs on its own thread for the
    // life of the process, paced by the contract's backoff. try_publish,
    // because this thread is the one that drains the request queue — a
    // blocking publish here could wait on itself.
    let restater = client.clone();
    let connack_state = Arc::clone(&state);
    std::thread::spawn(move || {
        apkaudio_contracts::broker_backoff::drain(
            crate::PROTO,
            connection.iter(),
            |e| matches!(e, rumqttc::ConnectionError::ConnectionRefused(_)),
            |event| {
                if let rumqttc::Event::Incoming(rumqttc::Packet::ConnAck(_)) = event {
                    let entries = connack_state.lock().map(|g| g.clone()).unwrap_or_default();
                    for (topic, payload, retain) in entries {
                        let _ = restater.try_publish(topic, rumqttc::QoS::AtLeastOnce, retain, payload);
                    }
                }
            },
        );
    });

    let mut previous: BTreeSet<String> = BTreeSet::new();
    loop {
        apk_plugin_runner::tick();
        let (seen, report) = one_pass(&client, &settings, &previous);
        previous = seen;
        let entries = publications_of(report);
        for (topic, payload, retain) in &entries {
            let _ = client.publish(topic.clone(), rumqttc::QoS::AtLeastOnce, *retain, payload.clone());
        }
        if let Ok(mut held) = state.lock() {
            *held = entries;
        }
        apk_plugin_runner::tick();
        std::thread::sleep(settings.interval);
    }
}

/// An account's publications, or none (with a line) when the token is refused
/// — `ndi` is a literal segment, so that is unreachable in practice.
fn publications_of(account: Result<AgentReport, TopicError>) -> Vec<(String, Vec<u8>, bool)> {
    match account.and_then(|a| a.publications()) {
        Ok(entries) => entries,
        Err(e) => {
            eprintln!("⚠️ [{MODULE}] agent state not stated: {e}");
            Vec::new()
        }
    }
}

/// What a pass amounts to, in `AGENT_STATES` words: `unavailable` when it
/// could look nowhere (mDNS refused and no sweep ran clean), `partial` when one
/// of its looks failed, `listening` when every one it was asked to make worked.
fn pass_report(sources: usize, mdns_error: Option<&str>, sweeps_ok: usize, sweep_errors: &[String]) -> Result<AgentReport, TopicError> {
    let mut failed: Vec<String> = Vec::new();
    if let Some(e) = mdns_error {
        failed.push(format!("mDNS: {e}"));
    }
    failed.extend(sweep_errors.iter().map(|e| format!("sweep: {e}")));
    let looked = if mdns_error.is_none() { 1 } else { 0 } + sweeps_ok;
    if looked == 0 {
        return AgentReport::unavailable(crate::PROTO, &failed.join("; "));
    }
    let detail = format!("{sources} source(s) via mDNS _ndi._tcp{}", if sweeps_ok > 0 { format!(" + {sweeps_ok} sweep(s)") } else { String::new() });
    if failed.is_empty() {
        AgentReport::listening(crate::PROTO, &detail)
    } else {
        AgentReport::partial(crate::PROTO, &format!("{detail}; {}", failed.join("; ")))
    }
}

/// Browse, sweep, publish, mark the departed offline, probe the servers.
/// Returns the source ids seen this pass and the pass's account of itself.
fn one_pass(client: &rumqttc::Client, settings: &Settings, previous: &BTreeSet<String>) -> (BTreeSet<String>, Result<AgentReport, TopicError>) {
    let (mdns, mdns_error) = match discovery::browse_mdns(settings.window) {
        Ok(found) => (found, None),
        Err(e) => {
            eprintln!("⚠️ [{MODULE}] {e}");
            (Vec::new(), Some(e.to_string()))
        }
    };
    let mut swept = Vec::new();
    let (mut sweeps_ok, mut sweep_errors) = (0usize, Vec::new());
    for cidr in &settings.sweeps {
        match discovery::sweep(cidr, &SWEEP_PORTS, settings.timeout, settings.workers) {
            Ok(found) => {
                sweeps_ok += 1;
                swept.extend(found);
            }
            Err(e) => {
                eprintln!("⚠️ [{MODULE}] sweep: {e}");
                sweep_errors.push(e.to_string());
            }
        }
    }
    let sources = discovery::merge(mdns, swept);
    let seen: BTreeSet<String> = sources.iter().map(crate::source_id).collect();
    for source in &sources {
        mqtt::publish_source(client, source);
        // Presence by the contract: the runner's tracker publishes
        // `APK.audio/Discovery/ndi/{id}` (RP-11).
        apk_plugin_runner::presence::seen(&crate::source_sighting(source), None);
    }
    for gone in departed(previous, &seen) {
        mqtt::publish_offline(client, &gone);
        apk_plugin_runner::presence::gone(&gone);
    }
    for server in settings.servers_now() {
        mqtt::publish_server(client, &server.probe(settings.timeout));
    }
    let report = pass_report(sources.len(), mdns_error.as_deref(), sweeps_ok, &sweep_errors);
    (seen, report)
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
    fn a_pass_is_stated_in_agent_state_words() {
        use apkaudio_contracts::agent_state::AgentState;
        assert_eq!(pass_report(2, None, 0, &[]).unwrap().state(), AgentState::Listening);
        assert_eq!(pass_report(0, Some("no multicast"), 1, &[]).unwrap().state(), AgentState::Partial);
        assert_eq!(pass_report(1, None, 0, &["too wide".into()]).unwrap().state(), AgentState::Partial);
        assert_eq!(pass_report(0, Some("no multicast"), 0, &[]).unwrap().state(), AgentState::Unavailable);
        assert_eq!(pass_report(0, Some("no multicast"), 0, &["refused".into()]).unwrap().state(), AgentState::Unavailable);
    }

    #[test]
    fn presence_is_declared_for_the_runner() {
        let config = apk_plugin_runner::ini_to_json(CONFIG_INI);
        let ndi = &config["ndi"];
        assert_eq!(ndi["presence_protocols"].as_str().map(str::trim), Some("ndi"));
        let after: u64 = ndi["presence_inactive_after_s"].as_str().unwrap().trim().parse().unwrap();
        let s = Settings::from_ini(CONFIG_INI).unwrap();
        assert!(Duration::from_secs(after) > s.interval * 2, "a source must survive a missed pass");
    }

    #[test]
    fn a_source_that_left_is_marked_and_one_that_stayed_is_not() {
        let before: BTreeSet<String> = ["A", "B"].iter().map(|s| s.to_string()).collect();
        let now: BTreeSet<String> = ["B", "C"].iter().map(|s| s.to_string()).collect();
        assert_eq!(departed(&before, &now), vec!["A".to_string()]);
    }
}
