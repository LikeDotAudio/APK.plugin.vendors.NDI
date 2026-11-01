// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Finding sources, including the ones mDNS structurally cannot find.
//!
//! NDI announces itself on `_ndi._tcp`, and mDNS is link-local: it does not
//! cross a router, and no NDI setting changes that. So on a flat bench a browse
//! is the whole answer, and in a routed plant it is the answer for one subnet
//! and silence for the rest — which reads identically to a camera being off.
//!
//! Three sources of truth here, and the DIFFERENCE between them is the finding:
//! [`browse_mdns`] sees the local link, [`sweep`] reaches across a router by
//! unicast, and [`DiscoveryServer::probe`] says whether the thing that is meant
//! to bridge the two is actually answering.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

/// The one service type NDI sources advertise.
pub const NDI_SERVICE: &str = "_ndi._tcp.local.";

/// The NDI Discovery Server's fixed listening port.
pub const DISCOVERY_SERVER_PORT: u16 = 5959;

/// The base of the TCP range an NDI source listens on.
///
/// 5960 is the connection port; each additional stream on a machine takes the
/// next port up. This is the range a firewall has to pass and the range a
/// unicast sweep has to try — see [`SWEEP_PORTS`].
pub const NDI_BASE_PORT: u16 = 5960;

/// The ports [`sweep`] tries on each host.
///
/// Eleven ports and not a hundred: a sender takes 5960 plus one port per extra
/// stream, so a box with ten streams on it is already unusual, and a sweep that
/// tried the whole ephemeral range would take an hour per subnet and look
/// exactly like a port scan to anything watching.
pub const SWEEP_PORTS: [u16; 11] = [
    5960, 5961, 5962, 5963, 5964, 5965, 5966, 5967, 5968, 5969, 5970,
];

/// How a source was found. The value of the finding is in this field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    /// Announced on the local link. Any receiver on this subnet finds it.
    Mdns,
    /// Answered a unicast connection and announced nothing here. A receiver on
    /// THIS subnet cannot find it without a discovery server or an explicit IP.
    Sweep,
    Both,
}

impl Seen {
    pub fn label(self) -> &'static str {
        match self {
            Seen::Mdns => "mDNS",
            Seen::Sweep => "unicast",
            Seen::Both => "mDNS + unicast",
        }
    }
}

/// One NDI source, however it was found.
#[derive(Clone, Debug)]
pub struct NdiSource {
    /// `STUDIO-PC (Cam 1)` — what a receiver's source list shows.
    pub full_name: String,
    /// The machine half, before the parenthesis.
    pub machine: String,
    /// The stream half, inside the parenthesis. Empty when the name has none.
    pub stream: String,
    pub host: String,
    pub addresses: Vec<String>,
    pub port: u16,
    /// Groups off the TXT record. Empty means the record did not carry them,
    /// which is NOT the same as `Public` — see the note in [`browse_mdns`].
    pub groups: Vec<String>,
    pub seen_by: Seen,
}

impl NdiSource {
    /// A minimal record for a source found by unicast, which carries no name.
    pub fn from_endpoint(host: &str, port: u16) -> Self {
        NdiSource {
            full_name: format!("{host}:{port}"),
            machine: host.to_string(),
            stream: String::new(),
            host: host.to_string(),
            addresses: vec![host.to_string()],
            port,
            groups: Vec::new(),
            seen_by: Seen::Sweep,
        }
    }
}

/// Split `MACHINE (Stream)` into its two halves.
///
/// This is NDI's own naming convention and it is not merely cosmetic: the
/// machine half is what a discovery server keys on and what a group applies to,
/// so a tool that treats the whole string as one opaque name cannot tell two
/// streams off one camera from two cameras.
pub fn parse_source_name(full: &str) -> (String, String) {
    let trimmed = full.trim();
    match (trimmed.find('('), trimmed.rfind(')')) {
        (Some(open), Some(close)) if close > open => (
            trimmed[..open].trim().to_string(),
            trimmed[open + 1..close].trim().to_string(),
        ),
        _ => (trimmed.to_string(), String::new()),
    }
}

