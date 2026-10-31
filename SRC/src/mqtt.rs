// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The bus face: what is on the network, and whether the path can carry it.
//!
//! Under `System/Vendors/NDI/` and deliberately not under `System/Protocols/`.
//! This is research by `Vendors/README.md`'s own rule — no lane, no caller —
//! and a research agent that publishes into a shipping subtree is a second
//! writer clearing another agent's retained keys.
//!
//! Every optional field publishes as an EMPTY retained payload when it is
//! absent, because retained state is the database: skip a key once and the old
//! value stays on the bus forever, attached to a source that is not there.

use apk_plugin_runner::session::Session;
use rumqttc::{Client, Event, Packet, QoS};

use crate::discovery::{NdiSource, ServerHealth};

/// Root of this crate's retained tree.
pub const TOPIC_ROOT: &str = "APK.audio/System/Vendors/NDI";

// `AGENT_ONLINE_TOPIC` (`…/NDI/_agent/online`, true/false, with its own Last
// Will) WAS HERE. The agent's liveness is the contract's now (RP-10,
// LOOSE-sdk-plugin-ndi): `AgentReport` under the token `ndi`, and the will is
// the runner's `unavailable` on `System/Protocols/ndi/incoming/state`. A
// subscriber reading `unavailable` there should treat the tree below as stale.

/// Every field published per source, in the order a table would show them.
///
/// Named here as well as written in [`publish_source`] so [`clear_source`] can
/// delete exactly the set that was published. A source that goes away must
/// leave nothing behind, and a hand-maintained second list drifts.
pub const SOURCE_KEYS: [&str; 10] = [
    "online",
    "full_name",
    "machine",
    "stream",
    "host",
    "addresses",
    "port",
    "groups",
    "seen_by",
    "last_seen",
];

/// Every field published per configured discovery server.
pub const SERVER_KEYS: [&str; 5] = ["reachable", "host", "port", "rtt_ms", "last_seen"];

/// Where this crate's retained statements go. Everything that publishes takes
/// a `&impl Sink`, so `rumqttc` stays inside this module (the adapter) and a
/// test can record exactly what is published.
pub trait Sink {
    /// Publish `payload` at `topic`, QoS 1, retained when `retain`.
    fn put(&self, topic: String, payload: Vec<u8>, retain: bool);
}

/// An agent's statements: `(topic, payload, retain)`, as `AgentReport` gives them.
pub type Statements = Vec<(String, Vec<u8>, bool)>;

/// This crate's broker session — the runner's [`Session`] (client id unique
/// per node and process, credentials, keep-alive, backoff-paced drain), never
/// a hand-built `MqttOptions`. NO LAST WILL: under the runner the will is the
/// runner's (`incoming/state = unavailable`), and a second one here would be a
/// second, non-contract liveness word.
#[derive(Clone)]
pub struct Bus {
    client: Client,
}

impl Sink for Bus {
    fn put(&self, topic: String, payload: Vec<u8>, retain: bool) {
        let _ = self.client.publish(topic, QoS::AtLeastOnce, retain, payload);
    }
}

impl Bus {
    /// The standing agent's session. On every CONNACK `held()` is said again
    /// (a fresh broker has forgotten the retained account), from the drain
    /// thread and so with `try_publish` — that thread is the one emptying the
    /// queue, and a waiting publish there could wait on itself.
    pub fn agent(host: &str, port: u16, held: impl Fn() -> Statements + Send + 'static) -> Bus {
        let slot: std::sync::Arc<std::sync::OnceLock<Client>> = Default::default();
        let on_connack = slot.clone();
        let client = Session::new(crate::PROTO, "discovery").to(host, port).spawn_drained_with(move |event| {
            if let Event::Incoming(Packet::ConnAck(_)) = event
                && let Some(client) = on_connack.get()
            {
                for (topic, payload, retain) in held() {
                    let _ = client.try_publish(topic, QoS::AtLeastOnce, retain, payload);
                }
            }
        });
        let _ = slot.set(client.clone());
        Bus { client }
    }

    /// A one-shot session (`ndi-discovery --publish`): `publish` on it, then
    /// disconnect and drive the connection until it drains — rumqttc does the
    /// writing on that iterator, so returning without it publishes nothing.
    pub fn once(host: &str, port: u16, publish: impl FnOnce(&Bus)) {
        let (client, mut connection) = Session::new(crate::PROTO, "cli").to(host, port).connect();
        let bus = Bus { client };
        publish(&bus);
        let _ = bus.client.disconnect();
        for event in connection.iter() {
            if event.is_err() {
                break;
            }
        }
    }

