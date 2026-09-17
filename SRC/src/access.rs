// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The Access Manager's config file, edited as a fleet rather than a machine.
//!
//! NDI's own Access Manager is a dialog on one box. What it writes is
//! `ndi-config.v1.json`, and the thing that actually goes wrong in a routed
//! plant is that thirty boxes each have their own copy and four of them differ.
//! So this reads the file, reports it, DIFFS it against a declared policy, and
//! writes the difference back — the same three verbs the GUI cannot do at all.

use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The file every NDI runtime since v4 reads its settings out of.
pub const CONFIG_FILENAME: &str = "ndi-config.v1.json";

/// The dotted keys this crate understands, and where each one lives.
///
/// Spelled once, here, because four of them are read by two modules and a
/// second spelling is how a config edit silently stops taking effect.
pub const KEY_MACHINE_NAME: &str = "ndi.machinename";
pub const KEY_DISCOVERY: &str = "ndi.networks.discovery";
pub const KEY_EXTRA_IPS: &str = "ndi.networks.ips";
pub const KEY_SEND_GROUPS: &str = "ndi.groups.send";
pub const KEY_RECV_GROUPS: &str = "ndi.groups.recv";
pub const KEY_MULTICAST_SEND: &str = "ndi.multicast.send.enable";
pub const KEY_MULTICAST_RECV: &str = "ndi.multicast.recv.enable";
pub const KEY_UNICAST_SEND: &str = "ndi.unicast.send.enable";
pub const KEY_RUDP_SEND: &str = "ndi.rudp.send.enable";
pub const KEY_TCP_SEND: &str = "ndi.tcp.send.enable";

/// Every list-valued key, in the order a report prints them.
pub const LIST_KEYS: [&str; 4] = [
    KEY_DISCOVERY,
    KEY_EXTRA_IPS,
    KEY_SEND_GROUPS,
    KEY_RECV_GROUPS,
];

/// Every boolean transport switch, in the order a report prints them.
pub const FLAG_KEYS: [&str; 5] = [
    KEY_MULTICAST_SEND,
    KEY_MULTICAST_RECV,
    KEY_UNICAST_SEND,
    KEY_RUDP_SEND,
    KEY_TCP_SEND,
];

/// The group every source is in when nobody has said otherwise.
pub const DEFAULT_GROUP: &str = "Public";

/// One machine's `ndi-config.v1.json`, held as the document it actually is.
///
/// NOT a derived struct, and that is the whole design. This file belongs to a
/// vendor runtime that adds keys between releases and to whoever last opened
/// the Access Manager dialog; a typed struct round-trips it by DELETING every
/// key it was not compiled to know about. So the document is kept whole and the
/// typed accessors reach into it, which means a write from this tool changes
/// exactly the keys it was asked to change and nothing else.
#[derive(Clone, Debug)]
pub struct AccessConfig {
    path: Option<PathBuf>,
    root: Value,
}

impl AccessConfig {
    /// An empty config — `{}` — for a machine that has never run the dialog.
    pub fn empty() -> Self {
        AccessConfig { path: None, root: Value::Object(Map::new()) }
    }

