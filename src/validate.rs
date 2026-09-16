// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Whether a route can carry the stream somebody wants over it.
//!
//! Not "is the picture good" — that needs a decoded frame and this crate has no
//! decoder. It is the question that comes first and gets skipped: a 1080p60 NDI
//! High Bandwidth source is a THIRD of a gigabit link, one camera, one way, and
//! four of them on a 1 GbE uplink is oversubscribed before anything is wrong.
//!
//! Everything here is either measured on a socket or computed from a declared
//! format. Nothing is inferred from a frame, and the things that WOULD need a
//! frame are listed in [`UNDETERMINED_WITHOUT_SDK`] instead of being estimated.

use std::io::Read;
use std::net::TcpStream;
use std::time::{Duration, Instant};

/// What this tool cannot tell you, named rather than guessed.
///
/// Every one of these needs a decoded NDI frame, which needs libndi. Printing
/// the list is the point: a validator that silently omits the audio channel
/// count reads as a validator that checked it and found nothing wrong.
pub const UNDETERMINED_WITHOUT_SDK: [&str; 8] = [
    "embedded audio: channel count",
    "embedded audio: sample rate",
    "embedded audio: format (float / interleaved)",
    "embedded audio: silence or level",
    "video: actual resolution",
    "video: actual frame rate",
    "video: FourCC and whether alpha is carried",
    "per-frame timecode and metadata",
];

/// The NDI stream flavours, which have entirely different bitrate budgets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// SpeedHQ-family intra-frame. The one that fills a link.
    HighBandwidth,
    /// H.264 long-GOP. An order of magnitude smaller and much later.
    Hx2,
    /// HEVC, better picture per bit than HX2 and lower latency.
    Hx3,
}

impl Class {
    pub fn parse(raw: &str) -> Result<Class, String> {
        match raw.trim().to_ascii_lowercase().replace(['-', '_', ' '], "") {
            s if s == "hb" || s == "high" || s == "highbandwidth" => Ok(Class::HighBandwidth),
            s if s == "hx" || s == "hx2" => Ok(Class::Hx2),
            s if s == "hx3" => Ok(Class::Hx3),
            other => Err(format!("{other:?}: expected hb, hx2 or hx3")),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Class::HighBandwidth => "NDI High Bandwidth",
            Class::Hx2 => "NDI HX2",
            Class::Hx3 => "NDI HX3",
        }
    }
}

/// A video format, as DECLARED by whoever is planning the link.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Format {
    pub width: u32,
    pub height: u32,
    pub fps: f64,
}

impl Format {
    /// Parse `1920x1080p60`, `1920x1080@59.94` or `1080p50`.
    pub fn parse(raw: &str) -> Result<Format, String> {
        let text = raw.trim().to_ascii_lowercase();
        let (dimensions, rate) = match text.split_once(['p', '@']) {
            Some((d, r)) if !r.is_empty() => (d, r),
            _ => return Err(format!("{raw:?}: expected WIDTHxHEIGHTpFPS, e.g. 1920x1080p60")),
        };
        let fps: f64 = rate
            .trim()
            .parse()
            .map_err(|_| format!("{rate:?}: not a frame rate"))?;
        if !(fps.is_finite() && fps > 0.0) {
            return Err(format!("{rate:?}: not a positive frame rate"));
        }
        let (width, height) = match dimensions.split_once('x') {
            Some((w, h)) => (
                w.trim().parse().map_err(|_| format!("{w:?}: not a width"))?,
                h.trim().parse().map_err(|_| format!("{h:?}: not a height"))?,
            ),
            // `1080p60`: the shorthand every gallery uses, 16:9 assumed.
            None => {
                let height: u32 = dimensions
                    .trim()
                    .parse()
                    .map_err(|_| format!("{dimensions:?}: not a height"))?;
                (height * 16 / 9, height)
            }
        };
        if width == 0 || height == 0 {
            return Err(format!("{raw:?}: zero-sized"));
        }
        Ok(Format { width, height, fps })
    }

    pub fn pixel_rate(&self) -> f64 {
        f64::from(self.width) * f64::from(self.height) * self.fps
    }

    pub fn label(&self) -> String {
        format!("{}x{}p{}", self.width, self.height, trim_rate(self.fps))
    }
}