/// Recover an instance name from a DNS-SD fullname.
///
/// mDNS escapes `.` as `\.` and a space as `\032` inside an instance label, and
/// NDI source names contain both routinely. Handing the escaped form to a
/// receiver produces a source name nothing matches.
pub fn instance_from_fullname(fullname: &str) -> String {
    let head = fullname
        .strip_suffix(&format!(".{NDI_SERVICE}"))
        .or_else(|| fullname.split_once("._ndi._tcp").map(|(h, _)| h))
        .unwrap_or(fullname);

    let mut out = String::with_capacity(head.len());
    let mut chars = head.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        // `\032` is a decimal escape; `\.` and `\\` are literal escapes.
        let digits: String = chars.clone().take(3).collect();
        if digits.len() == 3 && digits.chars().all(|d| d.is_ascii_digit()) {
            if let Ok(code) = digits.parse::<u8>() {
                out.push(code as char);
                for _ in 0..3 {
                    chars.next();
                }
                continue;
            }
        }
        if let Some(next) = chars.next() {
            out.push(next);
        }
    }
    out
}

/// IPv4 first, for the same reason the Cast crate does it: a link-local IPv6
/// address needs a scope id the mDNS record does not carry, and dialling one on
/// a multi-homed host fails with "invalid argument".
fn preferred_address<'a, I: Iterator<Item = &'a str>>(addresses: I) -> Option<String> {
    let mut v6: Option<String> = None;
    for address in addresses {
        if !address.contains(':') {
            return Some(address.to_string());
        }
        if v6.is_none() && !address.starts_with("fe80") {
            v6 = Some(address.to_string());
        }
    }
    v6
}

/// Browse `_ndi._tcp` for `window` and return everything that resolved.
///
/// The TXT record is not a contract. NDI publishes a handful of keys and which
/// ones are present varies by version and by sender implementation, so an
/// absent `groups` key is recorded as an EMPTY list rather than defaulted to
/// `Public`: the difference between "this sender says Public" and "this sender
/// did not say" is exactly what an operator chasing a missing camera needs, and
/// defaulting throws it away.
pub fn browse_mdns(window: Duration) -> Result<Vec<NdiSource>, String> {
    use mdns_sd::{ServiceDaemon, ServiceEvent};

    let daemon = ServiceDaemon::new().map_err(|e| format!("mDNS daemon: {e}"))?;
    let receiver = daemon
        .browse(NDI_SERVICE)
        .map_err(|e| format!("browse {NDI_SERVICE}: {e}"))?;

    // Keyed by full source name so a sender answering on several interfaces
    // lands once, with every address it answered on.
    let mut found: BTreeMap<String, NdiSource> = BTreeMap::new();
    let deadline = Instant::now() + window;

    while let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
        let Ok(event) = receiver.recv_timeout(remaining) else {
            break;
        };
        let ServiceEvent::ServiceResolved(info) = event else {
            continue;
        };
        // TRAFFIC, counted for the loopback telemetry (ROAD-3472): a sender
        // answered the _ndi._tcp browse.
        apk_plugin_runner::loopback::packet_received();

        let full_name = instance_from_fullname(info.get_fullname());
        if full_name.is_empty() {
            continue;
        }
        let (machine, stream) = parse_source_name(&full_name);

        let mut groups = Vec::new();
        for prop in info.get_properties().iter() {
            if prop.key().eq_ignore_ascii_case("groups") {
                groups = crate::access::split_entries(prop.val_str());
            }
        }

        let addresses: Vec<String> = info.get_addresses().iter().map(|a| a.to_string()).collect();
        let Some(host) = preferred_address(addresses.iter().map(String::as_str)) else {
            continue;
        };

        found
            .entry(full_name.clone())
            .and_modify(|existing| {
                for address in &addresses {
                    if !existing.addresses.contains(address) {
                        existing.addresses.push(address.clone());
                    }
                }
            })
            .or_insert(NdiSource {
                full_name,
                machine,
                stream,
                host,
                addresses,
                port: info.get_port(),
                groups,
                seen_by: Seen::Mdns,
            });
    }

    let _ = daemon.shutdown();
    Ok(found.into_values().collect())
}