    /// Read one config file.
    ///
    /// A file that is not there is an ERROR, not an empty config. "The Access
    /// Manager has never been opened on this box" and "I looked in the wrong
    /// place" produce the same empty report otherwise, and they have entirely
    /// different fixes.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let root: Value = serde_json::from_str(&text)
            .map_err(|e| format!("{}: not JSON: {e}", path.display()))?;
        if !root.is_object() {
            return Err(format!("{}: top level is not an object", path.display()));
        }
        Ok(AccessConfig { path: Some(path.to_path_buf()), root })
    }

    /// The path this config was read from, if it came off disk.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The whole document, for a caller that wants to print it.
    pub fn as_value(&self) -> &Value {
        &self.root
    }

    /// One dotted key as a string, or `None` when it is absent or not scalar.
    pub fn get_scalar(&self, dotted: &str) -> Option<String> {
        match get_path(&self.root, dotted)? {
            Value::String(s) => Some(s.clone()),
            Value::Bool(b) => Some(b.to_string()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }

    /// One dotted key as a boolean, accepting the three spellings the runtime
    /// itself writes: a real `true`, the string `"true"`, and `1`.
    pub fn get_bool(&self, dotted: &str) -> Option<bool> {
        match get_path(&self.root, dotted)? {
            Value::Bool(b) => Some(*b),
            Value::Number(n) => n.as_i64().map(|i| i != 0),
            Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "on" => Some(true),
                "false" | "0" | "no" | "off" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }

    /// One dotted key as a list.
    ///
    /// The runtime writes these BOTH ways — `"10.0.0.5,10.0.1.5"` in a string
    /// and `["10.0.0.5", "10.0.1.5"]` in an array, depending on the key and the
    /// version that last wrote it. A reader that handles one shape reports an
    /// empty discovery-server list on a machine that has two, which is the
    /// exact wrong answer: it looks like the box is on mDNS when it is not.
    pub fn get_entries(&self, dotted: &str) -> Vec<String> {
        match get_path(&self.root, dotted) {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(|v| v.as_str().map(str::trim))
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect(),
            Some(Value::String(s)) => split_entries(s),
            _ => Vec::new(),
        }
    }

    /// Write one dotted key, creating the objects above it.
    ///
    /// Lists are written back as a comma-joined STRING, which is the shape the
    /// Access Manager dialog itself writes and therefore the shape every NDI
    /// version reads. Writing an array here is the change that makes a config
    /// this tool produced stop working on an older runtime with no error.
    pub fn set_entries(&mut self, dotted: &str, values: &[String]) {
        let joined = values.join(",");
        set_path(&mut self.root, dotted, Value::String(joined));
    }

    pub fn set_scalar(&mut self, dotted: &str, value: &str) {
        set_path(&mut self.root, dotted, Value::String(value.to_string()));
    }

    pub fn set_bool(&mut self, dotted: &str, value: bool) {
        set_path(&mut self.root, dotted, Value::Bool(value));
    }

    pub fn discovery_servers(&self) -> Vec<String> {
        self.get_entries(KEY_DISCOVERY)
    }

    pub fn extra_ips(&self) -> Vec<String> {
        self.get_entries(KEY_EXTRA_IPS)
    }

    /// The groups this machine SENDS into, defaulted the way the runtime does.
    ///
    /// An absent key is not "no groups", it is `Public` — a receiver looking
    /// for an empty group list finds nothing, and the operator's complaint is
    /// that the camera vanished.
    pub fn send_groups(&self) -> Vec<String> {
        defaulted(self.get_entries(KEY_SEND_GROUPS))
    }

    pub fn recv_groups(&self) -> Vec<String> {
        defaulted(self.get_entries(KEY_RECV_GROUPS))
    }

    pub fn machine_name(&self) -> Option<String> {
        self.get_scalar(KEY_MACHINE_NAME).filter(|s| !s.trim().is_empty())
    }

    /// True when this machine will find sources OFF ITS OWN SUBNET.
    ///
    /// mDNS is link-local by definition: it does not cross a router, and no
    /// setting in this file changes that. A discovery server or an explicit IP
    /// list is the only way a receiver learns about a source on another subnet,
    /// so this one boolean is what separates "the camera is missing" from "the
    /// camera is on the other side of a router and nothing here can see it".
    pub fn can_see_other_subnets(&self) -> bool {
        !self.discovery_servers().is_empty() || !self.extra_ips().is_empty()
    }

    /// Serialize the way the dialog does: two-space indent and a trailing newline.
    pub fn to_json(&self) -> String {
        let mut text = serde_json::to_string_pretty(&self.root)
            .unwrap_or_else(|_| "{}".to_string());
        text.push('\n');
        text
    }

    /// Write the document back, atomically, through a temporary file in the same
    /// directory.
    ///
    /// Same directory because a rename is only atomic within one filesystem,
    /// and this file lives under `$HOME` on Linux and `%PROGRAMDATA%` on
    /// Windows — two places a `/tmp` on another mount would break the guarantee
    /// on. A half-written `ndi-config.v1.json` is not a corrupt setting, it is
    /// a runtime that will not start.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        let temporary = parent.join(format!(".{CONFIG_FILENAME}.{}.tmp", std::process::id()));
        std::fs::write(&temporary, self.to_json()).map_err(|e| format!("{}: {e}", temporary.display()))?;
        std::fs::rename(&temporary, path).map_err(|e| {
            let _ = std::fs::remove_file(&temporary);
            format!("{}: {e}", path.display())
        })
    }
}

/// `Public` when a group list is empty, matching the runtime's own default.
fn defaulted(mut groups: Vec<String>) -> Vec<String> {
    if groups.is_empty() {
        groups.push(DEFAULT_GROUP.to_string());
    }
    groups
}

/// Split the runtime's comma-joined list form, tolerating spaces after commas.
pub fn split_entries(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn get_path<'v>(root: &'v Value, dotted: &str) -> Option<&'v Value> {
    let mut node = root;
    for key in dotted.split('.') {
        node = node.as_object()?.get(key)?;
    }
    Some(node)
}

