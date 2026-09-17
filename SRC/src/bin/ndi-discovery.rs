// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `ndi-discovery` — the Discovery Server manager, and the sources it is for.
//!
//! Usage:
//!   ndi-discovery [--window S] [--sweep CIDR]... [--force] [--timeout MS]
//!                 [--workers N] [--server HOST[:PORT]]... [--config PATH]
//!                 [--publish] [--mqtt-host H] [--mqtt-port N]
//!
//! With no flags it browses mDNS for three seconds and probes every discovery
//! server this machine's Access Manager config names. `--sweep` adds a unicast
//! pass over a subnet, which is the only way to see a source on the far side of
//! a router; anything it finds and mDNS did not is a source no receiver on this
//! subnet can currently reach.
//!
//! Exits 1 when a configured discovery server did not answer, because that is
//! the failure that makes an entire plant fall back to link-local at once.

use std::time::Duration;

use apkaudio_ndi::access::{self, AccessConfig};
use apkaudio_ndi::discovery::{
    self, Cidr, DiscoveryServer, NdiSource, SWEEP_PORTS, Seen, ServerHealth,
};
use apkaudio_ndi::mqtt;

const USAGE: &str = "usage: ndi-discovery [--window S] [--sweep CIDR]... [--force] [--timeout MS]\n\
                     \x20                    [--workers N] [--server HOST[:PORT]]... [--config PATH]\n\
                     \x20                    [--publish] [--mqtt-host H] [--mqtt-port N]";

struct Config {
    window: Duration,
    timeout: Duration,
    workers: usize,
    sweeps: Vec<Cidr>,
    force: bool,
    servers: Vec<DiscoveryServer>,
    config_path: Option<String>,
    publish: bool,
    mqtt_host: String,
    mqtt_port: u16,
}

fn main() {
    let config = match parse_args() {
        Ok(config) => config,
        Err(msg) => {
            eprintln!("{msg}\n{USAGE}");
            std::process::exit(2);
        }
    };

    // The servers to probe: what was asked for, else what this machine is
    // actually configured to use. Reading the config is the point — a manager
    // that only probes what you typed cannot tell you the box is pointed at a
    // server that has not existed since the last rack move.
    let mut servers = config.servers.clone();
    let mut from_config = false;
    if servers.is_empty() {
        if let Some(cfg) = load_config(config.config_path.as_deref()) {
            servers = cfg
                .discovery_servers()
                .iter()
                .map(|raw| DiscoveryServer::parse(raw))
                .collect();
            from_config = !servers.is_empty();
        }
    }

    println!("mDNS  browsing {} for {:?}", discovery::NDI_SERVICE, config.window);
    let mdns = match discovery::browse_mdns(config.window) {
        Ok(found) => found,
        Err(msg) => {
            eprintln!("  {msg}");
            Vec::new()
        }
    };
    println!("      {} source(s) on this link", mdns.len());

    let mut swept = Vec::new();
    for cidr in &config.sweeps {
        println!("sweep {}/{} on {:?}", std::net::Ipv4Addr::from(cidr.base), cidr.bits, SWEEP_PORTS);
        let result = if config.force {
            Ok(discovery::sweep_unchecked(cidr, &SWEEP_PORTS, config.timeout, config.workers))
        } else {
            discovery::sweep(cidr, &SWEEP_PORTS, config.timeout, config.workers)
        };
        match result {
            Ok(found) => {
                println!("      {} endpoint(s) answering", found.len());
                swept.extend(found);
            }
            Err(msg) => eprintln!("      {msg}"),
        }
    }

    let sources = discovery::merge(mdns, swept);
    let health: Vec<ServerHealth> = servers.iter().map(|s| s.probe(config.timeout)).collect();

    print_sources(&sources);
    print_servers(&health, from_config);
    let unreachable = print_findings(&sources, &health, config.config_path.as_deref());

    if config.publish {
        publish(&config, &sources, &health);
    }
    std::process::exit(if unreachable { 1 } else { 0 });
}

fn load_config(path: Option<&str>) -> Option<AccessConfig> {
    let path = match path {
        Some(p) => std::path::PathBuf::from(p),
        None => access::find_config()?,
    };
    AccessConfig::load(&path).ok()
}

fn print_sources(sources: &[NdiSource]) {
    println!();
    if sources.is_empty() {
        println!("SOURCES  none");
        return;
    }
    println!("SOURCES");
    for source in sources {
        let groups = if source.groups.is_empty() {
            "(TXT carried no groups)".to_string()
        } else {
            source.groups.join(", ")
        };
        println!(
            "  {:<38} {:<21} {:<14} {}",
            source.full_name,
            format!("{}:{}", source.host, source.port),
            source.seen_by.label(),
            groups
        );
    }
}

fn print_servers(health: &[ServerHealth], from_config: bool) {
    println!();
    if health.is_empty() {
        println!("DISCOVERY SERVERS  none configured — this machine is on mDNS alone");
        return;
    }
    println!(
        "DISCOVERY SERVERS{}",
        if from_config { "  (from this machine's ndi-config.v1.json)" } else { "" }
    );
    for entry in health {
        let state = if entry.reachable {
            format!("✅ {:.1} ms", entry.rtt_ms.unwrap_or_default())
        } else {
            format!("❌ {}", entry.error.clone().unwrap_or_else(|| "no answer".into()))
        };
        println!("  {:<24} {state}", format!("{}:{}", entry.server.host, entry.server.port));
    }
}