/// One configured NDI Discovery Server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryServer {
    pub host: String,
    pub port: u16,
}

impl DiscoveryServer {
    /// Parse `host`, `host:port` or a bare IPv6 in brackets.
    pub fn parse(raw: &str) -> DiscoveryServer {
        let raw = raw.trim();
        if let Some(rest) = raw.strip_prefix('[') {
            if let Some((host, tail)) = rest.split_once(']') {
                let port = tail
                    .strip_prefix(':')
                    .and_then(|p| p.parse().ok())
                    .unwrap_or(DISCOVERY_SERVER_PORT);
                return DiscoveryServer { host: host.to_string(), port };
            }
        }
        match raw.rsplit_once(':') {
            // Only a trailing numeric part is a port; `fe80::1` is not.
            Some((host, port)) if !host.contains(':') && port.parse::<u16>().is_ok() => {
                DiscoveryServer { host: host.to_string(), port: port.parse().unwrap() }
            }
            _ => DiscoveryServer { host: raw.to_string(), port: DISCOVERY_SERVER_PORT },
        }
    }

    /// Is the server answering, and how far away is it.
    ///
    /// A TCP connect and nothing more. Enumerating the registry the server
    /// holds needs the SDK's finder — the registration protocol on this socket
    /// is not published — so this reports REACHABILITY and refuses to imply it
    /// read a source list. That is still the answer to the question that
    /// actually gets asked, because a discovery server that is not answering
    /// makes every receiver in the plant fall back to link-local at once.
    pub fn probe(&self, timeout: Duration) -> ServerHealth {
        let started = Instant::now();
        match resolve_one(&self.host, self.port, timeout) {
            Err(e) => ServerHealth {
                server: self.clone(),
                reachable: false,
                rtt_ms: None,
                error: Some(e),
            },
            Ok(address) => match TcpStream::connect_timeout(&address, timeout) {
                Ok(stream) => {
                    // TRAFFIC (ROAD-3472): the Discovery Server answered.
                    apk_plugin_runner::loopback::packet_received();
                    let _ = stream.shutdown(std::net::Shutdown::Both);
                    ServerHealth {
                        server: self.clone(),
                        reachable: true,
                        rtt_ms: Some(started.elapsed().as_secs_f64() * 1000.0),
                        error: None,
                    }
                }
                Err(e) => ServerHealth {
                    server: self.clone(),
                    reachable: false,
                    rtt_ms: None,
                    error: Some(e.to_string()),
                },
            },
        }
    }
}

/// What one discovery server had to say for itself.
#[derive(Clone, Debug)]
pub struct ServerHealth {
    pub server: DiscoveryServer,
    pub reachable: bool,
    pub rtt_ms: Option<f64>,
    pub error: Option<String>,
}

/// Resolve a host to one socket address, preferring IPv4.
pub fn resolve_one(host: &str, port: u16, _timeout: Duration) -> Result<SocketAddr, String> {
    use std::net::ToSocketAddrs;
    let candidates: Vec<SocketAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|e| format!("resolve {host}: {e}"))?
        .collect();
    candidates
        .iter()
        .find(|a| a.is_ipv4())
        .or_else(|| candidates.first())
        .copied()
        .ok_or_else(|| format!("resolve {host}: no addresses"))
}

/// An IPv4 network to sweep.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cidr {
    pub base: u32,
    pub bits: u8,
}

impl Cidr {
    pub fn parse(raw: &str) -> Result<Cidr, String> {
        let (address, bits) = raw
            .trim()
            .split_once('/')
            .ok_or_else(|| format!("{raw:?}: expected a.b.c.d/nn"))?;
        let address: Ipv4Addr = address
            .parse()
            .map_err(|_| format!("{address:?}: not an IPv4 address"))?;
        let bits: u8 = bits.parse().map_err(|_| format!("{bits:?}: not a prefix length"))?;
        if bits > 32 {
            return Err(format!("/{bits}: a prefix is at most 32 bits"));
        }
        let mask = if bits == 0 { 0 } else { u32::MAX << (32 - bits) };
        Ok(Cidr { base: u32::from(address) & mask, bits })
    }