fn set_path(root: &mut Value, dotted: &str, value: Value) {
    let keys: Vec<&str> = dotted.split('.').collect();
    let Some((last, parents)) = keys.split_last() else { return };
    let mut node = root;
    for key in parents {
        if !node.is_object() {
            *node = Value::Object(Map::new());
        }
        node = node
            .as_object_mut()
            .expect("just made it an object")
            .entry((*key).to_string())
            .or_insert_with(|| Value::Object(Map::new()));
    }
    if !node.is_object() {
        *node = Value::Object(Map::new());
    }
    node.as_object_mut()
        .expect("just made it an object")
        .insert((*last).to_string(), value);
}

/// Where the Access Manager keeps its file, in the order to look.
///
/// Three platforms and a legacy path, because the file moved when the product
/// stopped being NewTek's. A tool that knows only the current location reports
/// "no config" on every machine that has not been upgraded, and the operator
/// then edits a file nothing reads.
pub fn default_config_paths() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(explicit) = std::env::var("NDI_CONFIG_FILE") {
        if !explicit.trim().is_empty() {
            out.push(PathBuf::from(explicit));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        out.push(Path::new(&home).join(".ndi").join(CONFIG_FILENAME));
    }
    if let Ok(programdata) = std::env::var("ProgramData") {
        let base = Path::new(&programdata);
        out.push(base.join("NDI").join(CONFIG_FILENAME));
        out.push(base.join("NewTek").join("NDI").join(CONFIG_FILENAME));
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        out.push(Path::new(&appdata).join("NewTek").join("NDI").join(CONFIG_FILENAME));
    }
    out
}

/// The first default path that exists, if any does.
pub fn find_config() -> Option<PathBuf> {
    default_config_paths().into_iter().find(|p| p.is_file())
}

/// What every machine in a plant is supposed to agree on.
///
/// Every field is optional and `None` means UNMANAGED — a policy that declared
/// a value for each key would force whoever writes it to restate the plant's
/// group scheme in order to fix one discovery server, and a restated value is a
/// value that will be restated wrong.
#[derive(Clone, Debug, Default)]
pub struct Policy {
    pub discovery_servers: Option<Vec<String>>,
    pub extra_ips: Option<Vec<String>>,
    pub send_groups: Option<Vec<String>>,
    pub recv_groups: Option<Vec<String>>,
    pub flags: Vec<(String, bool)>,
}

impl Policy {
    /// Read a policy document.
    ///
    /// It is deliberately the same SHAPE as `ndi-config.v1.json` rather than a
    /// flat key list: a policy is a config with holes in it, so the file an
    /// operator writes can be a copy of a machine that is already right.
    pub fn from_value(root: &Value) -> Self {
        let probe = AccessConfig { path: None, root: root.clone() };
        let list = |key: &str| -> Option<Vec<String>> {
            get_path(root, key).map(|_| probe.get_entries(key))
        };
        let mut flags = Vec::new();
        for key in FLAG_KEYS {
            if let Some(value) = probe.get_bool(key) {
                flags.push((key.to_string(), value));
            }
        }
        Policy {
            discovery_servers: list(KEY_DISCOVERY),
            extra_ips: list(KEY_EXTRA_IPS),
            send_groups: list(KEY_SEND_GROUPS),
            recv_groups: list(KEY_RECV_GROUPS),
            flags,
        }
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let root: Value = serde_json::from_str(&text)
            .map_err(|e| format!("{}: not JSON: {e}", path.display()))?;
        Ok(Policy::from_value(&root))
    }

