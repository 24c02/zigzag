//! Brother and Baby Lock machines with Wireless LAN: sending a design
//! over the local network, as Brother's Design Database Transfer does.
//!
//! The protocol ("pedxml") was reverse-engineered by others and written
//! up, with working clients: Ember Bridge
//! (https://github.com/EmberSoftwareInc/ember-bridge, MIT), Brother
//! Embroidery Connect (https://github.com/evozago/brother-embroidery-connect,
//! MIT, a capture from an Innov-is BP1530L), Mac Stitch Drop
//! (https://github.com/george-vice/mac-stitch-drop, MIT, an SE700) and
//! Brother WiFi Transfer's PROTOCOL.md
//! (https://github.com/tminichetti/brother-wifi-transfer, from the DDT
//! 1.2.0 program). This is ZigZag's own code from those descriptions.
//!
//! - HTTPS on port 443 with a self-signed certificate (so it isn't
//!   checked), TLS 1.2 with only static-RSA key exchange. The system's
//!   `curl` speaks it everywhere ZigZag runs (rustls doesn't).
//! - `GET /info`: JSON naming the machine, its sewing field (0.1 mm),
//!   the largest file it takes, and its APIs (`pedxml` 1 takes designs).
//! - `POST /sewing/sewing.cgi`, `req_appstate=2`: XML with the machine's
//!   memory (total, free) and the files in it.
//! - The same with `req_appstate=3` and the design as a `myfile` part:
//!   HTTP 204. The machine names the file itself (`32770.PES`) and puts it
//!   in its "Wi-Fi pocket" (pocket key, then the Wi-Fi icon, on its
//!   screen), which it clears when turned off or asleep.
//!
//! Brother's own Design Database Transfer finds machines the same way:
//! there's no announcement (no mDNS); it asks each address on the network
//! and lists the machines by the name set on them (Settings › Wireless
//! LAN › Machine name). Nobody types an address unless that fails.
//!
//! Firmwares differ on the request's form: the captures send the status
//! call form-encoded and the upload's parameters as
//! `application/x-www-form-urlencoded`; DDT 1.2.0 sends both as
//! multipart with the parameters as `text/plain`, and its machine answers
//! anything else with HTTP 500. So the status call tries the first and
//! falls back to the second, and the upload uses whichever worked.
//!
//! There's no pairing and no password: any machine on the same network
//! answers. Nothing here deletes files on the machine (that part of the
//! protocol isn't known).

use anyhow::{Context, Result, anyhow, bail};
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const INFO_PATH: &str = "/info";
pub const SEWING_PATH: &str = "/sewing/sewing.cgi";
/// The machine answers only Brother's own program.
pub const USER_AGENT: &str = "Design Database Transfer";
const APP_ID: &str = "23";

/// The files these machines read from their memory.
pub const FORMATS: [&str; 5] = ["pes", "phc", "phx", "dst", "pen"];

/// What a machine says about itself (`GET /info`).
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub name: String,
    /// Brother's model number (not a name: 56 is a BP1530L).
    pub model: Option<i64>,
    pub firmware: String,
    pub serial: String,
    /// The sewing field, mm (width, height).
    pub field_mm: Option<(f64, f64)>,
    /// The largest file it takes, bytes.
    pub max_bytes: Option<u64>,
    /// It takes designs (`pedxml` version 1 or later).
    pub takes_designs: bool,
}

impl Info {
    /// A name to show: the machine's own, else its model number.
    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            self.name.trim().to_string()
        } else if let Some(m) = self.model {
            format!("Brother (model {m})")
        } else {
            "Brother machine".into()
        }
    }
}

pub fn parse_info(body: &[u8]) -> Result<Info> {
    let v: Value = serde_json::from_slice(body).context("the machine's /info isn't JSON")?;
    let str_of = |k: &str| match &v[k] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    };
    let f = &v["features"];
    let tenth = |k: &str| f[k].as_f64().filter(|x| *x > 0.0).map(|x| x / 10.0);
    Ok(Info {
        name: str_of("name"),
        model: v["model"].as_i64(),
        firmware: str_of("version"),
        serial: str_of("serial"),
        field_mm: tenth("embwidth").zip(tenth("embheight")),
        max_bytes: f["postsize"].as_u64().filter(|&n| n > 0),
        takes_designs: v["apis"]["pedxml"]["version"].as_i64().unwrap_or(0) >= 1,
    })
}

/// The machine's memory (`req_appstate=2`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Memory {
    pub total: u64,
    pub free: u64,
    /// The files in it, as the machine named them.
    pub files: Vec<String>,
}

/// Read the status reply. (Its root is `respose_info`, as the firmware
/// spells it: tags are picked out rather than the XML parsed.)
pub fn parse_memory(xml: &str) -> Result<Memory> {
    let code = tag(xml, "error_code")
        .ok_or_else(|| anyhow!("the machine's answer has no error code: {}", clip(xml)))?;
    if code != "0" {
        bail!("the machine said no (error {code})");
    }
    let num = |t: &str| tag(xml, t).and_then(|s| s.parse().ok()).unwrap_or(0);
    Ok(Memory {
        total: num("upload_size"),
        free: num("upload_freesize"),
        files: tags(xml, "file_name"),
    })
}