    /// Every address a host could have on this network.
    ///
    /// The network and broadcast addresses are skipped for /30 and wider,
    /// because they are not hosts; a /31 and a /32 keep both, because point to
    /// point links and single-host prefixes have no broadcast address to skip.
    pub fn hosts(&self) -> Vec<Ipv4Addr> {
        let count: u64 = 1u64 << (32 - self.bits);
        let (first, last) = if count >= 4 {
            (self.base + 1, self.base + (count as u32) - 2)
        } else {
            (self.base, self.base + (count as u32) - 1)
        };
        (first..=last).map(Ipv4Addr::from).collect()
    }

    pub fn host_count(&self) -> u64 {
        let count: u64 = 1u64 << (32 - self.bits);
        if count >= 4 { count - 2 } else { count }
    }
}

/// The widest prefix [`sweep`] will walk without being told twice.
///
/// A /16 is 65,534 connects per port. At eleven ports that is 720,000 sockets,
/// which is not a discovery tool any more, it is a scanner — and on somebody
/// else's plant network it will be read as one. The caller has to say the word.
pub const SWEEP_PREFIX_FLOOR: u8 = 22;

/// Connect across a subnet to find sources mDNS could never have told you about.
///
/// This is the routed-plant half of the tool. A source three switches and a
/// router away answers a unicast connect exactly like a local one; it just
/// never announces to this link. Everything this returns with [`Seen::Sweep`]
/// on it is a source that a receiver on this subnet CANNOT currently find.
///
/// An open port is evidence of a listener, not proof of an NDI sender: this
/// does not speak the connection protocol and does not claim to. The caller
/// gets an endpoint to chase, which is what it did not have.
pub fn sweep(
    cidr: &Cidr,
    ports: &[u16],
    timeout: Duration,
    workers: usize,
) -> Result<Vec<NdiSource>, String> {
    if cidr.bits < SWEEP_PREFIX_FLOOR {
        return Err(format!(
            "/{} is {} hosts x {} ports; pass --force to sweep anything wider than /{}",
            cidr.bits,
            cidr.host_count(),
            ports.len(),
            SWEEP_PREFIX_FLOOR
        ));
    }
    Ok(sweep_unchecked(cidr, ports, timeout, workers))
}

/// [`sweep`] with the width guard removed. The caller has said the word.
pub fn sweep_unchecked(
    cidr: &Cidr,
    ports: &[u16],
    timeout: Duration,
    workers: usize,
) -> Vec<NdiSource> {
    let targets: Vec<(Ipv4Addr, u16)> = cidr
        .hosts()
        .into_iter()
        .flat_map(|ip| ports.iter().map(move |p| (ip, *p)))
        .collect();
    let workers = workers.clamp(1, 256);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let found = std::sync::Mutex::new(Vec::<NdiSource>::new());

    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((ip, port)) = targets.get(index).copied() else {
                        break;
                    };
                    let address = SocketAddr::new(IpAddr::V4(ip), port);
                    if let Ok(stream) = TcpStream::connect_timeout(&address, timeout) {
                        // TRAFFIC (ROAD-3472): a host accepted the sweep's connect.
                        apk_plugin_runner::loopback::packet_received();
                        let _ = stream.shutdown(std::net::Shutdown::Both);
                        found
                            .lock()
                            .expect("sweep results")
                            .push(NdiSource::from_endpoint(&ip.to_string(), port));
                    }
                }
            });
        }
    });

    let mut out = found.into_inner().expect("sweep results");
    out.sort_by(|a, b| (&a.host, a.port).cmp(&(&b.host, b.port)));
    out
}