/// The findings, and the only part of this output worth reading twice.
///
/// Returns true when a configured server did not answer.
fn print_findings(
    sources: &[NdiSource],
    health: &[ServerHealth],
    config_path: Option<&str>,
) -> bool {
    let unicast_only: Vec<&NdiSource> =
        sources.iter().filter(|s| s.seen_by == Seen::Sweep).collect();
    let unreachable: Vec<&ServerHealth> = health.iter().filter(|h| !h.reachable).collect();

    println!();
    println!("FINDINGS");
    let mut said = false;

    if !unicast_only.is_empty() {
        said = true;
        println!(
            "  ⚠  {} endpoint(s) answered a unicast connect and announced nothing here.",
            unicast_only.len()
        );
        for source in &unicast_only {
            println!("       {}:{}", source.host, source.port);
        }
        println!(
            "     mDNS is link-local and does not cross a router, so NO receiver on this\n\
             \x20    subnet can find these by browsing. Point every receiver at a discovery\n\
             \x20    server, or list these hosts explicitly:\n\
             \x20      ndi-access set --discovery <server>   (or --ips {})",
            unicast_only
                .iter()
                .map(|s| s.host.clone())
                .collect::<Vec<_>>()
                .join(",")
        );
    }

    for entry in &unreachable {
        said = true;
        println!(
            "  ✖  discovery server {}:{} did not answer — {}",
            entry.server.host,
            entry.server.port,
            entry.error.clone().unwrap_or_else(|| "no answer".into())
        );
        println!(
            "     Every receiver configured to use it falls back to link-local while it is\n\
             \x20    down, so sources on other subnets disappear from all of them at once."
        );
    }

    if health.is_empty() {
        if let Some(cfg) = load_config(config_path) {
            if !cfg.can_see_other_subnets() {
                said = true;
                println!("  ⚠  this machine has no discovery server and no explicit IP list.");
                println!(
                    "     It will find sources on its own link and nothing else. \
                     ndi-access show says the same in one line."
                );
            }
        }
    }

    // What this tool did NOT establish, said out loud. A discovery server that
    // answers a TCP connect is a server that is listening; it is not proof that
    // any source has registered with it, and reading its registry needs the SDK.
    println!(
        "  •  reachability only: the registration protocol on tcp/{} is not published, so a\n\
         \x20    server answering here is LISTENING, not proven to hold any source.",
        discovery::DISCOVERY_SERVER_PORT
    );
    if !said {
        println!("  ✅ nothing else to report.");
    }
    !unreachable.is_empty()
}

fn publish(config: &Config, sources: &[NdiSource], health: &[ServerHealth]) {
    let (client, mut connection) = mqtt::connect("apkaudio-ndi", &config.mqtt_host, config.mqtt_port);
    mqtt::publish_agent_online(&client);
    for source in sources {
        mqtt::publish_source(&client, source);
    }
    for entry in health {
        mqtt::publish_server(&client, entry);
    }
    let _ = client.disconnect();
    // Drive the event loop until it drains: rumqttc does the writing on this
    // iterator, so returning from main without it publishes nothing at all.
    for event in connection.iter() {
        if event.is_err() {
            break;
        }
    }
    println!("\npublished {} source(s) under {}", sources.len(), mqtt::TOPIC_ROOT);
}

fn parse_args() -> Result<Config, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut config = Config {
        window: Duration::from_secs(3),
        timeout: Duration::from_millis(300),
        workers: 64,
        sweeps: Vec::new(),
        force: false,
        servers: Vec::new(),
        config_path: None,
        publish: false,
        mqtt_host: apkaudio_contracts::topics::MQTT_LOOPBACK_HOST.to_string(),
        mqtt_port: apkaudio_contracts::topics::MQTT_DEFAULT_PORT,
    };
    let mut i = 0;
    while i < args.len() {
        let value = |i: usize| -> Result<String, String> {
            args.get(i + 1)
                .cloned()
                .ok_or_else(|| format!("{} needs a value", args[i]))
        };
        match args[i].as_str() {
            "--window" => {
                config.window = Duration::from_secs_f64(
                    value(i)?.parse().map_err(|_| "--window: not a number".to_string())?,
                );
                i += 2;
            }
            "--timeout" => {
                config.timeout = Duration::from_millis(
                    value(i)?.parse().map_err(|_| "--timeout: not a number".to_string())?,
                );
                i += 2;
            }
            "--workers" => {
                config.workers =
                    value(i)?.parse().map_err(|_| "--workers: not a number".to_string())?;
                i += 2;
            }
            "--sweep" => {
                config.sweeps.push(Cidr::parse(&value(i)?)?);
                i += 2;
            }
            "--server" => {
                config.servers.push(DiscoveryServer::parse(&value(i)?));
                i += 2;
            }
            "--config" => {
                config.config_path = Some(value(i)?);
                i += 2;
            }
            "--mqtt-host" => {
                config.mqtt_host = value(i)?;
                i += 2;
            }
            "--mqtt-port" => {
                config.mqtt_port =
                    value(i)?.parse().map_err(|_| "--mqtt-port: not a port".to_string())?;
                i += 2;
            }
            "--force" => {
                config.force = true;
                i += 1;
            }
            "--publish" => {
                config.publish = true;
                i += 1;
            }
            other => return Err(format!("unknown flag {other:?}")),
        }
    }
    Ok(config)
}
