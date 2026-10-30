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

/// Topic-safe name for a source, for the retained tree and for a table row.
///
/// NDI source names are free text and routinely carry the MQTT separator:
/// `STUDIO-PC (Cam 1 // ISO)` is a legal source name. The one sanitiser for the
/// whole namespace lives in the contracts crate; this is where this crate
/// reaches for it, so it cannot drift into a private opinion about what a topic
/// level may contain.
pub fn source_segment(source: &NdiSource) -> String {
    apkaudio_contracts::topics::sanitize_segment(&source.full_name)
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