fn tag(xml: &str, name: &str) -> Option<String> {
    tags(xml, name).into_iter().next()
}

fn tags(xml: &str, name: &str) -> Vec<String> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut out = Vec::new();
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        let from = &rest[i + open.len()..];
        let Some(j) = from.find(&close) else { break };
        out.push(from[..j].trim().to_string());
        rest = &from[j + close.len()..];
    }
    out
}

fn clip(s: &str) -> String {
    let s = s.trim();
    match s.char_indices().nth(120) {
        Some((i, _)) => format!("{}…", &s[..i]),
        None => s.to_string(),
    }
}

/// How a firmware wants the requests written (see the module's notes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialect {
    /// The status call form-encoded; the upload's parameters marked
    /// `application/x-www-form-urlencoded` (BP1530L and SE700 captures).
    Form,
    /// Every call multipart, the parameters marked `text/plain` (DDT 1.2.0).
    Multipart,
}

/// A request body and its `Content-Type`.
pub struct Body {
    pub content_type: String,
    pub bytes: Vec<u8>,
}

fn params(dialect: Dialect, state: u8) -> String {
    let ver = match (dialect, state) {
        (Dialect::Form, 2) => "1.2.0",
        (Dialect::Form, _) => "100",
        (Dialect::Multipart, _) => "120",
    };
    format!("req_sessionid=0&req_appid={APP_ID}&req_appver={ver}&req_appstate={state}")
}

/// The status call.
pub fn status_body(dialect: Dialect, boundary: &str) -> Body {
    match dialect {
        Dialect::Form => Body {
            content_type: "application/x-www-form-urlencoded".into(),
            bytes: params(dialect, 2).into_bytes(),
        },
        Dialect::Multipart => multipart(dialect, 2, boundary, None),
    }
}

/// The upload of `design`, named `name` (the machine renames it anyway).
pub fn upload_body(dialect: Dialect, boundary: &str, name: &str, design: &[u8]) -> Body {
    multipart(dialect, 3, boundary, Some((name, design)))
}

/// Brother's multipart, byte for byte: no space after the header colons
/// and semicolons (the machine's parser is strict).
fn multipart(dialect: Dialect, state: u8, boundary: &str, file: Option<(&str, &[u8])>) -> Body {
    let kind = match dialect {
        Dialect::Form => "application/x-www-form-urlencoded",
        Dialect::Multipart => "text/plain",
    };
    let mut b = Vec::with_capacity(file.map_or(0, |f| f.1.len()) + 512);
    let line = |b: &mut Vec<u8>, s: &[u8]| {
        b.extend_from_slice(s);
        b.extend_from_slice(b"\r\n");
    };
    let start = format!("--{boundary}");
    line(&mut b, start.as_bytes());
    line(
        &mut b,
        b"Content-Disposition:form-data;name=\"req_parameter\";filename=\"req_parameter\"",
    );
    line(&mut b, format!("Content-Type:{kind}").as_bytes());
    line(&mut b, b"");
    line(&mut b, params(dialect, state).as_bytes());
    if let Some((name, data)) = file {
        line(&mut b, start.as_bytes());
        line(
            &mut b,
            format!(
                "Content-Disposition:form-data;name=\"myfile\";filename=\"{}\"",
                safe_name(name)
            )
            .as_bytes(),
        );
        line(&mut b, b"Content-Type:application/octet-stream");
        line(&mut b, b"");
        line(&mut b, data);
    }
    line(&mut b, format!("--{boundary}--").as_bytes());
    Body {
        content_type: format!("multipart/form-data;boundary={boundary}"),
        bytes: b,
    }
}

/// A file name that can't break the multipart: ASCII letters, digits,
/// dots, dashes and underscores.
fn safe_name(name: &str) -> String {
    let s: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.trim_matches(|c| c == '.' || c == '_').is_empty() {
        "design.pes".into()
    } else {
        s
    }
}

/// A boundary shaped like Brother's: 27 dashes and 12 hex digits.
pub fn new_boundary() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    format!("{}{:012x}", "-".repeat(27), h.finish() & 0xffff_ffff_ffff)
}

/// An HTTP answer: status and body.
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

/// HTTPS to one machine at a time. The real one is [`Curl`]; tests and
/// the studio's simulated machine use [`SimMachine`].
pub trait Http: Send + Sync {
    fn get(&self, host: &str, path: &str, timeout: Duration) -> Result<Reply>;
    fn post(&self, host: &str, path: &str, body: &Body, timeout: Duration) -> Result<Reply>;
    /// Whether anything listens on the machine's port at `ip` (the cheap
    /// first look when searching the network).
    fn listening(&self, ip: Ipv4Addr, timeout: Duration) -> bool {
        TcpStream::connect_timeout(&SocketAddr::from((ip, 443)), timeout).is_ok()
    }
    /// The networks to search: this computer's private /24s.
    fn networks(&self) -> Vec<[u8; 3]> {
        local_network().into_iter().collect()
    }
}

