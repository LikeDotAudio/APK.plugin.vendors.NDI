// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `ndi-access` — the Access Manager, as a fleet operation.
//!
//! Usage:
//!   ndi-access show   [--config PATH]
//!   ndi-access diff   --policy PATH [--config PATH]
//!   ndi-access apply  --policy PATH [--config PATH] [--dry-run]
//!   ndi-access set    [--config PATH] [--discovery A,B] [--ips A,B]
//!                     [--send-groups A,B] [--recv-groups A,B] [--dry-run]
//!
//! `diff` exits 1 when a machine has drifted, so it is usable as a check. `set`
//! and `apply` rewrite ONLY the keys they were given and preserve every other
//! key in the file, including ones this tool has never heard of.

use std::path::PathBuf;

use apkaudio_ndi::access::{
    self, AccessConfig, KEY_DISCOVERY, KEY_EXTRA_IPS, KEY_MACHINE_NAME, KEY_RECV_GROUPS,
    KEY_SEND_GROUPS, Policy,
};

const USAGE: &str = "usage: ndi-access show|diff|apply|set [--config PATH] [--policy PATH]\n\
                     \x20      [--discovery A,B] [--ips A,B] [--send-groups A,B] [--recv-groups A,B] [--dry-run]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(verb) = args.first().cloned() else {
        eprintln!("{USAGE}");
        std::process::exit(2);
    };
    let flags = match parse_flags(&args[1..]) {
        Ok(flags) => flags,
        Err(msg) => {
            eprintln!("{msg}\n{USAGE}");
            std::process::exit(2);
        }
    };

    let code = match verb.as_str() {
        "show" => show(&flags),
        "diff" => compare(&flags, false),
        "apply" => compare(&flags, true),
        "set" => set(&flags),
        other => {
            eprintln!("unknown command {other:?}\n{USAGE}");
            2
        }
    };
    std::process::exit(code);
}

#[derive(Default)]
struct Flags {
    config: Option<PathBuf>,
    policy: Option<PathBuf>,
    discovery: Option<Vec<String>>,
    ips: Option<Vec<String>>,
    send_groups: Option<Vec<String>>,
    recv_groups: Option<Vec<String>>,
    dry_run: bool,
}

fn parse_flags(args: &[String]) -> Result<Flags, String> {
    let mut flags = Flags::default();
    let mut i = 0;
    while i < args.len() {
        let take = |i: usize| -> Result<String, String> {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("{} needs a value", args[i]))
        };
        match args[i].as_str() {
            "--config" => {
                flags.config = Some(PathBuf::from(take(i)?));
                i += 2;
            }
            "--policy" => {
                flags.policy = Some(PathBuf::from(take(i)?));
                i += 2;
            }
            "--discovery" => {
                flags.discovery = Some(access::split_entries(&take(i)?));
                i += 2;
            }
            "--ips" => {
                flags.ips = Some(access::split_entries(&take(i)?));
                i += 2;
            }
            "--send-groups" => {
                flags.send_groups = Some(access::split_entries(&take(i)?));
                i += 2;
            }
            "--recv-groups" => {
                flags.recv_groups = Some(access::split_entries(&take(i)?));
                i += 2;
            }
            "--dry-run" => {
                flags.dry_run = true;
                i += 1;
            }
            other => return Err(format!("unknown flag {other:?}")),
        }
    }
    Ok(flags)
}

/// The config to work on, and where it came from.
///
/// A missing file is not an error for `set`: writing the first config on a box
/// that has never opened the dialog is a legitimate first act. It IS an error
/// for `show` and `diff`, which have nothing to report on a file that is not
/// there and must not report "everything is default" instead.
fn open(flags: &Flags, allow_missing: bool) -> Result<(AccessConfig, PathBuf), String> {
    let path = match &flags.config {
        Some(path) => path.clone(),
        None => match access::find_config() {
            Some(path) => path,
            None if allow_missing => access::default_config_paths()
                .into_iter()
                .next()
                .ok_or_else(|| "no config path: set HOME or pass --config".to_string())?,
            None => {
                return Err(format!(
                    "no {} found. Looked in:\n  {}",
                    access::CONFIG_FILENAME,
                    access::default_config_paths()
                        .iter()
                        .map(|p| p.display().to_string())
                        .collect::<Vec<_>>()
                        .join("\n  ")
                ));
            }
        },
    };
    if path.is_file() {
        Ok((AccessConfig::load(&path)?, path))
    } else if allow_missing {
        Ok((AccessConfig::empty(), path))
    } else {
        Err(format!("{}: not there", path.display()))
    }
}