fn trim_rate(fps: f64) -> String {
    if (fps - fps.round()).abs() < 0.005 {
        format!("{}", fps.round() as i64)
    } else {
        format!("{fps:.2}")
    }
}

/// 1920 x 1080 x 60 — the anchor every figure below is expressed against.
pub const ANCHOR_PIXEL_RATE: f64 = 1920.0 * 1080.0 * 60.0;

/// Published planning figures at the anchor format, in Mbps.
///
/// These are NDI's own bandwidth guidance, not measurements taken here, and a
/// real encoder varies with content. They are the right order of magnitude for
/// deciding whether a link is oversubscribed, and the wrong thing to quote as
/// an observation — which is why [`Verdict`] prints them as `required` and
/// prints anything it actually measured separately.
pub const ANCHOR_MBPS_HIGH_BANDWIDTH: f64 = 125.0;
pub const ANCHOR_MBPS_HX2: f64 = 12.0;
pub const ANCHOR_MBPS_HX3: f64 = 20.0;

/// The nominal bitrate of one stream, in Mbps.
///
/// High Bandwidth scales as the SQUARE ROOT of the pixel rate, not linearly:
/// the published pair — 125 Mbps at 1080p60 and 250 Mbps at 2160p60 — is four
/// times the pixels for twice the bits, because a compressor gets more out of a
/// bigger frame. Scaling it linearly predicts 500 Mbps for UHD and condemns
/// links that work. HX is a rate-targeted long-GOP encode and does scale
/// roughly linearly, so it does.
pub fn required_mbps(class: Class, format: &Format) -> f64 {
    let ratio = format.pixel_rate() / ANCHOR_PIXEL_RATE;
    match class {
        Class::HighBandwidth => ANCHOR_MBPS_HIGH_BANDWIDTH * ratio.sqrt(),
        Class::Hx2 => ANCHOR_MBPS_HX2 * ratio,
        Class::Hx3 => ANCHOR_MBPS_HX3 * ratio,
    }
}

/// What a socket to the source actually did.
#[derive(Clone, Debug)]
pub struct PathCheck {
    pub endpoint: String,
    pub reachable: bool,
    pub connect_ms: Option<f64>,
    /// `None` when there is no route table to compare against.
    pub routed: Option<bool>,
    /// Bytes that arrived unasked in [`Self::window`]. Usually zero — see the
    /// note on [`check_path`].
    pub observed_bytes: u64,
    pub window: Duration,
    pub error: Option<String>,
}

impl PathCheck {
    pub fn observed_mbps(&self) -> f64 {
        let seconds = self.window.as_secs_f64();
        if seconds <= 0.0 {
            return 0.0;
        }
        (self.observed_bytes as f64) * 8.0 / seconds / 1_000_000.0
    }
}

/// Connect to a source and hold the socket open for `window`.
///
/// AN NDI SOURCE DOES NOT STREAM AT A BARE CONNECT. The sender waits for a
/// connection request in a protocol this crate does not implement, so
/// `observed_bytes` is normally 0 and that is a CORRECT reading, not a fault.
/// It is measured and reported anyway for the two cases where it is not zero —
/// a greeting on connect, and a device on that port that is not an NDI sender
/// at all — and [`verdict`] says which reading it got in words.
pub fn check_path(
    host: &str,
    port: u16,
    connect_timeout: Duration,
    window: Duration,
    subnets: &[(std::net::Ipv4Addr, std::net::Ipv4Addr)],
) -> PathCheck {
    let endpoint = format!("{host}:{port}");
    let routed = crate::discovery::is_routed(host, subnets);
    let address = match crate::discovery::resolve_one(host, port, connect_timeout) {
        Ok(address) => address,
        Err(e) => {
            return PathCheck {
                endpoint,
                reachable: false,
                connect_ms: None,
                routed,
                observed_bytes: 0,
                window,
                error: Some(e),
            };
        }
    };

    let started = Instant::now();
    let mut stream = match TcpStream::connect_timeout(&address, connect_timeout) {
        Ok(stream) => stream,
        Err(e) => {
            return PathCheck {
                endpoint,
                reachable: false,
                connect_ms: None,
                routed,
                observed_bytes: 0,
                window,
                error: Some(e.to_string()),
            };
        }
    };
    let connect_ms = started.elapsed().as_secs_f64() * 1000.0;

    // A short read timeout rather than one the length of the window: the socket
    // is expected to be silent, and a blocking read for the whole window would
    // make every quiet source cost the full duration for no information.
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let deadline = Instant::now() + window;
    let mut buffer = [0u8; 65536];
    let mut observed_bytes: u64 = 0;
    while Instant::now() < deadline {
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => observed_bytes += n as u64,
            Err(_) => continue,
        }
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);

    PathCheck {
        endpoint,
        reachable: true,
        connect_ms: Some(connect_ms),
        routed,
        observed_bytes,
        window,
        error: None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Note,
    Warn,
    Fail,
}