/// This computer's private /24 network, from the address it would use to
/// reach the internet. (A UDP "connect" sends nothing: it only picks the
/// route.)
fn local_network() -> Option<[u8; 3]> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    match s.local_addr().ok()?.ip() {
        std::net::IpAddr::V4(v4) if v4.is_private() => {
            let o = v4.octets();
            Some([o[0], o[1], o[2]])
        }
        _ => None,
    }
}

/// HTTPS with the system's `curl`, which handles the machine's old TLS
/// (static-RSA key exchange) on macOS, Windows and Linux.
pub struct Curl;

impl Curl {
    fn run(&self, host: &str, path: &str, body: Option<&Body>, timeout: Duration) -> Result<Reply> {
        let host = host_only(host)?;
        let url = format!("https://{host}{path}");
        let mut cmd = Command::new("curl");
        cmd.args(["--silent", "--show-error", "--insecure"])
            .args(["--proto", "=https", "--tlsv1.2", "--tls-max", "1.2"])
            // (No longer connecting than the whole call may take.)
            .args(["--connect-timeout", &timeout.as_secs().clamp(1, 8).to_string()])
            .args(["--max-time", &timeout.as_secs().max(1).to_string()])
            .args(["--user-agent", USER_AGENT])
            .args([
                "-H",
                "Accept-Language: 1046",
                "-H",
                "Cache-Control: no-cache",
            ])
            // (No "Expect: 100-continue": the machine's server predates it.)
            .args(["-H", "Expect:"])
            .args(["--dump-header", "-", "--output", "-"]);
        // Distributions that raise OpenSSL's security level refuse the
        // machine's certificate; this only lowers it for this connection.
        if cfg!(target_os = "linux") {
            cmd.args(["--ciphers", "DEFAULT:@SECLEVEL=1"]);
        }
        if let Some(b) = body {
            cmd.args(["-H", &format!("Content-Type: {}", b.content_type)])
                .args(["--data-binary", "@-"]);
        }
        cmd.arg("--")
            .arg(&url)
            .stdin(if body.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // No console window flashing up.
            cmd.creation_flags(0x0800_0000);
        }
        const MAX_READ: u64 = 2 * 1024 * 1024;
        let mut child = cmd
            .spawn()
            .map_err(|e| anyhow!("couldn't run curl, which talks to the machine ({e})"))?;
        let stdin = if body.is_some() {
            Some(child.stdin.take().ok_or_else(|| anyhow!("curl's input"))?)
        } else {
            None
        };
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let mut out = Vec::new();
        let (read_res, err_bytes): (std::io::Result<()>, Vec<u8>) = std::thread::scope(|scope| {
            if let (Some(b), Some(mut stdin)) = (body, stdin) {
                // (Written from a scoped thread: curl may answer before reading it all.)
                scope.spawn(move || {
                    let _ = stdin.write_all(&b.bytes);
                });
            }
            let err_handle = scope.spawn(|| {
                let mut buf = Vec::new();
                if let Some(e) = stderr {
                    let _ = e.take(MAX_READ).read_to_end(&mut buf);
                }
                buf
            });
            let res = if let Some(o) = stdout {
                o.take(MAX_READ).read_to_end(&mut out).map(|_| ())
            } else {
                Ok(())
            };
            (res, err_handle.join().unwrap_or_default())
        });
        read_res?;
        let err = String::from_utf8_lossy(&err_bytes);
        let status = child.wait()?;
        if !status.success() {
            let why = err.trim().trim_start_matches("curl: ").trim();
            bail!(
                "couldn't reach the machine at {host}{}",
                if why.is_empty() {
                    String::new()
                } else {
                    format!(" ({why})")
                }
            );
        }
        parse_response(&out)
    }
}

/// An address as typed, as the host it names: no spaces round it, no
/// scheme before it or slash after it. (What a machine is known by: the
/// same machine typed two ways is one machine.)
pub fn clean_host(host: &str) -> &str {
    let h = host.trim();
    let h = h
        .strip_prefix("https://")
        .or_else(|| h.strip_prefix("http://"))
        .unwrap_or(h);
    h.trim_end_matches('/').trim()
}

/// An address the user typed, as a host: no scheme, path or spaces.
fn host_only(host: &str) -> Result<&str> {
    let h = clean_host(host);
    if h.is_empty()
        || !h
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
    {
        bail!("“{}” isn't a machine's address", host.trim());
    }
    Ok(h)
}

