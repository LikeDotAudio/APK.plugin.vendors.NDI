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

use rumqttc::{Client, MqttOptions, QoS};
use std::time::Duration;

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

/// Open this crate's session for the vendor tree. NO LAST WILL: under the
/// runner the will is the runner's (`incoming/state = unavailable`), and a
/// second one here would be a second, non-contract liveness word.
pub fn connect(client_id: &str, host: &str, port: u16) -> (Client, rumqttc::Connection) {
    // Pid in the client id for the same reason the Cast agent does it: this may
    // run more than once at a time, and a shared client id has them evicting
    // each other mid-publish.
    let mut options = MqttOptions::new(format!("{client_id}-{}", std::process::id()), host, port);
    options.set_keep_alive(Duration::from_secs(30));
    if let Some((username, password)) = apkaudio_contracts::broker_auth::credentials() {
        options.set_credentials(username, password);
    }
    Client::new(options, 64)
}

/// Publish one source, retained, keyed by its D2 device id ([`crate::source_id`]).
pub fn publish_source(client: &Client, source: &NdiSource) {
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
        let _ = client.publish(
            format!("{base}/{key}"),
            QoS::AtLeastOnce,
            true,
            value.into_bytes(),
        );
    }
}

/// Mark a source offline without erasing what is known about it.
///
/// Identity survives so the source stays visible as a thing that exists and is
/// not answering. `seen_by` does NOT survive: a retained "mDNS" on a sender
/// that stopped announcing is the exact claim that sends somebody looking at
/// the wrong subnet.
pub fn publish_offline(client: &Client, id: &str) {
    let base = format!("{TOPIC_ROOT}/Source/{id}");
    const KEEP: [&str; 6] = ["full_name", "machine", "stream", "host", "port", "last_seen"];
    let _ = client.publish(format!("{base}/online"), QoS::AtLeastOnce, true, b"false".to_vec());
    for key in SOURCE_KEYS {
        if key == "online" || KEEP.contains(&key) {
            continue;
        }
        let _ = client.publish(format!("{base}/{key}"), QoS::AtLeastOnce, true, Vec::new());
    }
}

/// Delete a source from the retained tree entirely.
pub fn clear_source(client: &Client, id: &str) {
    let base = format!("{TOPIC_ROOT}/Source/{id}");
    for key in SOURCE_KEYS {
        let _ = client.publish(format!("{base}/{key}"), QoS::AtLeastOnce, true, Vec::new());
    }
}

/// Publish one discovery server's health, retained.
pub fn publish_server(client: &Client, health: &ServerHealth) {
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
        let _ = client.publish(
            format!("{base}/{key}"),
            QoS::AtLeastOnce,
            true,
            value.into_bytes(),
        );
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

}