impl Severity {
    pub fn mark(self) -> &'static str {
        match self {
            Severity::Note => "•",
            Severity::Warn => "⚠",
            Severity::Fail => "✖",
        }
    }
}

/// One thing worth telling the person holding the mouse, and what to do.
///
/// `fix` is not optional prose. Four different failures here look identical
/// from a receiver — wrong group, blocked port, no discovery server, source
/// asleep — and they have four different fixes, one of which is in a menu on
/// another machine. A finding with no fix on it makes the reader do that
/// triage again.
#[derive(Clone, Debug)]
pub struct Finding {
    pub severity: Severity,
    pub what: String,
    pub fix: String,
}

/// The whole answer for one source over one path.
#[derive(Clone, Debug)]
pub struct Verdict {
    pub source: String,
    pub class: Class,
    pub format: Format,
    pub required_mbps: f64,
    pub budget_mbps: Option<f64>,
    pub path: PathCheck,
    pub findings: Vec<Finding>,
}

impl Verdict {
    /// The worst thing found, which is what a one-line summary should say.
    pub fn severity(&self) -> Severity {
        self.findings
            .iter()
            .map(|f| f.severity)
            .max()
            .unwrap_or(Severity::Note)
    }
}

/// Turn one path check into findings.
///
/// `budget_mbps` is the link this stream has to fit in — the uplink, not the
/// port speed. `concurrent` is how many streams of this class share it, which
/// is the number that actually oversubscribes a plant: one camera on 1 GbE is
/// comfortable and eight is not, and nothing in NDI warns you.
pub fn verdict(
    source: &str,
    class: Class,
    format: Format,
    path: PathCheck,
    budget_mbps: Option<f64>,
    concurrent: u32,
) -> Verdict {
    let required = required_mbps(class, &format);
    let concurrent = concurrent.max(1);
    let aggregate = required * f64::from(concurrent);
    let mut findings = Vec::new();

    if !path.reachable {
        findings.push(Finding {
            severity: Severity::Fail,
            what: format!(
                "{} did not accept a connection{}",
                path.endpoint,
                path.error.as_ref().map(|e| format!(" — {e}")).unwrap_or_default()
            ),
            fix: format!(
                "Check the sender is running, then that TCP {}–{} is open end to end. \
                 A receive GROUP mismatch hides a source from a source list but does NOT \
                 close this port, so a refused connection here is the network, not the groups.",
                crate::discovery::NDI_BASE_PORT,
                crate::discovery::SWEEP_PORTS[crate::discovery::SWEEP_PORTS.len() - 1],
            ),
        });
    }

    if path.routed == Some(true) {
        findings.push(Finding {
            severity: Severity::Warn,
            what: format!("{} is on another subnet", path.endpoint),
            fix: "mDNS does not cross a router, so no receiver here finds this source by \
                  browsing. Give every receiver a Discovery Server (ndi.networks.discovery) \
                  or list this machine in ndi.networks.ips — `ndi-access` writes both."
                .to_string(),
        });
    }
    if path.routed.is_none() {
        findings.push(Finding {
            severity: Severity::Note,
            what: "could not tell whether this source is routed".to_string(),
            fix: "No /proc/net/route on this host, so the local subnets are unknown. \
                  Run the validator from the machine the receiver runs on."
                .to_string(),
        });
    }

    if let Some(budget) = budget_mbps {
        // `>=`, not `>`. A payload equal to the nominal line rate does NOT fit:
        // Ethernet framing, the preamble and the interframe gap are all on top
        // of it, and eight 125 Mbps cameras on a 1 GbE uplink is the exact case
        // that reads as "1000 of 1000, fine" and drops frames on all eight.
        if aggregate >= budget {
            findings.push(Finding {
                severity: Severity::Fail,
                what: format!(
                    "{concurrent} x {} at {} needs about {aggregate:.0} Mbps; the declared path carries {budget:.0} Mbps",
                    class.label(),
                    format.label()
                ),
                fix: "Move the far streams to HX, cut the frame rate, or give the path more \
                      uplink. NDI does not degrade gracefully when a link saturates — it \
                      drops frames on every stream sharing it at once."
                    .to_string(),
            });
        } else if aggregate > budget * 0.7 {
            findings.push(Finding {
                severity: Severity::Warn,
                what: format!(
                    "{concurrent} x {} at {} needs about {aggregate:.0} Mbps of a {budget:.0} Mbps path",
                    class.label(),
                    format.label()
                ),
                fix: "Over 70% of a link is where burstiness starts showing as dropped \
                      frames. Leave headroom or plan the next camera onto another uplink."
                    .to_string(),
            });
        }
    } else {
        findings.push(Finding {
            severity: Severity::Note,
            what: format!(
                "{concurrent} x {} at {} needs about {aggregate:.0} Mbps; no path budget was declared",
                class.label(),
                format.label()
            ),
            fix: "Pass --budget-mbps with the narrowest link on the route to have that \
                  checked. 1 GbE is 1000; a 10 GbE uplink shared with production traffic \
                  is not 10000."
                .to_string(),
        });
    }

    if path.reachable {
        if let Some(connect_ms) = path.connect_ms {
            if connect_ms > 50.0 {
                findings.push(Finding {
                    severity: Severity::Warn,
                    what: format!("{connect_ms:.0} ms to open the socket"),
                    fix: "That is a long path for uncompressed-class video. Check for a \
                          congested trunk or a WAN hop; NDI High Bandwidth over a link \
                          like this will be late even when it is not lossy."
                        .to_string(),
                });
            }
        }
        if path.observed_bytes == 0 {
            findings.push(Finding {
                severity: Severity::Note,
                what: format!(
                    "port open, {} of silence — expected",
                    human_duration(path.window)
                ),
                fix: "An NDI sender streams only after a connection request in the SDK's \
                      protocol, which this tool does not speak. Silence here confirms a \
                      listener, not a picture."
                    .to_string(),
            });
        } else {
            findings.push(Finding {
                severity: Severity::Note,
                what: format!(
                    "{} bytes arrived unasked ({:.2} Mbps over {})",
                    path.observed_bytes,
                    path.observed_mbps(),
                    human_duration(path.window)
                ),
                fix: "An NDI sender is normally silent until asked. Unsolicited bytes here \
                      usually mean something else is listening on this port."
                    .to_string(),
            });
        }
    }

    Verdict {
        source: source.to_string(),
        class,
        format,
        required_mbps: required,
        budget_mbps,
        path,
        findings,
    }
}

