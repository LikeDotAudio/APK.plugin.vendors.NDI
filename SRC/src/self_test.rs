// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! ndi's self test — the config loads, the topic tree is legal, and a source
//! name with a separator in it still lands as one topic level.
//!
//! Owns: the checks THIS crate can make about itself, and nothing about how
//! they are asked for. The contract in `apkaudio_contracts::self_test` owns the
//! inputs, the withdrawal and the words the answer may carry.
//!
//! At [`Depth::Own`], nothing leaves the process. Browsing mDNS is touching the
//! network, so that check is [`Depth::Device`] and is not evaluated when the
//! run did not ask for it.

use apkaudio_contracts::self_test::{Check, Depth, Report};

/// The token the bus knows this plugin by, and the `[section]` in `config.ini`.
pub const MODULE: &str = "ndi";

pub fn self_test(depth: Depth) -> Report {
    let mut report = Report::new(MODULE, depth);

    report.record(Check::from_result(
        "landing_spots_build",
        Depth::Own,
        "the self-test inputs and outputs address a legal topic",
        landing_spots(),
    ));
    report.record(Check::from_result(
        "config_section_still_names_this_module",
        Depth::Own,
        "config.ini declares this module under the name the bus knows it by",
        config_declares_module(),
    ));
    report.record(Check::from_result(
        "every_setting_comes_from_config_ini",
        Depth::Own,
        "the compiled-in config.ini carries every key the agent reads",
        crate::agent::Settings::from_ini(crate::agent::CONFIG_INI).map(|_| ()),
    ));
    report.record(Check::from_result(
        "a_slashed_source_name_is_one_topic_level",
        Depth::Own,
        "an NDI name carrying '/' keys as one address-class level (its D2 id)",
        {
            let source = crate::NdiSource::from_endpoint("10.0.0.5", 5961);
            let mut named = source.clone();
            named.full_name = "STUDIO (Cam 1 // ISO)".into();
            let id = crate::source_id(&named);
            if apkaudio_contracts::topics::is_address(&id) {
                Ok(())
            } else {
                Err(format!("{id:?} is not one legal address level"))
            }
        },
    ));

    let name = "mdns_browse_opens";
    let detail = "an mDNS daemon starts and browses _ndi._tcp for a moment";
    if depth.covers(Depth::Device) {
        report.record(Check::from_result(
            name,
            Depth::Device,
            detail,
            crate::discovery::browse_mdns(std::time::Duration::from_millis(200)).map(|_| ()),
        ));
    } else {
        report.record(Check::skipped(name, Depth::Device, detail));
    }

    report
}

fn landing_spots() -> Result<(), String> {
    use apkaudio_contracts::self_test as st;
    st::engage_topic(MODULE).map_err(|e| format!("{e:?}"))?;
    st::run_topic(MODULE).map_err(|e| format!("{e:?}"))?;
    apkaudio_contracts::baremetal_io::module_incoming(MODULE, st::LEAF_RESULT).map_err(|e| format!("{e:?}"))?;
    apkaudio_contracts::baremetal_io::module_incoming(MODULE, st::LEAF_REPORT).map_err(|e| format!("{e:?}"))?;
    Ok(())
}

/// Does `config.ini` declare `[ndi]`? The runner publishes the file under the
/// section's name; a renamed section is this plugin's config on the bus under
/// a name nothing reads.
fn config_declares_module() -> Result<(), String> {
    let wanted = format!("[{MODULE}]");
    if crate::agent::CONFIG_INI.lines().any(|line| line.trim() == wanted) {
        Ok(())
    } else {
        Err(format!("config.ini does not declare {wanted}"))
    }
}

/// The same self test across the workspace boundary: a depth word in, JSON out.
pub fn self_test_json(depth_word: &str) -> String {
    apkaudio_contracts::self_test::run_as_json(MODULE, depth_word, self_test)
}

#[cfg(test)]
mod tests {
    use super::*;
    use apkaudio_contracts::self_test::{Outcome, Verdict};

    #[test]
    fn the_self_test_passes_against_this_build() {
        let report = self_test(Depth::Own);
        assert_eq!(report.verdict(), Verdict::Pass, "{}", report.headline());
    }

    #[test]
    fn a_self_depth_run_reaches_no_network() {
        for check in self_test(Depth::Own).checks() {
            if check.depth == Depth::Device {
                assert_eq!(check.outcome, Outcome::Skipped, "{} ran at self depth", check.name);
            }
        }
    }

    #[test]
    fn the_module_name_is_a_legal_topic_segment() {
        assert!(apkaudio_contracts::topics::is_segment(MODULE));
        assert_eq!(landing_spots(), Ok(()));
    }

    #[test]
    fn the_json_door_answers_what_the_typed_one_does() {
        let typed = self_test(Depth::Own);
        let parsed = Report::from_json(&self_test_json("self")).expect("the door emits a report this crate can read back");
        assert_eq!(parsed.verdict(), typed.verdict());
        assert_eq!(parsed.counts(), typed.counts());
    }
}