/// The directly-connected IPv4 networks of this machine, from `/proc/net/route`.
///
/// Used to answer one question: is this source on the other side of a router.
/// Linux only, and an EMPTY result is returned rather than a guess when the
/// file is not there — a caller must be able to tell "not routed" from "I could
/// not find out", so [`is_routed`] returns an `Option`.
pub fn local_subnets() -> Vec<(Ipv4Addr, Ipv4Addr)> {
    let Ok(text) = std::fs::read_to_string("/proc/net/route") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines().skip(1) {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() < 8 {
            continue;
        }
        // Columns are the u32 in host byte order, printed as hex.
        let (Ok(dest), Ok(gateway), Ok(mask)) = (
            u32::from_str_radix(fields[1], 16),
            u32::from_str_radix(fields[2], 16),
            u32::from_str_radix(fields[7], 16),
        ) else {
            continue;
        };
        // A directly-connected network: no next hop, and not the default route.
        if gateway != 0 || mask == 0 {
            continue;
        }
        out.push((
            Ipv4Addr::from(dest.swap_bytes()),
            Ipv4Addr::from(mask.swap_bytes()),
        ));
    }
    out
}

/// Is this address off every local subnet — `None` when that cannot be told.
pub fn is_routed(host: &str, subnets: &[(Ipv4Addr, Ipv4Addr)]) -> Option<bool> {
    let address: Ipv4Addr = host.parse().ok()?;
    // Loopback is NOT in /proc/net/route — the kernel keeps 127.0.0.0/8 in the
    // local table, which this file does not show — so matching on the route
    // table alone reports every 127.x endpoint as being across a router and
    // tells the operator to go configure a discovery server for it. Link-local
    // is the same shape: on this link by definition, never in the table.
    if address.is_loopback() || address.is_link_local() {
        return Some(false);
    }
    if subnets.is_empty() {
        return None;
    }
    let target = u32::from(address);
    let local = subnets
        .iter()
        .any(|(network, mask)| target & u32::from(*mask) == u32::from(*network) & u32::from(*mask));
    Some(!local)
}