    /// Every key this policy has an opinion about, as (dotted key, wanted).
    fn declared(&self) -> Vec<(String, Value)> {
        let mut out: Vec<(String, Value)> = Vec::new();
        let mut push_entries = |key: &str, values: &Option<Vec<String>>| {
            if let Some(values) = values {
                out.push((key.to_string(), Value::String(values.join(","))));
            }
        };
        push_entries(KEY_DISCOVERY, &self.discovery_servers);
        push_entries(KEY_EXTRA_IPS, &self.extra_ips);
        push_entries(KEY_SEND_GROUPS, &self.send_groups);
        push_entries(KEY_RECV_GROUPS, &self.recv_groups);
        for (key, value) in &self.flags {
            out.push((key.clone(), Value::Bool(*value)));
        }
        out
    }
}

/// One key on which a machine disagrees with the policy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Drift {
    pub key: String,
    pub declared: String,
    pub actual: String,
}

/// Every key on which this machine differs from the policy.
///
/// Lists are compared as SETS, not as strings: two discovery servers in the
/// other order is the same configuration, and a difference that reports it wastes the
/// one thing a drift report has, which is that everything it prints is real.
pub fn difference(config: &AccessConfig, policy: &Policy) -> Vec<Drift> {
    let mut out = Vec::new();
    for (key, wanted) in policy.declared() {
        match &wanted {
            Value::Bool(want) => {
                let actual = config.get_bool(&key);
                if actual != Some(*want) {
                    out.push(Drift {
                        key,
                        declared: want.to_string(),
                        actual: actual.map(|b| b.to_string()).unwrap_or_else(|| "(unset)".into()),
                    });
                }
            }
            Value::String(want) => {
                let wanted_entries = split_entries(want);
                let actual_entries = config.get_entries(&key);
                if !same_members(&wanted_entries, &actual_entries) {
                    out.push(Drift {
                        key,
                        declared: render_entries(&wanted_entries),
                        actual: render_entries(&actual_entries),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

/// Bring a config up to the policy and report what that changed.
pub fn apply(config: &mut AccessConfig, policy: &Policy) -> Vec<Drift> {
    let drifts = difference(config, policy);
    for (key, wanted) in policy.declared() {
        match wanted {
            Value::Bool(want) => config.set_bool(&key, want),
            Value::String(want) => config.set_entries(&key, &split_entries(&want)),
            _ => {}
        }
    }
    drifts
}

fn same_members(left: &[String], right: &[String]) -> bool {
    let mut a: Vec<&str> = left.iter().map(String::as_str).collect();
    let mut b: Vec<&str> = right.iter().map(String::as_str).collect();
    a.sort_unstable();
    a.dedup();
    b.sort_unstable();
    b.dedup();
    a == b
}

fn render_entries(values: &[String]) -> String {
    if values.is_empty() {
        "(empty)".to_string()
    } else {
        values.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> AccessConfig {
        AccessConfig { path: None, root: serde_json::from_str(text).unwrap() }
    }

    /// The property the whole document model exists for.
    #[test]
    fn an_unknown_key_survives_a_write() {
        let mut configuration = config(
            r#"{"ndi":{"machinename":"STUDIO","somethingNewInV7":{"deep":[1,2]}}}"#,
        );
        configuration.set_entries(KEY_DISCOVERY, &["10.0.0.9".to_string()]);
        let round: Value = serde_json::from_str(&configuration.to_json()).unwrap();
        assert_eq!(round["ndi"]["somethingNewInV7"]["deep"][1], 2);
        assert_eq!(round["ndi"]["machinename"], "STUDIO");
        assert_eq!(round["ndi"]["networks"]["discovery"], "10.0.0.9");
    }

    /// Both shapes the runtime writes, because reading one of them reports an
    /// empty server list on a machine that has two.
    #[test]
    fn an_entry_reads_from_either_shape_the_runtime_writes() {
        let joined = config(r#"{"ndi":{"networks":{"discovery":"10.0.0.9, 10.0.1.9"}}}"#);
        let arrayed = config(r#"{"ndi":{"networks":{"discovery":["10.0.0.9","10.0.1.9"]}}}"#);
        let want = vec!["10.0.0.9".to_string(), "10.0.1.9".to_string()];
        assert_eq!(joined.discovery_servers(), want);
        assert_eq!(arrayed.discovery_servers(), want);
    }

    #[test]
    fn entries_write_back_in_the_form_every_runtime_reads() {
        let mut configuration = AccessConfig::empty();
        configuration.set_entries(KEY_EXTRA_IPS, &["10.0.0.5".into(), "10.0.1.5".into()]);
        assert_eq!(configuration.as_value()["ndi"]["networks"]["ips"], "10.0.0.5,10.0.1.5");
    }

    /// An absent group list is `Public`, not nothing.
    #[test]
    fn groups_default_the_way_the_runtime_defaults_them() {
        let configuration = AccessConfig::empty();
        assert_eq!(configuration.send_groups(), vec!["Public".to_string()]);
        assert_eq!(configuration.recv_groups(), vec!["Public".to_string()]);
        let named = config(r#"{"ndi":{"groups":{"recv":"Cameras,Public"}}}"#);
        assert_eq!(named.recv_groups(), vec!["Cameras".to_string(), "Public".to_string()]);
    }

    #[test]
    fn a_box_with_neither_a_server_nor_an_ip_list_is_blind_off_subnet() {
        assert!(!AccessConfig::empty().can_see_other_subnets());
        assert!(config(r#"{"ndi":{"networks":{"discovery":"10.0.0.9"}}}"#).can_see_other_subnets());
        assert!(config(r#"{"ndi":{"networks":{"ips":"10.0.1.5"}}}"#).can_see_other_subnets());
    }

    #[test]
    fn reordering_two_discovery_servers_is_not_drift() {
        let policy = Policy::from_value(
            &serde_json::from_str(r#"{"ndi":{"networks":{"discovery":"10.0.0.9,10.0.1.9"}}}"#)
                .unwrap(),
        );
        let configuration = config(r#"{"ndi":{"networks":{"discovery":"10.0.1.9, 10.0.0.9"}}}"#);
        assert!(difference(&configuration, &policy).is_empty());
    }

    #[test]
    fn drift_names_the_key_and_both_sides() {
        let policy = Policy::from_value(
            &serde_json::from_str(r#"{"ndi":{"networks":{"discovery":"10.0.0.9"}}}"#).unwrap(),
        );
        let mut configuration = AccessConfig::empty();
        let drifts = difference(&configuration, &policy);
        assert_eq!(drifts.len(), 1);
        assert_eq!(drifts[0].key, KEY_DISCOVERY);
        assert_eq!(drifts[0].actual, "(empty)");
        assert!(apply(&mut configuration, &policy).len() == 1);
        assert!(difference(&configuration, &policy).is_empty());
    }

    /// A policy says nothing about a key it does not mention.
    #[test]
    fn an_absent_policy_key_is_unmanaged_not_empty() {
        let policy = Policy::from_value(
            &serde_json::from_str(r#"{"ndi":{"networks":{"discovery":"10.0.0.9"}}}"#).unwrap(),
        );
        assert!(policy.send_groups.is_none());
        let configuration = config(r#"{"ndi":{"networks":{"discovery":"10.0.0.9"},"groups":{"send":"Cameras"}}}"#);
        assert!(difference(&configuration, &policy).is_empty());
    }

    #[test]
    fn the_runtimes_three_spellings_of_true_all_read_as_true() {
        assert_eq!(config(r#"{"a":true}"#).get_bool("a"), Some(true));
        assert_eq!(config(r#"{"a":"true"}"#).get_bool("a"), Some(true));
        assert_eq!(config(r#"{"a":1}"#).get_bool("a"), Some(true));
        assert_eq!(config(r#"{"a":"off"}"#).get_bool("a"), Some(false));
        assert_eq!(config(r#"{"a":{}}"#).get_bool("a"), None);
    }

    #[test]
    fn setting_a_deep_key_creates_the_objects_above_it() {
        let mut configuration = AccessConfig::empty();
        configuration.set_bool(KEY_MULTICAST_SEND, true);
        assert_eq!(configuration.as_value()["ndi"]["multicast"]["send"]["enable"], true);
    }
}
