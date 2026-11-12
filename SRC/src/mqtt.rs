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

/// Root of this crate's retained tree — the contract's
/// (`apkaudio_contracts::vendors_ndi`, schema version
/// [`vendors_ndi::SCHEMA_VERSION`], vectors `contracts/vectors/vendors_ndi.json`).
pub use apkaudio_contracts::vendors_ndi::TOPIC_ROOT;
use apkaudio_contracts::vendors_ndi;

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
pub use apkaudio_contracts::vendors_ndi::SOURCE_KEYS;

/// Every field published per configured discovery server.
pub use apkaudio_contracts::vendors_ndi::SERVER_KEYS;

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
        apk_plugin_runner::loopback::published(self.client.publish(topic, QoS::AtLeastOnce, retain, payload).is_ok());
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
                    apk_plugin_runner::loopback::published(client.try_publish(topic, QoS::AtLeastOnce, retain, payload).is_ok());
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

/// Say `payload` at the contract's `Source/{id}/{key}` — or, for an id the
/// contract refuses (it cannot: `source_id` is a D2 address), say why once.
fn put_source(client: &impl Sink, id: &str, key: &str, payload: Vec<u8>) {
    match vendors_ndi::source_field(id, key) {
        Ok(topic) => client.put(topic, payload, true),
        Err(e) => apk_plugin_runner::elog!(warn, "⚠️  [NDI] source {id:?}: no topic for {key} — {e}"),
    }
}

/// Publish one source, retained, keyed by its D2 device id ([`crate::source_id`]).
pub fn publish_source(client: &impl Sink, source: &NdiSource) {
    let id = crate::source_id(source);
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
        put_source(client, &id, key, value.into_bytes());
    }
}

/// Mark a source offline without erasing what is known about it.
///
/// Identity survives (the contract's [`vendors_ndi::OFFLINE_KEEPS`]) so the
/// source stays visible as a thing that exists and is not answering.
/// `seen_by` does NOT survive: a retained "mDNS" on a sender that stopped
/// announcing is the exact claim that sends somebody looking at the wrong
/// subnet.
pub fn publish_offline(client: &impl Sink, id: &str) {
    put_source(client, id, "online", b"false".to_vec());
    for key in SOURCE_KEYS {
        if key == "online" || vendors_ndi::OFFLINE_KEEPS.contains(&key) {
            continue;
        }
        put_source(client, id, key, Vec::new());
    }
}

/// Delete a source from the retained tree entirely.
pub fn clear_source(client: &impl Sink, id: &str) {
    for key in SOURCE_KEYS {
        put_source(client, id, key, Vec::new());
    }
}

/// Publish one discovery server's health, retained.
pub fn publish_server(client: &impl Sink, health: &ServerHealth) {
    let segment = vendors_ndi::server_segment(&health.server.host, health.server.port);
    let values: [String; 5] = [
        health.reachable.to_string(),
        health.server.host.clone(),
        health.server.port.to_string(),
        health.rtt_ms.map(|ms| format!("{ms:.1}")).unwrap_or_default(),
        crate::now_unix().to_string(),
    ];
    for (key, value) in SERVER_KEYS.iter().zip(values) {
        match vendors_ndi::server_field(&segment, key) {
            Ok(topic) => client.put(topic, value.into_bytes(), true),
            Err(e) => apk_plugin_runner::elog!(warn, "⚠️  [NDI] server {segment:?}: no topic for {key} — {e}"),
        }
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
        let keep = vendors_ndi::OFFLINE_KEEPS;
        for key in keep {
            assert!(SOURCE_KEYS.contains(&key), "{key} is kept but never published");
        }
        assert!(SOURCE_KEYS.contains(&"seen_by"));
        assert!(!keep.contains(&"seen_by"), "a stale seen_by sends people to the wrong subnet");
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

    /// THE CONTRACT'S TREE (contracts 4d8aa6d43): this crate's keys are the
    /// schema's, and the published topics match the vector file exactly.
    #[test]
    fn the_tree_is_the_contracts_vendors_ndi_schema() {
        // The vector file is the monorepo's (`contracts/vectors/`); read at run
        // time so a standalone checkout still builds, and said when absent.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../contracts/vectors/vendors_ndi.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            eprintln!("SKIPPED: no contracts/vectors/vendors_ndi.json beside this checkout");
            return;
        };
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let list = |k: &str| v[k].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(v["schemaVersion"], vendors_ndi::SCHEMA_VERSION);
        assert_eq!(list("sourceKeys"), SOURCE_KEYS);
        assert_eq!(list("serverKeys"), SERVER_KEYS);
        assert_eq!(list("offlineKeeps"), vendors_ndi::OFFLINE_KEEPS);
        let bus = Recorder::default();
        let health = ServerHealth { server: crate::discovery::DiscoveryServer::parse("10.0.0.2:5959"), reachable: true, rtt_ms: Some(1.0), error: None };
        publish_server(&bus, &health);
        assert_eq!(bus.0.borrow()[0].0, "APK.audio/System/Vendors/NDI/DiscoveryServer/10_0_0_2_5959/reachable");
    }
}