/// Merge an mDNS browse and a unicast sweep into one list.
///
/// A source in both keeps its mDNS identity — the name, the groups — and gains
/// [`Seen::Both`]. A source only the sweep found keeps its endpoint and stays
/// [`Seen::Sweep`], which is the row an operator has to act on.
pub fn merge(mdns: Vec<NdiSource>, swept: Vec<NdiSource>) -> Vec<NdiSource> {
    let mut out = mdns;
    for candidate in swept {
        let known = out.iter_mut().find(|s| {
            s.addresses.contains(&candidate.host) || s.host == candidate.host
        });
        match known {
            Some(existing) => {
                if existing.seen_by == Seen::Mdns {
                    existing.seen_by = Seen::Both;
                }
            }
            None => out.push(candidate),
        }
    }
    out.sort_by(|a, b| a.full_name.cmp(&b.full_name));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_source_name_splits_into_machine_and_stream() {
        assert_eq!(
            parse_source_name("STUDIO-PC (Cam 1)"),
            ("STUDIO-PC".to_string(), "Cam 1".to_string())
        );
        // A stream name with its own parentheses: the LAST one closes it.
        assert_eq!(
            parse_source_name("GALLERY (Cam 1 (ISO))"),
            ("GALLERY".to_string(), "Cam 1 (ISO)".to_string())
        );
        assert_eq!(
            parse_source_name("BARE-NAME"),
            ("BARE-NAME".to_string(), String::new())
        );
    }

    #[test]
    fn dns_sd_escapes_come_back_out_of_a_fullname() {
        assert_eq!(
            instance_from_fullname("STUDIO-PC\\032(Cam\\0321)._ndi._tcp.local."),
            "STUDIO-PC (Cam 1)"
        );
        assert_eq!(
            instance_from_fullname("apk\\.audio\\032(Cam)._ndi._tcp.local."),
            "apk.audio (Cam)"
        );
    }

    #[test]
    fn a_discovery_server_defaults_to_5959_and_keeps_an_explicit_port() {
        assert_eq!(
            DiscoveryServer::parse("10.0.0.9"),
            DiscoveryServer { host: "10.0.0.9".into(), port: 5959 }
        );
        assert_eq!(
            DiscoveryServer::parse("10.0.0.9:6000"),
            DiscoveryServer { host: "10.0.0.9".into(), port: 6000 }
        );
        assert_eq!(
            DiscoveryServer::parse("[fe80::1]:6000"),
            DiscoveryServer { host: "fe80::1".into(), port: 6000 }
        );
    }

    /// A bare IPv6 literal is a host, not a host and a port.
    #[test]
    fn a_bare_v6_literal_is_not_split_on_its_last_colon() {
        assert_eq!(
            DiscoveryServer::parse("2001:db8::5"),
            DiscoveryServer { host: "2001:db8::5".into(), port: 5959 }
        );
    }

    #[test]
    fn a_cidr_masks_its_own_base_and_skips_network_and_broadcast() {
        let network = Cidr::parse("10.0.0.37/24").unwrap();
        assert_eq!(network.base, u32::from(Ipv4Addr::new(10, 0, 0, 0)));
        let hosts = network.hosts();
        assert_eq!(hosts.len(), 254);
        assert_eq!(hosts[0], Ipv4Addr::new(10, 0, 0, 1));
        assert_eq!(hosts[253], Ipv4Addr::new(10, 0, 0, 254));
    }

    /// A /31 has no broadcast address to skip, so both addresses are hosts.
    #[test]
    fn a_point_to_point_prefix_keeps_both_addresses() {
        assert_eq!(Cidr::parse("10.0.0.0/31").unwrap().hosts().len(), 2);
        assert_eq!(Cidr::parse("10.0.0.7/32").unwrap().hosts().len(), 1);
    }

    #[test]
    fn a_sweep_wider_than_the_floor_is_refused_not_run() {
        let wide = Cidr::parse("10.0.0.0/16").unwrap();
        let error = sweep(&wide, &SWEEP_PORTS, Duration::from_millis(1), 4).unwrap_err();
        assert!(error.contains("--force"), "{error}");
    }

    /// The route table does not carry loopback, and a validator that reads it
    /// literally sends somebody to configure a discovery server for 127.0.0.1.
    #[test]
    fn loopback_and_link_local_are_never_routed() {
        assert_eq!(is_routed("127.0.0.1", &[]), Some(false));
        assert_eq!(is_routed("169.254.4.4", &[]), Some(false));
        let subnets = [(Ipv4Addr::new(10, 0, 0, 0), Ipv4Addr::new(255, 255, 255, 0))];
        assert_eq!(is_routed("127.0.0.1", &subnets), Some(false));
    }

    #[test]
    fn routedness_is_unknown_rather_than_false_with_no_local_routes() {
        assert_eq!(is_routed("10.0.1.5", &[]), None);
        let subnets = [(Ipv4Addr::new(10, 0, 0, 0), Ipv4Addr::new(255, 255, 255, 0))];
        assert_eq!(is_routed("10.0.0.5", &subnets), Some(false));
        assert_eq!(is_routed("10.0.1.5", &subnets), Some(true));
    }

    #[test]
    fn merging_keeps_the_mdns_identity_and_marks_the_overlap() {
        let mdns = vec![NdiSource {
            full_name: "STUDIO (Cam 1)".into(),
            machine: "STUDIO".into(),
            stream: "Cam 1".into(),
            host: "10.0.0.5".into(),
            addresses: vec!["10.0.0.5".into()],
            port: 5961,
            groups: vec!["Cameras".into()],
            seen_by: Seen::Mdns,
        }];
        let swept = vec![
            NdiSource::from_endpoint("10.0.0.5", 5961),
            NdiSource::from_endpoint("10.0.1.9", 5960),
        ];
        let merged = merge(mdns, swept);
        assert_eq!(merged.len(), 2);
        let local = merged.iter().find(|s| s.host == "10.0.0.5").unwrap();
        assert_eq!(local.full_name, "STUDIO (Cam 1)");
        assert_eq!(local.seen_by, Seen::Both);
        let remote = merged.iter().find(|s| s.host == "10.0.1.9").unwrap();
        assert_eq!(remote.seen_by, Seen::Sweep);
    }
}