/// Headers then body, as `curl --dump-header - --output -` writes them.
/// (A `100 Continue` block, if any, comes first and is skipped.)
fn parse_response(raw: &[u8]) -> Result<Reply> {
    let mut rest = raw;
    loop {
        let crlf = rest
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .map(|i| (i, 4));
        let lf = rest.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2));
        let end = match (crlf, lf) {
            (Some(a), Some(b)) => {
                if a.0 <= b.0 {
                    a
                } else {
                    b
                }
            }
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => bail!("the machine's answer has no headers"),
        };
        let head = String::from_utf8_lossy(&rest[..end.0]);
        let status: u16 = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| anyhow!("the machine's answer has no status"))?;
        rest = &rest[end.0 + end.1..];
        if !(100..200).contains(&status) {
            return Ok(Reply {
                status,
                body: rest.to_vec(),
            });
        }
    }
}

impl Http for Curl {
    fn get(&self, host: &str, path: &str, timeout: Duration) -> Result<Reply> {
        self.run(host, path, None, timeout)
    }
    fn post(&self, host: &str, path: &str, body: &Body, timeout: Duration) -> Result<Reply> {
        self.run(host, path, Some(body), timeout)
    }
}

/// A machine found on the network (or at an address typed in).
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub host: String,
    pub info: Info,
}

/// What came of sending a design.
#[derive(Clone, Debug, PartialEq)]
pub struct Receipt {
    /// The name the machine gave it, if it could be told.
    pub stored_as: Option<String>,
    /// The machine's memory afterwards.
    pub memory: Option<Memory>,
}

/// Why a design wasn't sent, before trying.
#[derive(Debug, PartialEq)]
pub enum Refusal {
    /// The machine doesn't take designs over the network.
    NoTransfer,
    /// Bigger than the largest file it takes.
    TooBig { size: u64, limit: u64 },
    /// More than its free memory.
    NoRoom { size: u64, free: u64 },
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refusal::NoTransfer => {
                f.write_str("This machine doesn't take designs over Wi-Fi (its transfer is off).")
            }
            Refusal::TooBig { size, limit } => write!(
                f,
                "The file is {} and the machine takes at most {}.",
                bytes(*size),
                bytes(*limit)
            ),
            Refusal::NoRoom { size, free } => write!(
                f,
                "The file is {} and the machine has {} free: turn it off and on to empty its Wi-Fi pocket.",
                bytes(*size),
                bytes(*free)
            ),
        }
    }
}

impl std::error::Error for Refusal {}

/// A size as people read it.
pub fn bytes(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1} MB", n as f64 / 1e6)
    } else if n >= 1000 {
        format!("{} KB", n.div_ceil(1000))
    } else {
        format!("{n} bytes")
    }
}

const READ_TIMEOUT: Duration = Duration::from_secs(30);
const SEND_TIMEOUT: Duration = Duration::from_secs(120);

/// Talking to Brother Wireless LAN machines.
#[derive(Clone)]
pub struct Wlan {
    http: Arc<dyn Http>,
    /// The form each machine took, once known (by host).
    dialects: Arc<Mutex<Vec<(String, Dialect)>>>,
}

impl Wlan {
    pub fn new(http: Arc<dyn Http>) -> Wlan {
        Wlan {
            http,
            dialects: Default::default(),
        }
    }

    /// Over the network, with the system's `curl`.
    pub fn real() -> Wlan {
        Wlan::new(Arc::new(Curl))
    }

    pub fn info(&self, host: &str) -> Result<Info> {
        self.info_within(host, READ_TIMEOUT)
    }

    /// [`Wlan::info`], giving the machine no longer than `timeout` to
    /// answer (one that may be off, asked alongside a search).
    pub fn info_within(&self, host: &str, timeout: Duration) -> Result<Info> {
        let r = self.http.get(host, INFO_PATH, timeout)?;
        if r.status != 200 {
            bail!("the machine at {host} answered HTTP {}", r.status);
        }
        parse_info(&r.body)
    }

    /// The form `host`'s requests took, once known.
    fn dialect(&self, host: &str) -> Option<Dialect> {
        let host = clean_host(host);
        self.dialects
            .lock()
            .unwrap()
            .iter()
            .find(|d| d.0 == host)
            .map(|d| d.1)
    }

    /// The machine's memory and the files in it.
    pub fn memory(&self, host: &str) -> Result<Memory> {
        let order = match self.dialect(host) {
            Some(Dialect::Multipart) => [Dialect::Multipart, Dialect::Form],
            _ => [Dialect::Form, Dialect::Multipart],
        };
        let mut last = None;
        for d in order {
            let r = self.http.post(
                host,
                SEWING_PATH,
                &status_body(d, &new_boundary()),
                READ_TIMEOUT,
            )?;
            if r.status == 200 {
                let m = parse_memory(&String::from_utf8_lossy(&r.body))?;
                let key = clean_host(host);
                let mut ds = self.dialects.lock().unwrap();
                ds.retain(|k| k.0 != key);
                ds.push((key.to_string(), d));
                return Ok(m);
            }
            last = Some(r.status);
        }
        bail!(
            "the machine at {host} answered HTTP {}",
            last.unwrap_or_default()
        )
    }