    /// Say this agent's account (`AgentReport` publications) with each entry's
    /// own retain flag.
    pub fn state(&self, entries: &[(String, Vec<u8>, bool)]) {
        for (topic, payload, retain) in entries {
            self.put(topic.clone(), payload.clone(), *retain);
        }
    }
}

/// Publish one source, retained, keyed by its D2 device id ([`crate::source_id`]).
pub fn publish_source(client: &impl Sink, source: &NdiSource) {
    let id = crate::source_id(source);
    let base = format!("{TOPIC_ROOT}/Source/{id}");
    let values: [String; 10] = [
        "true".to_string(),
        source.full_name.clone(),
        source.machine.clone(),
        source.stream.clone(),
        source.host.clone(),
        source.addresses.join(","),
        source.port.to_string(),
        source.groups.join(","),
        source.seen_by.label().to_string(),
        crate::now_unix().to_string(),
    ];
    for (key, value) in SOURCE_KEYS.iter().zip(values) {
        client.put(format!("{base}/{key}"), value.into_bytes(), true);
    }
}

/// Mark a source offline without erasing what is known about it.
///
/// Identity survives so the source stays visible as a thing that exists and is
/// not answering. `seen_by` does NOT survive: a retained "mDNS" on a sender
/// that stopped announcing is the exact claim that sends somebody looking at
/// the wrong subnet.
pub fn publish_offline(client: &impl Sink, id: &str) {
    let base = format!("{TOPIC_ROOT}/Source/{id}");
    const KEEP: [&str; 6] = ["full_name", "machine", "stream", "host", "port", "last_seen"];
    client.put(format!("{base}/online"), b"false".to_vec(), true);
    for key in SOURCE_KEYS {
        if key == "online" || KEEP.contains(&key) {
            continue;
        }
        client.put(format!("{base}/{key}"), Vec::new(), true);
    }
}

/// Delete a source from the retained tree entirely.
pub fn clear_source(client: &impl Sink, id: &str) {
    let base = format!("{TOPIC_ROOT}/Source/{id}");
    for key in SOURCE_KEYS {
        client.put(format!("{base}/{key}"), Vec::new(), true);
    }
}