fn human_duration(d: Duration) -> String {
    let seconds = d.as_secs_f64();
    if seconds >= 1.0 {
        format!("{}s", trim_rate(seconds))
    } else {
        format!("{}ms", (seconds * 1000.0).round() as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unreachable_path() -> PathCheck {
        PathCheck {
            endpoint: "10.0.1.9:5961".into(),
            reachable: false,
            connect_ms: None,
            routed: Some(true),
            observed_bytes: 0,
            window: Duration::from_secs(2),
            error: Some("connection refused".into()),
        }
    }

    fn reachable_path() -> PathCheck {
        PathCheck {
            endpoint: "10.0.0.5:5961".into(),
            reachable: true,
            connect_ms: Some(1.2),
            routed: Some(false),
            observed_bytes: 0,
            window: Duration::from_secs(2),
            error: None,
        }
    }

    #[test]
    fn a_format_parses_long_and_short_and_fractional() {
        assert_eq!(
            Format::parse("1920x1080p60").unwrap(),
            Format { width: 1920, height: 1080, fps: 60.0 }
        );
        assert_eq!(
            Format::parse("1080p50").unwrap(),
            Format { width: 1920, height: 1080, fps: 50.0 }
        );
        assert_eq!(
            Format::parse("3840x2160@59.94").unwrap(),
            Format { width: 3840, height: 2160, fps: 59.94 }
        );
        assert!(Format::parse("1080").is_err());
        assert!(Format::parse("1920x1080p0").is_err());
    }

    /// The published pair the square-root model exists to reproduce.
    #[test]
    fn high_bandwidth_reproduces_both_published_anchors() {
        let hd = Format::parse("1920x1080p60").unwrap();
        let uhd = Format::parse("3840x2160p60").unwrap();
        assert!((required_mbps(Class::HighBandwidth, &hd) - 125.0).abs() < 0.5);
        assert!((required_mbps(Class::HighBandwidth, &uhd) - 250.0).abs() < 0.5);
    }

    /// Scaling HB linearly predicts 500 Mbps for UHD and condemns a link that
    /// works. This is the test that keeps the exponent honest.
    #[test]
    fn high_bandwidth_does_not_scale_linearly() {
        let hd = Format::parse("1920x1080p60").unwrap();
        let uhd = Format::parse("3840x2160p60").unwrap();
        let linear = required_mbps(Class::HighBandwidth, &hd) * 4.0;
        assert!(required_mbps(Class::HighBandwidth, &uhd) < linear * 0.6);
    }

    #[test]
    fn hx_scales_linearly_and_stays_an_order_of_magnitude_below() {
        let hd = Format::parse("1920x1080p60").unwrap();
        let half = Format::parse("1920x1080p30").unwrap();
        assert!((required_mbps(Class::Hx2, &hd) - 12.0).abs() < 0.01);
        assert!((required_mbps(Class::Hx2, &half) - 6.0).abs() < 0.01);
        assert!(required_mbps(Class::Hx3, &hd) < required_mbps(Class::HighBandwidth, &hd) / 5.0);
    }

    #[test]
    fn a_refused_connection_is_a_fail_and_names_the_port_range() {
        let v = verdict(
            "STUDIO (Cam 1)",
            Class::HighBandwidth,
            Format::parse("1080p60").unwrap(),
            unreachable_path(),
            Some(1000.0),
            1,
        );
        assert_eq!(v.severity(), Severity::Fail);
        let fail = v.findings.iter().find(|f| f.severity == Severity::Fail).unwrap();
        assert!(fail.fix.contains("5960"), "{}", fail.fix);
    }

    #[test]
    fn eight_high_bandwidth_cameras_do_not_fit_on_a_gigabit_uplink() {
        let v = verdict(
            "STUDIO (Cam 1)",
            Class::HighBandwidth,
            Format::parse("1080p60").unwrap(),
            reachable_path(),
            Some(1000.0),
            8,
        );
        assert_eq!(v.severity(), Severity::Fail);
        assert!(v.findings.iter().any(|f| f.what.contains("1000 Mbps")));
    }

    #[test]
    fn one_camera_on_a_gigabit_uplink_raises_nothing_above_a_note() {
        let v = verdict(
            "STUDIO (Cam 1)",
            Class::HighBandwidth,
            Format::parse("1080p60").unwrap(),
            reachable_path(),
            Some(1000.0),
            1,
        );
        assert_eq!(v.severity(), Severity::Note);
    }

    /// 70% of a gigabit is where headroom stops being comfortable.
    #[test]
    fn six_cameras_warn_before_they_fail() {
        let v = verdict(
            "STUDIO (Cam 1)",
            Class::HighBandwidth,
            Format::parse("1080p60").unwrap(),
            reachable_path(),
            Some(1000.0),
            6,
        );
        assert_eq!(v.severity(), Severity::Warn);
    }

    #[test]
    fn a_routed_source_says_mdns_will_not_reach_it() {
        let v = verdict(
            "10.0.1.9:5961",
            Class::Hx3,
            Format::parse("1080p60").unwrap(),
            unreachable_path(),
            None,
            1,
        );
        assert!(v.findings.iter().any(|f| f.fix.contains("Discovery Server")));
    }

    #[test]
    fn silence_on_an_open_port_is_reported_as_expected_not_as_a_fault() {
        let v = verdict(
            "STUDIO (Cam 1)",
            Class::HighBandwidth,
            Format::parse("1080p60").unwrap(),
            reachable_path(),
            Some(1000.0),
            1,
        );
        let note = v
            .findings
            .iter()
            .find(|f| f.what.contains("silence"))
            .expect("silence is reported");
        assert_eq!(note.severity, Severity::Note);
    }

    #[test]
    fn observed_bitrate_is_bytes_over_the_window() {
        let mut path = reachable_path();
        path.observed_bytes = 250_000;
        path.window = Duration::from_secs(2);
        assert!((path.observed_mbps() - 1.0).abs() < 0.001);
    }
}