    /// Whether `size` bytes can go to this machine now.
    pub fn check(info: &Info, memory: &Memory, size: u64) -> Result<(), Refusal> {
        if !info.takes_designs {
            return Err(Refusal::NoTransfer);
        }
        if let Some(limit) = info.max_bytes
            && size > limit
        {
            return Err(Refusal::TooBig { size, limit });
        }
        if memory.total > 0 && size > memory.free {
            return Err(Refusal::NoRoom {
                size,
                free: memory.free,
            });
        }
        Ok(())
    }

    /// Send a design file (`name` ends in its format: `.pes`, `.dst`…).
    /// Checks it fits first, and afterwards asks what the machine named it.
    pub fn send(&self, host: &str, name: &str, design: &[u8]) -> Result<Receipt> {
        let ext = name
            .rsplit_once('.')
            .map(|(_, e)| e.to_ascii_lowercase())
            .unwrap_or_default();
        if ext.is_empty() || !FORMATS.contains(&ext.as_str()) {
            bail!(
                "these machines read {}, not {}",
                FORMATS.map(|f| format!(".{f}")).join(", "),
                if ext.is_empty() {
                    "a file without an extension".to_string()
                } else {
                    format!(".{ext}")
                }
            );
        }
        let info = self.info(host)?;
        let before = self.memory(host)?;
        Self::check(&info, &before, design.len() as u64)?;
        let dialect = self.dialect(host).unwrap_or(Dialect::Form);
        let r = self.http.post(
            host,
            SEWING_PATH,
            &upload_body(dialect, &new_boundary(), name, design),
            SEND_TIMEOUT,
        )?;
        if !matches!(r.status, 200 | 204) {
            bail!(
                "the machine didn't take the design (HTTP {}). Check its screen before sending again: it may have it already.",
                r.status
            );
        }
        let after = self.memory(host).ok();
        let stored_as = after
            .as_ref()
            .and_then(|m| m.files.iter().find(|f| !before.files.contains(f)).cloned());
        Ok(Receipt {
            stored_as,
            memory: after,
        })
    }

    /// Search this computer's network for machines that take designs:
    /// every address that answers on the machine's port is asked what it
    /// is. Takes a few seconds; `progress` hears (looked at, of).
    pub fn find(&self, progress: &(dyn Fn(usize, usize) + Sync)) -> Vec<Found> {
        let nets = self.http.networks();
        let ips: Vec<Ipv4Addr> = nets
            .iter()
            .flat_map(|n| (1..=254u8).map(move |h| Ipv4Addr::new(n[0], n[1], n[2], h)))
            .collect();
        let total = ips.len();
        let next = Mutex::new(0usize);
        // (Addresses looked at, counted as each is done, in whatever order.)
        let done = std::sync::atomic::AtomicUsize::new(0);
        let found = Mutex::new(Vec::new());
        std::thread::scope(|scope| {
            for _ in 0..48.min(total.max(1)) {
                scope.spawn(|| {
                    loop {
                        let i = {
                            let mut n = next.lock().unwrap();
                            if *n >= total {
                                break;
                            }
                            *n += 1;
                            *n - 1
                        };
                        let ip = ips[i];
                        // (A machine asleep answers slowly: be generous.)
                        if self.http.listening(ip, Duration::from_millis(700)) {
                            let host = ip.to_string();
                            if let Ok(info) = self.info_within(&host, Duration::from_secs(6))
                                && info.takes_designs
                            {
                                found.lock().unwrap().push(Found { host, info });
                            }
                        }
                        let k = done.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                        progress(k, total);
                    }
                });
            }
        });
        let mut v = found.into_inner().unwrap();
        v.sort_by_key(|f| f.host.parse::<Ipv4Addr>().ok());
        v
    }
}

/// A simulated Wireless LAN machine, answering as the real ones do (and
/// as strict as DDT 1.2.0's, if `strict`), so sending can be tried and
/// tested without one. Clones share it.
#[derive(Clone)]
pub struct SimMachine(Arc<Mutex<SimState>>);

struct SimState {
    host: String,
    info: Info,
    memory: Memory,
    strict: bool,
    next_name: u32,
    received: Vec<Vec<u8>>,
    /// The network this computer searches, if not the machine's own.
    searched: Option<[u8; 3]>,
}

impl SimMachine {
    /// A machine at `host` with a 130 × 180 mm field (an SE2000's).
    pub fn new(host: &str) -> SimMachine {
        SimMachine(Arc::new(Mutex::new(SimState {
            host: host.into(),
            info: Info {
                name: "Simulated Brother".into(),
                model: Some(58),
                firmware: "1.72".into(),
                serial: "SIM0001".into(),
                field_mm: Some((130.0, 180.0)),
                max_bytes: Some(3_000_000),
                takes_designs: true,
            },
            memory: Memory {
                total: 4_194_304,
                free: 4_194_304,
                files: Vec::new(),
            },
            strict: false,
            next_name: 32769,
            received: Vec::new(),
            searched: None,
        })))
    }