fn show(flags: &Flags) -> i32 {
    let (config, path) = match open(flags, false) {
        Ok(pair) => pair,
        Err(msg) => {
            eprintln!("{msg}");
            return 1;
        }
    };
    println!("{}", path.display());
    println!();
    println!(
        "  machine name      {}",
        config.machine_name().unwrap_or_else(|| "(this host's name)".into())
    );
    println!("  send groups       {}", config.send_groups().join(", "));
    println!("  recv groups       {}", config.recv_groups().join(", "));
    println!("  discovery servers {}", render(&config.discovery_servers()));
    println!("  extra IPs         {}", render(&config.extra_ips()));
    println!();
    for key in access::FLAG_KEYS {
        println!(
            "  {key:<28} {}",
            config.get_bool(key).map(|b| b.to_string()).unwrap_or_else(|| "(unset)".into())
        );
    }
    println!();
    if config.can_see_other_subnets() {
        println!("  ✅ this machine can find sources off its own subnet");
    } else {
        println!("  ⚠  mDNS ONLY — this machine finds nothing across a router.");
        println!(
            "     Set {KEY_DISCOVERY} or {KEY_EXTRA_IPS}: ndi-access set --discovery 10.0.0.9"
        );
    }
    0
}

fn compare(flags: &Flags, write: bool) -> i32 {
    let Some(policy_path) = flags.policy.clone() else {
        eprintln!("--policy is required for this command");
        return 2;
    };
    let policy = match Policy::load(&policy_path) {
        Ok(policy) => policy,
        Err(msg) => {
            eprintln!("{msg}");
            return 1;
        }
    };
    let (mut config, path) = match open(flags, write) {
        Ok(pair) => pair,
        Err(msg) => {
            eprintln!("{msg}");
            return 1;
        }
    };

    let drifts = if write {
        access::apply(&mut config, &policy)
    } else {
        access::difference(&config, &policy)
    };

    if drifts.is_empty() {
        println!("{} agrees with {}", path.display(), policy_path.display());
        return 0;
    }
    println!("{} differs from {}:", path.display(), policy_path.display());
    for drift in &drifts {
        println!("  {:<28} policy {}", drift.key, drift.declared);
        println!("  {:<28} actual {}", "", drift.actual);
    }
    if !write {
        return 1;
    }
    if flags.dry_run {
        println!("\n--dry-run: nothing written");
        return 0;
    }
    match config.save(&path) {
        Ok(()) => {
            println!("\nwrote {}", path.display());
            0
        }
        Err(msg) => {
            eprintln!("{msg}");
            1
        }
    }
}

fn set(flags: &Flags) -> i32 {
    let (mut config, path) = match open(flags, true) {
        Ok(pair) => pair,
        Err(msg) => {
            eprintln!("{msg}");
            return 1;
        }
    };
    let mut touched = Vec::new();
    let mut apply = |key: &str, values: &Option<Vec<String>>, config: &mut AccessConfig| {
        if let Some(values) = values {
            config.set_entries(key, values);
            touched.push(format!("{key} = {}", render(values)));
        }
    };
    apply(KEY_DISCOVERY, &flags.discovery, &mut config);
    apply(KEY_EXTRA_IPS, &flags.ips, &mut config);
    apply(KEY_SEND_GROUPS, &flags.send_groups, &mut config);
    apply(KEY_RECV_GROUPS, &flags.recv_groups, &mut config);

    if touched.is_empty() {
        eprintln!("nothing to set. Pass --discovery, --ips, --send-groups or --recv-groups.");
        return 2;
    }
    for line in &touched {
        println!("  {line}");
    }
    if flags.dry_run {
        println!("\n--dry-run: nothing written");
        println!("{}", config.to_json());
        return 0;
    }
    match config.save(&path) {
        Ok(()) => {
            println!("\nwrote {} ({KEY_MACHINE_NAME} and every other key untouched)", path.display());
            0
        }
        Err(msg) => {
            eprintln!("{msg}");
            1
        }
    }
}

fn render(values: &[String]) -> String {
    if values.is_empty() {
        "(empty)".to_string()
    } else {
        values.join(", ")
    }
}
