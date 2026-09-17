// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! `ndi-validate` — can this route carry that stream.
//!
//! Usage:
//!   ndi-validate [--window S] [--timeout MS] [--format 1920x1080p60]
//!                [--class hb|hx2|hx3] [--budget-mbps N] [--concurrent N]
//!                [--target HOST[:PORT]]... [--sweep CIDR] [--force]
//!
//! With no `--target` it browses mDNS and validates every source it finds.
//! `--format` and `--class` are DECLARED, not measured: without libndi nothing
//! here can read a frame, and the list of what that costs is printed at the end
//! of every run rather than left for the reader to notice.
//!
//! Exits 1 when anything came back as a failure.

use std::time::Duration;

use apkaudio_ndi::discovery::{self, Cidr, NdiSource, SWEEP_PORTS};
use apkaudio_ndi::validate::{self, Class, Format, Severity, UNDETERMINED_WITHOUT_SDK, Verdict};

const USAGE: &str = "usage: ndi-validate [--window S] [--timeout MS] [--format 1920x1080p60]\n\
                     \x20                   [--class hb|hx2|hx3] [--budget-mbps N] [--concurrent N]\n\
                     \x20                   [--target HOST[:PORT]]... [--sweep CIDR] [--force]";

struct Config {
    window: Duration,
    browse: Duration,
    timeout: Duration,
    format: Format,
    class: Class,
    budget_mbps: Option<f64>,
    concurrent: u32,
    targets: Vec<(String, u16)>,
    sweep: Option<Cidr>,
    force: bool,
}

fn main() {
    let config = match parse_args() {
        Ok(config) => config,
        Err(msg) => {
            eprintln!("{msg}\n{USAGE}");
            std::process::exit(2);
        }
    };

    let sources = collect(&config);
    if sources.is_empty() {
        println!("no sources. Pass --target HOST:PORT, or --sweep CIDR to reach across a router.");
        std::process::exit(0);
    }

    let subnets = discovery::local_subnets();
    if subnets.is_empty() {
        eprintln!(
            "note: no /proc/net/route on this host, so nothing below can say whether a\n\
             \x20     source is on the other side of a router."
        );
    }

    let mut verdicts = Vec::new();
    for source in &sources {
        let path = validate::check_path(
            &source.host,
            source.port,
            config.timeout,
            config.window,
            &subnets,
        );
        verdicts.push(validate::verdict(
            &source.full_name,
            config.class,
            config.format,
            path,
            config.budget_mbps,
            config.concurrent,
        ));
    }

    let failed = report(&config, &verdicts);
    std::process::exit(if failed { 1 } else { 0 });
}

fn collect(config: &Config) -> Vec<NdiSource> {
    if !config.targets.is_empty() {
        return config
            .targets
            .iter()
            .map(|(host, port)| NdiSource::from_endpoint(host, *port))
            .collect();
    }
    let mut sources = match discovery::browse_mdns(config.browse) {
        Ok(found) => found,
        Err(msg) => {
            eprintln!("mDNS: {msg}");
            Vec::new()
        }
    };
    if let Some(cidr) = &config.sweep {
        let swept = if config.force {
            Ok(discovery::sweep_unchecked(cidr, &SWEEP_PORTS, config.timeout, 64))
        } else {
            discovery::sweep(cidr, &SWEEP_PORTS, config.timeout, 64)
        };
        match swept {
            Ok(found) => sources = discovery::merge(sources, found),
            Err(msg) => eprintln!("sweep: {msg}"),
        }
    }
    sources
}

fn report(config: &Config, verdicts: &[Verdict]) -> bool {
    let mut failed = false;
    println!(
        "declared: {} at {} x{} — about {:.0} Mbps each, {:.0} Mbps together",
        config.class.label(),
        config.format.label(),
        config.concurrent,
        validate::required_mbps(config.class, &config.format),
        validate::required_mbps(config.class, &config.format) * f64::from(config.concurrent.max(1)),
    );
    for verdict in verdicts {
        println!();
        println!(
            "{} {}  {}",
            verdict.severity().mark(),
            verdict.source,
            verdict.path.endpoint
        );
        for finding in &verdict.findings {
            println!("    {} {}", finding.severity.mark(), finding.what);
            for line in wrap(&finding.fix, 84) {
                println!("        {line}");
            }
        }
        if verdict.severity() == Severity::Fail {
            failed = true;
        }
    }

    // Printed every run, pass or fail. A validator that quietly omits the audio
    // channel count reads as one that checked it and found nothing wrong.
    println!();
    println!("NOT CHECKED — these need a decoded frame, and libndi is not on this machine:");
    for item in UNDETERMINED_WITHOUT_SDK {
        println!("    · {item}");
    }
    failed
}

/// Wrap a fix to the terminal without pulling in a dependency for it.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if !current.is_empty() && current.len() + 1 + word.len() > width {
            lines.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

fn parse_target(raw: &str) -> (String, u16) {
    let server = discovery::DiscoveryServer::parse(raw);
    // A bare host means the connection port, not the discovery server's.
    let port = if raw.contains(':') && server.port != discovery::DISCOVERY_SERVER_PORT {
        server.port
    } else if raw.rsplit_once(':').is_some_and(|(h, p)| !h.contains(':') && p.parse::<u16>().is_ok())
    {
        server.port
    } else {
        discovery::NDI_BASE_PORT
    };
    (server.host, port)
}

fn parse_args() -> Result<Config, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut config = Config {
        window: Duration::from_secs(2),
        browse: Duration::from_secs(3),
        timeout: Duration::from_millis(500),
        format: Format { width: 1920, height: 1080, fps: 60.0 },
        class: Class::HighBandwidth,
        budget_mbps: None,
        concurrent: 1,
        targets: Vec::new(),
        sweep: None,
        force: false,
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
            "--browse" => {
                config.browse = Duration::from_secs_f64(
                    value(i)?.parse().map_err(|_| "--browse: not a number".to_string())?,
                );
                i += 2;
            }
            "--timeout" => {
                config.timeout = Duration::from_millis(
                    value(i)?.parse().map_err(|_| "--timeout: not a number".to_string())?,
                );
                i += 2;
            }
            "--format" => {
                config.format = Format::parse(&value(i)?)?;
                i += 2;
            }
            "--class" => {
                config.class = Class::parse(&value(i)?)?;
                i += 2;
            }
            "--budget-mbps" => {
                config.budget_mbps = Some(
                    value(i)?.parse().map_err(|_| "--budget-mbps: not a number".to_string())?,
                );
                i += 2;
            }
            "--concurrent" => {
                config.concurrent =
                    value(i)?.parse().map_err(|_| "--concurrent: not a number".to_string())?;
                i += 2;
            }
            "--target" => {
                config.targets.push(parse_target(&value(i)?));
                i += 2;
            }
            "--sweep" => {
                config.sweep = Some(Cidr::parse(&value(i)?)?);
                i += 2;
            }
            "--force" => {
                config.force = true;
                i += 1;
            }
            other => return Err(format!("unknown flag {other:?}")),
        }
    }
    Ok(config)
}