    /// Answer only DDT 1.2.0's multipart form (HTTP 500 to the other).
    pub fn strict(self, strict: bool) -> SimMachine {
        self.0.lock().unwrap().strict = strict;
        self
    }

    /// Have this computer search `net` (a /24) instead of the machine's:
    /// as if it were on another network, reached only by its address.
    pub fn searching(self, net: [u8; 3]) -> SimMachine {
        self.0.lock().unwrap().searched = Some(net);
        self
    }

    pub fn host(&self) -> String {
        self.0.lock().unwrap().host.clone()
    }

    pub fn set_info(&self, f: impl FnOnce(&mut Info)) {
        f(&mut self.0.lock().unwrap().info);
    }

    pub fn set_free(&self, free: u64) {
        self.0.lock().unwrap().memory.free = free;
    }

    /// The designs it was sent, in order.
    pub fn received(&self) -> Vec<Vec<u8>> {
        self.0.lock().unwrap().received.clone()
    }

    pub fn files(&self) -> Vec<String> {
        self.0.lock().unwrap().memory.files.clone()
    }

    fn info_json(i: &Info) -> String {
        let (w, h) = i.field_mm.unwrap_or((0.0, 0.0));
        serde_json::json!({
            "model": i.model, "type": 2, "oem": 1, "version": i.firmware,
            "serial": i.serial, "name": i.name,
            "apis": { "pedxml": { "version": if i.takes_designs { 1 } else { 0 } },
                      "monitoring": { "version": 0 } },
            "features": { "embwidth": (w * 10.0).round(), "embheight": (h * 10.0).round(),
                          "needles": 1, "postsize": i.max_bytes },
        })
        .to_string()
    }

    fn memory_xml(m: &Memory) -> String {
        let files: String = m
            .files
            .iter()
            .map(|f| format!("<file_name>{f}</file_name>"))
            .collect();
        format!(
            "<respose_info><respose_status><error_code>0</error_code></respose_status>\
             <term_info><session_id>0</session_id></term_info><data_path>\
             <upload_path>/sewing/dataupl.cgi</upload_path><upload_size>{}</upload_size>\
             <upload_freesize>{}</upload_freesize></data_path><files>{files}</files></respose_info>",
            m.total, m.free
        )
    }
}

/// The value of `key=` in a form-encoded string.
fn form_value<'a>(form: &'a str, key: &str) -> Option<&'a str> {
    form.split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim())
}

/// The parts of a multipart body: (headers, content).
fn parts<'a>(body: &'a [u8], boundary: &str) -> Vec<(String, &'a [u8])> {
    let delim = format!("--{boundary}");
    let d = delim.as_bytes();
    let mut out = Vec::new();
    let mut at: Vec<usize> = Vec::new();
    let mut i = 0;
    while i + d.len() <= body.len() {
        if &body[i..i + d.len()] == d {
            at.push(i);
            i += d.len();
        } else {
            i += 1;
        }
    }
    for w in at.windows(2) {
        let part = &body[w[0] + d.len()..w[1]];
        let part = part.strip_prefix(b"\r\n").unwrap_or(part);
        let part = part.strip_suffix(b"\r\n").unwrap_or(part);
        if let Some(h) = part.windows(4).position(|x| x == b"\r\n\r\n") {
            out.push((
                String::from_utf8_lossy(&part[..h]).into_owned(),
                &part[h + 4..],
            ));
        }
    }
    out
}

impl Http for SimMachine {
    fn get(&self, host: &str, path: &str, _: Duration) -> Result<Reply> {
        let s = self.0.lock().unwrap();
        if host != s.host {
            bail!("couldn't reach the machine at {host} (timed out)");
        }
        Ok(if path == INFO_PATH {
            Reply {
                status: 200,
                body: Self::info_json(&s.info).into_bytes(),
            }
        } else {
            Reply {
                status: 404,
                body: Vec::new(),
            }
        })
    }