/// Publish one discovery server's health, retained.
pub fn publish_server(client: &impl Sink, health: &ServerHealth) {
    let segment = apkaudio_contracts::topics::sanitize_segment(&format!(
        "{}_{}",
        health.server.host, health.server.port
    ));
    let base = format!("{TOPIC_ROOT}/DiscoveryServer/{segment}");
    let values: [String; 5] = [
        health.reachable.to_string(),
        health.server.host.clone(),
        health.server.port.to_string(),
        health.rtt_ms.map(|ms| format!("{ms:.1}")).unwrap_or_default(),
        crate::now_unix().to_string(),
    ];
    for (key, value) in SERVER_KEYS.iter().zip(values) {
        client.put(format!("{base}/{key}"), value.into_bytes(), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::Seen;

    fn source(name: &str) -> NdiSource {
        NdiSource {
            full_name: name.into(),
            machine: "STUDIO".into(),
            stream: "Cam 1".into(),
            host: "10.0.0.5".into(),
            addresses: vec!["10.0.0.5".into()],
            port: 5961,
            groups: vec!["Cameras".into()],
            seen_by: Seen::Mdns,
        }
    }

    /// A source name with the separator in it must not become two topic levels.
    #[test]
    fn a_slash_in_a_source_name_cannot_open_a_topic_level() {
        let id = crate::source_id(&source("STUDIO (Cam 1 // ISO)"));
        assert!(!id.contains('/'), "{id}");
        assert!(!id.contains(' '), "{id}");
        assert!(apkaudio_contracts::topics::is_address(&id), "{id}");
    }

    /// The key is the contract's D2 id of the NDI name, not a private spelling.
    #[test]
    fn a_source_is_keyed_by_its_contract_device_id() {
        let s = source("STUDIO (Cam 1)");
        assert_eq!(
            crate::source_id(&s),
            apkaudio_contracts::identity::device_id_for("ndi", None, Some("STUDIO (Cam 1)"), Some(""), Some(""))
        );
        assert!(crate::source_id(&s).starts_with("ndi:"));
        // The same name on a new IP is the same source.
        let mut moved = s.clone();
        moved.host = "10.0.0.99".into();
        moved.addresses = vec!["10.0.0.99".into()];
        assert_eq!(crate::source_id(&moved), crate::source_id(&s));
    }

    /// Everything published must be deletable, or a source that leaves stays.
    #[test]
    fn offline_keeps_identity_and_clears_every_other_key() {
        const KEEP: [&str; 6] = ["full_name", "machine", "stream", "host", "port", "last_seen"];
        for key in KEEP {
            assert!(SOURCE_KEYS.contains(&key), "{key} is kept but never published");
        }
        assert!(SOURCE_KEYS.contains(&"seen_by"));
        assert!(!KEEP.contains(&"seen_by"), "a stale seen_by sends people to the wrong subnet");
    }

    /// What a publish function actually puts on the bus.
    #[derive(Default)]
    struct Recorder(std::cell::RefCell<Vec<(String, Vec<u8>, bool)>>);
    impl Sink for Recorder {
        fn put(&self, topic: String, payload: Vec<u8>, retain: bool) {
            self.0.borrow_mut().push((topic, payload, retain));
        }
    }

    /// THE PUBLISHED SOURCE (audit 2026-10-30): exactly the SOURCE_KEYS leaves
    /// under `Vendors/NDI/Source/{id}/`, all retained, with these values.
    #[test]
    fn a_source_publishes_exactly_its_keys_retained() {
        let bus = Recorder::default();
        let s = source("STUDIO (Cam 1)");
        publish_source(&bus, &s);
        let base = format!("{TOPIC_ROOT}/Source/{}", crate::source_id(&s));
        let said = bus.0.borrow();
        let topics: Vec<String> = said.iter().map(|(t, _, _)| t.clone()).collect();
        assert_eq!(topics, SOURCE_KEYS.iter().map(|k| format!("{base}/{k}")).collect::<Vec<_>>());
        assert!(said.iter().all(|(_, _, retain)| *retain), "the vendor tree is retained state");
        let value = |k: &str| {
            let (_, v, _) = said.iter().find(|(t, _, _)| t.ends_with(&format!("/{k}"))).unwrap();
            String::from_utf8(v.clone()).unwrap()
        };
        assert_eq!(value("online"), "true");
        assert_eq!(value("full_name"), "STUDIO (Cam 1)");
        assert_eq!(value("addresses"), "10.0.0.5");
        assert_eq!(value("port"), "5961");
        assert_eq!(value("groups"), "Cameras");
        assert_eq!(value("seen_by"), s.seen_by.label());
    }

    /// Offline says `online = false` and empties every non-identity key; a
    /// clear empties all of them — the same topic set the source published.
    #[test]
    fn offline_and_clear_touch_only_the_published_set() {
        let bus = Recorder::default();
        publish_offline(&bus, "ndi:x");
        let said = bus.0.borrow().clone();
        let base = format!("{TOPIC_ROOT}/Source/ndi:x");
        assert_eq!(said[0], (format!("{base}/online"), b"false".to_vec(), true));
        for (topic, payload, retain) in &said[1..] {
            assert!(payload.is_empty() && *retain, "{topic}");
        }
        let emptied: Vec<&str> = said[1..].iter().map(|(t, _, _)| t.rsplit('/').next().unwrap()).collect();
        assert_eq!(emptied, ["addresses", "groups", "seen_by"]);

        bus.0.borrow_mut().clear();
        clear_source(&bus, "ndi:x");
        let cleared: Vec<String> = bus.0.borrow().iter().map(|(t, p, r)| {
            assert!(p.is_empty() && *r);
            t.clone()
        }).collect();
        assert_eq!(cleared, SOURCE_KEYS.iter().map(|k| format!("{base}/{k}")).collect::<Vec<_>>());
    }

    #[test]
    fn a_server_publishes_exactly_its_keys() {
        let bus = Recorder::default();
        let health = ServerHealth { server: crate::discovery::DiscoveryServer::parse("10.0.0.2"), reachable: false, rtt_ms: None, error: None };
        publish_server(&bus, &health);
        let said = bus.0.borrow();
        let keys: Vec<&str> = said.iter().map(|(t, _, _)| t.rsplit('/').next().unwrap()).collect();
        assert_eq!(keys, SERVER_KEYS);
        assert!(said.iter().all(|(t, _, r)| *r && t.starts_with(&format!("{TOPIC_ROOT}/DiscoveryServer/"))));
        // An unmeasured RTT is an empty retained value, not a stale number.
        assert!(said[3].1.is_empty());
    }
}
