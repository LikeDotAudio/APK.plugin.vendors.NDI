// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `apkaudio-ndi` — finding NDI sources, and saying what a path can carry.
//!
//! Three tools over one library: [`access`] edits the Access Manager's config
//! file across a fleet, [`discovery`] finds sources that mDNS cannot reach, and
//! [`validate`] says whether a route can carry the stream somebody wants over it.
//!
//! It owns no wire format. NDI's stream protocol is proprietary and libndi is
//! not on this bench, so anything that needs a decoded frame is REFUSED rather
//! than estimated — [`validate::UNDETERMINED_WITHOUT_SDK`] is that list, and it
//! includes the embedded audio channel count.
//!
//! It has one caller since PLAN-3405.01: [`agent::run_discovery_agent`], the
//! standing watch `apk-ndi` runs on apk-plugin-runner in the shared plugin
//! image. The three command-line tools stay as they were.

pub mod access;
pub mod agent;
pub mod discovery;
pub mod mqtt;
pub mod self_test;
pub mod validate;

pub use agent::run_discovery_agent;

pub use access::{AccessConfig, Drift, Policy};
pub use discovery::{DiscoveryServer, NdiSource, Seen, ServerHealth};
pub use validate::{Class, Finding, Format, PathCheck, Severity, Verdict};

/// The bus token, and the `{protocol}` of every device id and presence
/// document this crate derives.
pub const PROTO: &str = "ndi";

/// One source as the contract's [`Sighting`](apkaudio_contracts::device_publish::Sighting).
///
/// IDENTITY IS THE NDI NAME (RP-12, LOOSE-sdk-plugin-ndi). NDI has no serial;
/// its protocol-native address is the source name — `MACHINE (Stream)`, unique
/// on a network by NDI's own rule, and what a receiver connects BY. So the
/// name is the sighting's address and D2 derives `ndi:{name}` from it, never
/// the IP the source happens to answer on today. A source found only by a
/// unicast sweep has no name yet, so its "name" is `host:port`
/// ([`NdiSource::from_endpoint`]) until mDNS supplies the real one.
pub fn source_sighting(source: &NdiSource) -> apkaudio_contracts::device_publish::Sighting {
    apkaudio_contracts::device_publish::Sighting::new(PROTO, &source.full_name)
        .class("Video Source")
        .notes(&format!(
            "{} @ {}:{}, seen by {}",
            if source.stream.is_empty() { &source.machine } else { &source.stream },
            source.host,
            source.port,
            source.seen_by.label()
        ))
}

/// The D2 device id of a source — the key of its retained tree, of its
/// presence document and of its departure. NDI names are free text and carry
/// the MQTT separator (`STUDIO-PC (Cam 1 // ISO)`); D2's key charset
/// (`[A-Za-z0-9._:-]`) is one address-class topic level by construction.
pub fn source_id(source: &NdiSource) -> String {
    source_sighting(source).device_id()
}

/// Seconds since the epoch, for the `last_seen` a retained record carries.
///
/// A retained value with no time on it cannot be told from a live one, which is
/// the whole failure mode a vendor tree has: a source that was unplugged an
/// hour ago still reads as present.
pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