    fn post(&self, host: &str, path: &str, body: &Body, _: Duration) -> Result<Reply> {
        let mut s = self.0.lock().unwrap();
        if host != s.host {
            bail!("couldn't reach the machine at {host} (timed out)");
        }
        let reply = |status: u16, b: String| Reply {
            status,
            body: b.into_bytes(),
        };
        if path != SEWING_PATH {
            return Ok(reply(404, String::new()));
        }
        // What was asked, and whether a strict firmware would take it.
        let (form, file, ok) = if let Some(boundary) = body
            .content_type
            .strip_prefix("multipart/form-data;boundary=")
        {
            let ps = parts(&body.bytes, boundary);
            let param = ps.iter().find(|p| p.0.contains("name=\"req_parameter\""));
            let file = ps
                .iter()
                .find(|p| p.0.contains("name=\"myfile\""))
                .map(|p| p.1.to_vec());
            let plain = param.is_some_and(|p| p.0.contains("Content-Type:text/plain"));
            (
                param.map(|p| String::from_utf8_lossy(p.1).into_owned()),
                file,
                plain || !s.strict,
            )
        } else if body.content_type == "application/x-www-form-urlencoded" {
            (
                Some(String::from_utf8_lossy(&body.bytes).into_owned()),
                None,
                !s.strict,
            )
        } else {
            (None, None, false)
        };
        let Some(form) = form.filter(|_| ok) else {
            return Ok(reply(500, "Internal Server Error".into()));
        };
        match form_value(&form, "req_appstate") {
            Some("2") => Ok(reply(200, Self::memory_xml(&s.memory))),
            Some("3") => {
                let Some(data) = file else {
                    return Ok(reply(500, String::new()));
                };
                if s.info.max_bytes.is_some_and(|m| data.len() as u64 > m)
                    || data.len() as u64 > s.memory.free
                {
                    return Ok(reply(413, String::new()));
                }
                let ext = if data.starts_with(b"#PES") {
                    "PES"
                } else {
                    "DST"
                };
                let name = format!("{}.{ext}", s.next_name);
                s.next_name += 1;
                s.memory.free -= data.len() as u64;
                s.memory.files.push(name);
                s.received.push(data);
                Ok(reply(204, String::new()))
            }
            _ => Ok(reply(500, String::new())),
        }
    }

    fn listening(&self, ip: Ipv4Addr, _: Duration) -> bool {
        ip.to_string() == self.0.lock().unwrap().host
    }

    fn networks(&self) -> Vec<[u8; 3]> {
        if let Some(n) = self.0.lock().unwrap().searched {
            return vec![n];
        }
        let h = self.host();
        match h.parse::<Ipv4Addr>() {
            Ok(ip) => {
                let o = ip.octets();
                vec![[o[0], o[1], o[2]]]
            }
            Err(_) => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The status reply captured from an Innov-is BP1530L.
    const CAPTURED: &str = "<respose_info>
  <respose_status><error_code>0</error_code></respose_status>
  <term_info><session_id>0</session_id></term_info>
  <data_path>
    <upload_path>/sewing/dataupl.cgi</upload_path>
    <upload_size>4194304</upload_size>
    <upload_freesize>4133845</upload_freesize>
  </data_path>
  <files>
    <file_name>32769.PES</file_name>
  </files>
</respose_info>";

    #[test]
    fn reads_the_machines_memory_as_captured() {
        let m = parse_memory(CAPTURED).unwrap();
        assert_eq!(m.total, 4_194_304);
        assert_eq!(m.free, 4_133_845);
        assert_eq!(m.files, vec!["32769.PES".to_string()]);
        assert!(parse_memory("<html>gateway</html>").is_err());
        assert!(
            parse_memory("<respose_status><error_code>5</error_code></respose_status>").is_err()
        );
    }

    #[test]
    fn reads_what_a_machine_says_about_itself() {
        let i = parse_info(br#"{"model":56,"type":2,"oem":1,"version":"1.73","machine-id":"1","serial":"B5P","name":"BROTHERBP1530L","apis":{"pedxml":{"version":1},"monitoring":{"version":0}},"features":{"embwidth":1600,"embheight":2600,"needles":1,"postsize":3000000}}"#).unwrap();
        assert_eq!(i.label(), "BROTHERBP1530L");
        assert_eq!(i.field_mm, Some((160.0, 260.0)));
        assert_eq!(i.max_bytes, Some(3_000_000));
        assert!(i.takes_designs);
        let off =
            parse_info(br#"{"model":58,"apis":{"pedxml":{"version":0}},"features":{}}"#).unwrap();
        assert!(!off.takes_designs);
        assert_eq!(off.label(), "Brother (model 58)");
    }

    #[test]
    fn the_upload_is_written_byte_for_byte_as_brothers() {
        let b = upload_body(Dialect::Form, "---x", "rose.pes", b"#PES0001");
        assert_eq!(b.content_type, "multipart/form-data;boundary=---x");
        assert_eq!(
            String::from_utf8_lossy(&b.bytes),
            "-----x\r\n\
Content-Disposition:form-data;name=\"req_parameter\";filename=\"req_parameter\"\r\n\
Content-Type:application/x-www-form-urlencoded\r\n\
\r\n\
req_sessionid=0&req_appid=23&req_appver=100&req_appstate=3\r\n\
-----x\r\n\
Content-Disposition:form-data;name=\"myfile\";filename=\"rose.pes\"\r\n\
Content-Type:application/octet-stream\r\n\
\r\n\
#PES0001\r\n\
-----x--\r\n"
        );
        let s = status_body(Dialect::Form, "b");
        assert_eq!(
            String::from_utf8_lossy(&s.bytes),
            "req_sessionid=0&req_appid=23&req_appver=1.2.0&req_appstate=2"
        );
        let m = String::from_utf8(status_body(Dialect::Multipart, "---y").bytes).unwrap();
        assert!(m.contains("Content-Type:text/plain\r\n\r\nreq_sessionid=0&req_appid=23&req_appver=120&req_appstate=2\r\n-----y--\r\n"), "{m}");
        let boundary = new_boundary();
        assert_eq!(boundary.len(), 39);
        assert!(boundary.starts_with(&"-".repeat(27)));
    }

    #[test]
    fn file_names_cant_break_the_body() {
        let b = upload_body(Dialect::Form, "b", "wéird name\";.pes", b"x");
        assert!(String::from_utf8_lossy(&b.bytes).contains("filename=\"w_ird_name__.pes\""));
        assert_eq!(safe_name("…"), "design.pes");
    }

    #[test]
    fn reads_curls_headers_and_body() {
        let r = parse_response(
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nServer: debut/1.20\r\n\r\n{\"a\":1}",
        )
        .unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.body, b"{\"a\":1}");
        let r = parse_response(b"HTTP/1.1 204 No Content\r\n\r\n").unwrap();
        assert_eq!((r.status, r.body.len()), (204, 0));
        assert!(host_only("192.168.1.5").is_ok());
        assert_eq!(host_only(" https://10.0.0.2/ ").unwrap(), "10.0.0.2");
        assert_eq!(clean_host(" https://10.0.0.2/ "), "10.0.0.2");
        assert_eq!(clean_host("http://10.0.0.2"), "10.0.0.2");
        assert_eq!(clean_host("192.168.1.50"), "192.168.1.50");
        assert!(host_only("10.0.0.2 --output x").is_err());
        assert!(host_only("").is_err());
    }

    #[test]
    fn sends_to_a_machine_and_learns_its_name_for_the_file() {
        for strict in [false, true] {
            let sim = SimMachine::new("10.1.2.3").strict(strict);
            let w = Wlan::new(Arc::new(sim.clone()));
            let r = w
                .send("10.1.2.3", "Rose.pes", b"#PES0001 stitches")
                .unwrap();
            assert_eq!(r.stored_as.as_deref(), Some("32769.PES"), "strict {strict}");
            assert_eq!(sim.received(), vec![b"#PES0001 stitches".to_vec()]);
            let r = w.send("10.1.2.3", "Rose.pes", b"#PES0001 again").unwrap();
            assert_eq!(r.stored_as.as_deref(), Some("32770.PES"));
            assert_eq!(r.memory.unwrap().free, 4_194_304 - 31);
        }
    }

    #[test]
    fn says_why_a_design_cant_go() {
        let sim = SimMachine::new("10.1.2.3");
        let w = Wlan::new(Arc::new(sim.clone()));
        sim.set_free(10);
        let e = w
            .send("10.1.2.3", "a.pes", b"#PES0001 stitches")
            .unwrap_err();
        assert!(
            e.to_string().contains("empty its Wi-Fi pocket"),
            "{e}"
        );
        sim.set_free(1_000_000);
        sim.set_info(|i| i.max_bytes = Some(4));
        let e = w.send("10.1.2.3", "a.pes", b"#PES0001").unwrap_err();
        assert!(e.to_string().contains("takes at most 4 bytes"), "{e}");
        sim.set_info(|i| i.takes_designs = false);
        assert!(w.send("10.1.2.3", "a.pes", b"#PES").is_err());
        assert!(w.send("10.1.2.3", "a.vp3", b"x").is_err());
        assert!(w.send("10.9.9.9", "a.pes", b"#PES").is_err());
        assert!(sim.received().is_empty());
    }

    #[test]
    fn finds_machines_on_the_network() {
        let sim = SimMachine::new("192.168.7.42");
        let w = Wlan::new(Arc::new(sim));
        let seen = Mutex::new(0);
        let found = w.find(&|n, of| {
            assert_eq!(of, 254);
            let mut s = seen.lock().unwrap();
            *s = (*s).max(n);
        });
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].host, "192.168.7.42");
        assert_eq!(found[0].info.field_mm, Some((130.0, 180.0)));
        assert_eq!(*seen.lock().unwrap(), 254);
    }

    #[test]
    fn parse_response_picks_earliest_header_end_and_skips_1xx() {
        let raw = b"HTTP/1.1 103 Early Hints\nLink: <a>\n\nHTTP/1.1 200 OK\nContent-Type: text/plain\n\nbody\r\n\r\nmore";
        let r = parse_response(raw).unwrap();
        assert_eq!(r.status, 200);
        assert_eq!(r.body, b"body\r\n\r\nmore");
    }

    #[test]
    fn send_rejects_dotless_filename_and_dialects_normalize_host() {
        let sim = SimMachine::new("10.1.2.3").strict(true);
        let w = Wlan::new(Arc::new(sim.clone()));
        assert!(w.send("10.1.2.3", "pes", b"#PES0001").is_err());
        assert!(w.send("10.1.2.3", "rose.", b"#PES0001").is_err());
        assert!(sim.received().is_empty());

        w.memory("10.1.2.3").unwrap();
        assert_eq!(w.dialect("https://10.1.2.3/"), Some(Dialect::Multipart));
    }
}
