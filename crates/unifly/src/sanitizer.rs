use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

use dashmap::DashMap;
use regex::Regex;

use unifly_api::model::{
    AclRule, Alarm, DnsPolicy, FirewallPolicy, FirewallZone, IpSpec, Ipv6Scope, NatPolicy,
    TrafficFilter, Voucher, WifiBroadcast,
};
use unifly_api::session::models::RogueAp;
use unifly_api::{Client, Device, Event, HealthSummary, MacAddress, Network, VpnInventory};

use crate::config::{DemoConfig, DemoShow};

const CUTE_NAMES: &[&str] = &[
    "Starling", "Moonbeam", "Pixel", "Cosmo", "Mochi", "Nimbus", "Wren", "Ziggy", "Sprocket",
    "Quasar", "Clover", "Ember", "Tinker", "Velvet", "Cricket", "Biscuit", "Phantom", "Stardust",
    "Marble", "Glimmer", "Waffle", "Pebble", "Fizz", "Comet",
];

const CUTE_SSIDS: &[&str] = &[
    "SilkNet",
    "NeonWave",
    "PixelStream",
    "StarLink-ish",
    "WiFi Fairy",
    "Cloud Nine",
    "Byte Me",
    "LAN of Enchantment",
    "The Promised LAN",
];

#[allow(clippy::struct_excessive_bools)]
pub struct Sanitizer {
    redact_patterns: Vec<String>,
    keep_patterns: HashSet<String>,
    name_regex: Option<Regex>,
    ip_regex: Regex,
    /// Runs of the characters an IPv6 address is written with, where
    /// addresses are looked for.
    ipv6_run: Regex,
    mac_regex: Regex,
    quoted_ssid: Regex,
    redact_ssids: bool,
    redact_wan_ips: bool,
    redact_macs: bool,
    redact_isp: bool,
    name_map: DashMap<String, String>,
    /// What the lists show for each name that holds a word to redact, a
    /// stand-in or the name itself, by the name as it is written. Text that
    /// holds one shows the same.
    listed_names: DashMap<String, String>,
    ssid_map: DashMap<String, String>,
    /// The SSIDs of this site, not those of its neighbors.
    own_ssids: DashMap<String, ()>,
    /// The MACs of this site's clients. The stand-ins do not tell: an event
    /// may have named a client before the lists do.
    #[cfg(feature = "tui")]
    client_macs: DashMap<String, ()>,
    ip_map: DashMap<Ipv4Addr, Ipv4Addr>,
    ipv6_map: DashMap<Ipv6Addr, Ipv6Addr>,
    /// The address each stand-in was handed out for, the first one should
    /// the IPv4 stand-ins ever run out and repeat.
    real_ips: DashMap<IpAddr, IpAddr>,
    mac_map: DashMap<String, String>,
    /// Every stand-in handed out, so text or values that already carry
    /// one are never mapped a second time.
    name_stand_ins: DashMap<String, ()>,
    ssid_stand_ins: DashMap<String, ()>,
    mac_stand_ins: DashMap<String, ()>,
    /// The controllers this session has talked to, by host.
    #[cfg(feature = "tui")]
    hosts: DashMap<String, ()>,
    name_counter: AtomicUsize,
    ssid_counter: AtomicUsize,
    wan_ip_counter: AtomicU32,
    ipv6_counter: AtomicU32,
}

impl Sanitizer {
    pub fn new(config: &DemoConfig) -> Self {
        let redact_patterns: Vec<String> = config
            .redact_names
            .iter()
            .map(|n| n.to_lowercase())
            .collect();

        let keep_patterns: HashSet<String> =
            config.keep_names.iter().map(|n| n.to_lowercase()).collect();

        let name_regex = if redact_patterns.is_empty() {
            None
        } else {
            let escaped: Vec<String> = config
                .redact_names
                .iter()
                .map(|n| regex::escape(n))
                .collect();
            let pattern = format!("(?i)({})", escaped.join("|"));
            Regex::new(&pattern).ok()
        };

        let hides = |what: DemoShow| !config.show.contains(&what);

        let ip_regex = Regex::new(r"[0-9]{1,3}(?:\.[0-9]{1,3}){3}").expect("valid regex");

        let ipv6_run = Regex::new(r"[0-9A-Fa-f:.]+").expect("valid regex");
        // A MAC in colon or dash pairs, dotted quads (aabb.ccdd.eeff), or
        // twelve bare hex digits.
        let mac_regex = Regex::new(
            r"(?i)[0-9a-f]{2}(?:[:-][0-9a-f]{2}){5}|[0-9a-f]{4}\.[0-9a-f]{4}\.[0-9a-f]{4}|[0-9a-f]{12}",
        )
        .expect("valid regex");
        // An SSID quoted after "SSID", "connected to", or "disconnected
        // from", the shapes event messages name one in.
        let quoted_ssid =
            Regex::new(r#"(?i)\b(?:ssid|connected to|disconnected from)\s+"([^"\r\n]{1,32})""#)
                .expect("valid regex");

        Self {
            redact_patterns,
            keep_patterns,
            name_regex,
            ip_regex,
            ipv6_run,
            mac_regex,
            quoted_ssid,
            redact_ssids: hides(DemoShow::Ssids),
            redact_wan_ips: hides(DemoShow::WanIps),
            redact_macs: hides(DemoShow::Macs),
            redact_isp: hides(DemoShow::Isp),
            name_map: DashMap::new(),
            listed_names: DashMap::new(),
            ssid_map: DashMap::new(),
            own_ssids: DashMap::new(),
            #[cfg(feature = "tui")]
            client_macs: DashMap::new(),
            ip_map: DashMap::new(),
            ipv6_map: DashMap::new(),
            real_ips: DashMap::new(),
            mac_map: DashMap::new(),
            name_stand_ins: DashMap::new(),
            ssid_stand_ins: DashMap::new(),
            mac_stand_ins: DashMap::new(),
            #[cfg(feature = "tui")]
            hosts: DashMap::new(),
            name_counter: AtomicUsize::new(1),
            ssid_counter: AtomicUsize::new(1),
            wan_ip_counter: AtomicU32::new(0),
            ipv6_counter: AtomicU32::new(1),
        }
    }

    // ── Primitive sanitizers ───────────────────────────────────────

    /// Whether any name is replaced. Names go by a list of words from the
    /// config file, so without one they all stay.
    #[cfg(feature = "tui")]
    pub(crate) fn hides_names(&self) -> bool {
        !self.redact_patterns.is_empty()
    }

    /// Learn what names and text can hold before any is shown: the site's
    /// SSIDs, and the MACs of its clients. Returns whether one is new, since
    /// a list already on screen may hold it.
    #[cfg(feature = "tui")]
    pub(crate) fn learn(&self, broadcasts: &[Arc<WifiBroadcast>], clients: &[Arc<Client>]) -> bool {
        let mut new = false;
        for mac in clients.iter().filter_map(|client| client.hardware_mac()) {
            if self.redact_macs && !self.client_macs.contains_key(mac.as_str()) {
                self.client_macs.insert(mac.as_str().to_owned(), ());
                self.sanitize_mac(mac);
                new = true;
            }
        }
        // The WiFi list is empty for a profile without the Integration API,
        // so the clients' SSIDs count as well.
        let used = clients
            .iter()
            .filter_map(|client| client.wireless.as_ref()?.ssid.as_deref());
        for ssid in broadcasts.iter().map(|wifi| wifi.name.as_str()).chain(used) {
            if self.redact_ssids && !ssid.trim().is_empty() && !self.own_ssids.contains_key(ssid) {
                self.own_ssids.insert(ssid.to_owned(), ());
                self.sanitize_ssid(ssid);
                new = true;
            }
        }
        new
    }

    /// The stand-in for a whole name when it is one of the site's SSIDs, as
    /// a network's or an access point's often is, or holds a word to redact.
    /// A name can also be an address, or be labeled with one, so one that
    /// stays still has those redacted.
    pub fn sanitize_name(&self, name: &str) -> String {
        if self.own_ssids.contains_key(name) {
            return self.sanitize_ssid(name);
        }
        let lower = name.to_lowercase();
        let holds = |word: &String| lower.contains(word.as_str());
        if !self.redact_patterns.iter().any(holds) {
            return self.redact_addresses(name);
        }
        if !self.keep_patterns.iter().any(holds) {
            return self.deterministic_name(name);
        }
        let shown = self.redact_addresses(name);
        self.listed_names.insert(name.to_owned(), shown.clone());
        shown
    }

    pub fn sanitize_name_opt(&self, name: &Option<String>) -> Option<String> {
        name.as_ref().map(|n| self.sanitize_name(n))
    }

    fn redacts_ipv4(&self, ip: Ipv4Addr) -> bool {
        self.redact_wan_ips && is_public_ip(IpAddr::V4(ip))
    }

    fn sanitize_ipv4(&self, ip: Ipv4Addr) -> Ipv4Addr {
        if !self.redacts_ipv4(ip) {
            return ip;
        }
        *self.ip_map.entry(ip).or_insert_with(|| {
            let stand_in = ipv4_stand_in(self.wan_ip_counter.fetch_add(1, Ordering::Relaxed));
            self.real_ips.entry(stand_in.into()).or_insert(ip.into());
            stand_in
        })
    }

    pub fn sanitize_ip(&self, ip: IpAddr) -> IpAddr {
        match ip {
            IpAddr::V4(v4) => IpAddr::V4(self.sanitize_ipv4(v4)),
            IpAddr::V6(v6) if self.redacts_ipv6() => IpAddr::V6(self.sanitize_ipv6(v6)),
            IpAddr::V6(_) => ip,
        }
    }

    pub fn sanitize_ip_opt(&self, ip: &Option<IpAddr>) -> Option<IpAddr> {
        ip.map(|ip| self.sanitize_ip(ip))
    }

    /// The address that screens show as `shown`. A form opened on stand-ins
    /// hands them back, and the controller has never seen them. One that
    /// was never handed out is what the user typed.
    #[cfg(feature = "tui")]
    pub(crate) fn real_ip(&self, shown: IpAddr) -> IpAddr {
        self.real_ips.get(&shown).map_or(shown, |real| *real)
    }

    /// The stand-in for an IPv6 address: one per address, so the same
    /// address reads the same everywhere and two hosts never share one. A
    /// stand-in keeps its address's reach (global ones come from the
    /// documentation range), so a redacted link-local address still reads
    /// as link-local. Loopback, the unspecified address, documentation
    /// addresses, and stand-ins identify nothing and stay.
    pub fn sanitize_ipv6(&self, ip: Ipv6Addr) -> Ipv6Addr {
        let [first, second, ..] = ip.segments();
        if ip.is_loopback()
            || ip.is_unspecified()
            || (first, second) == (0x2001, 0xdb8)
            || self.real_ips.contains_key(&IpAddr::V6(ip))
        {
            return ip;
        }
        *self.ipv6_map.entry(ip).or_insert_with(|| {
            let index = self.ipv6_counter.fetch_add(1, Ordering::Relaxed);
            let prefix: u128 = match Ipv6Scope::of(&ip) {
                Ipv6Scope::Global => 0x2001_0db8_cafe << 80,
                Ipv6Scope::UniqueLocal => 0xfd00_0db8_cafe << 80,
                Ipv6Scope::LinkLocal => (0xfe80 << 112) + (0xcafe << 16),
            };
            let stand_in = Ipv6Addr::from_bits(prefix + u128::from(index));
            self.real_ips.insert(stand_in.into(), ip.into());
            stand_in
        })
    }

    /// Whether IPv6 addresses are redacted. A SLAAC address built from the
    /// host's MAC spells that MAC out, so redacting MACs redacts them too.
    fn redacts_ipv6(&self) -> bool {
        self.redact_wan_ips || self.redact_macs
    }

    /// `subnet`, an IPv6 address with an optional prefix length, with its
    /// address replaced.
    fn sanitize_ipv6_subnet(&self, subnet: &str) -> String {
        let (address, length) = subnet
            .split_once('/')
            .map_or((subnet, None), |(address, length)| (address, Some(length)));
        let Ok(address) = address.parse::<Ipv6Addr>() else {
            return self.sanitize_text(subnet);
        };
        let address = self.sanitize_ipv6(address);
        length.map_or_else(
            || address.to_string(),
            |length| format!("{address}/{length}"),
        )
    }

    /// The stand-in for an SSID. One that may be read is still a name.
    pub fn sanitize_ssid(&self, ssid: &str) -> String {
        if !self.redact_ssids {
            return self.sanitize_name(ssid);
        }
        if ssid.trim().is_empty() || self.ssid_stand_ins.contains_key(ssid) {
            return ssid.to_owned();
        }

        self.ssid_map
            .entry(ssid.to_owned())
            .or_insert_with(|| {
                let idx = self.ssid_counter.fetch_add(1, Ordering::Relaxed);
                let cute = CUTE_SSIDS[idx % CUTE_SSIDS.len()];
                let replacement = if idx < CUTE_SSIDS.len() {
                    cute.to_owned()
                } else {
                    format!("{cute} {}", idx / CUTE_SSIDS.len() + 1)
                };
                self.ssid_stand_ins.insert(replacement.clone(), ());
                replacement
            })
            .clone()
    }

    pub fn sanitize_mac(&self, mac: &MacAddress) -> MacAddress {
        if !self.redact_macs {
            return mac.clone();
        }

        let key = mac.as_str().to_owned();
        if self.mac_stand_ins.contains_key(&key) {
            return mac.clone();
        }
        if let Some(mapped) = self.mac_map.get(&key) {
            return MacAddress::new(mapped.value());
        }

        let hash = simple_hash(mac.as_str());
        let bytes = hash.to_le_bytes();
        let replacement = format!(
            "02:{:02x}:{:02x}:{:02x}:{:02x}:{:02x}",
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4]
        );
        self.mac_map.insert(key, replacement.clone());
        self.mac_stand_ins.insert(replacement.clone(), ());
        MacAddress::new(replacement)
    }

    /// Reverse an on-screen stand-in even when its client is now offline.
    #[cfg(feature = "tui")]
    pub(crate) fn client_mac(&self, shown: &MacAddress) -> Option<MacAddress> {
        if !self.redact_macs {
            return Some(shown.clone());
        }
        let mut matches = self
            .mac_map
            .iter()
            .filter(|pair| pair.value() == shown.as_str());
        let mac = MacAddress::new(matches.next()?.key());
        matches.next().is_none().then_some(mac)
    }

    pub fn sanitize_mac_opt(&self, mac: &Option<MacAddress>) -> Option<MacAddress> {
        mac.as_ref().map(|m| self.sanitize_mac(m))
    }

    /// Keep the host of a controller out of every error from here on.
    #[cfg(feature = "tui")]
    pub(crate) fn hide_host(&self, host: &str) {
        if !host.is_empty() {
            self.hosts.insert(host.to_owned(), ());
        }
    }

    /// Sanitize what went wrong. An error names the controller it could not
    /// reach, and that is as private as the names behind it.
    #[cfg(feature = "tui")]
    pub(crate) fn sanitize_error(&self, error: &str) -> String {
        self.hosts
            .iter()
            .fold(self.sanitize_text(error), |text, host| {
                text.replace(host.key().as_str(), "controller.example")
            })
    }

    /// Sanitize free text, such as an event message. SSIDs the sanitizer has
    /// mapped become their stand-ins first. A name from a list then reads as
    /// it does there, and every other word to redact is replaced by itself,
    /// also in a name that a list would keep: text does not say where a name
    /// ends. WAN addresses and MACs are redacted as their settings say.
    pub fn sanitize_text(&self, text: &str) -> String {
        if self.redact_ssids {
            for quoted in self.quoted_ssid.captures_iter(text) {
                self.sanitize_ssid(&quoted[1]);
            }
        }
        let stand_ins = spans_of(&self.ssid_stand_ins, text);
        let (mut result, _) = replace_known(text, &self.ssid_map, &stand_ins, str::eq);

        if let Some(ref re) = self.name_regex
            && re.is_match(&result)
        {
            let stand_ins = self.stand_in_spans(&result);
            let (named, mut settled) = replace_known(
                &result,
                &self.listed_names,
                &stand_ins,
                str::eq_ignore_ascii_case,
            );
            settled.extend(self.stand_in_spans(&named));
            result = re
                .replace_all(&named, |caps: &regex::Captures| {
                    let found = caps.get(0).map_or(0..0, |found| found.range());
                    if within(&settled, &found) {
                        caps[0].to_owned()
                    } else {
                        self.deterministic_name(&caps[0])
                    }
                })
                .into_owned();
        }

        self.redact_addresses(&result)
    }

    /// Replace the WAN addresses and MACs in `text`, as their settings
    /// say.
    pub(crate) fn redact_addresses(&self, text: &str) -> String {
        // IPv6 first: an IPv4-mapped address must reach its stand-in whole,
        // not with its IPv4 tail already replaced.
        let mut result = if self.redacts_ipv6() {
            self.redact_ipv6(text)
        } else {
            text.to_owned()
        };
        if self.redact_wan_ips {
            result = replace_whole(&self.ip_regex, &result, |span| {
                let ip = result.get(span)?.parse().ok()?;
                Some(self.sanitize_ipv4(ip).to_string())
            });
        }

        if self.redact_macs {
            result = replace_whole(&self.mac_regex, &result, |span| {
                let mac = result.get(span.clone())?;
                (!chained(&result, span))
                    .then(|| self.sanitize_mac(&MacAddress::new(mac)).to_string())
            });
            result = self.redact_glued_macs(&result);
        }

        result
    }

    /// Replace the MACs that a letter or digit touches, as in the hostname
    /// `BRW1C2D3E4F5A6B`. Only one that a list has shown is taken for a MAC
    /// there: twelve hex digits in a longer word are as likely part of an ID.
    fn redact_glued_macs(&self, text: &str) -> String {
        const DIGITS: usize = 12;
        let touches = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let mut out = String::with_capacity(text.len());
        let (mut kept, mut from) = (0, 0);
        while from + DIGITS <= text.len() {
            let end = from + DIGITS;
            let stand_in = text
                .get(from..end)
                .filter(|word| word.bytes().all(|b| b.is_ascii_hexdigit()))
                .filter(|_| {
                    touches(text.get(..from).and_then(|s| s.chars().next_back()))
                        || touches(text.get(end..).and_then(|s| s.chars().next()))
                })
                .and_then(|word| {
                    self.mac_map
                        .get(MacAddress::new(word).as_str())
                        .map(|mac| bare_mac(mac.value()))
                });
            if let Some(stand_in) = stand_in {
                out.push_str(text.get(kept..from).unwrap_or_default());
                out.push_str(&stand_in);
                kept = end;
                from = end;
            } else {
                from += 1;
            }
        }
        out.push_str(text.get(kept..).unwrap_or_default());
        out
    }

    pub fn sanitize_wan_ip_str(&self, ip_str: &str) -> String {
        if let Ok(ip) = ip_str.trim().parse::<Ipv6Addr>() {
            return if self.redacts_ipv6() {
                self.sanitize_ipv6(ip).to_string()
            } else {
                ip_str.to_owned()
            };
        }
        ip_str.parse().map_or_else(
            |_| ip_str.to_owned(),
            |ip| self.sanitize_ipv4(ip).to_string(),
        )
    }

    fn deterministic_name(&self, original: &str) -> String {
        if self.name_stand_ins.contains_key(original) {
            return original.to_owned();
        }
        let key = original.to_lowercase();
        if let Some(mapped) = self.name_map.get(&key) {
            self.listed_names
                .insert(original.to_owned(), mapped.clone());
            return mapped.clone();
        }

        let idx = self.name_counter.fetch_add(1, Ordering::Relaxed);
        let cute = CUTE_NAMES[idx % CUTE_NAMES.len()];
        let replacement = if idx < CUTE_NAMES.len() {
            cute.to_owned()
        } else {
            format!("{cute}-{}", idx / CUTE_NAMES.len() + 1)
        };
        self.name_map.insert(key, replacement.clone());
        self.listed_names
            .insert(original.to_owned(), replacement.clone());
        self.name_stand_ins.insert(replacement.clone(), ());
        replacement
    }

    /// Where stand-ins already sit in `text`. A redacted word found inside
    /// one is part of the stand-in, not a real name.
    fn stand_in_spans(&self, text: &str) -> Vec<Range<usize>> {
        let mut spans = spans_of(&self.name_stand_ins, text);
        spans.extend(spans_of(&self.ssid_stand_ins, text));
        spans
    }

    /// Whether `text` holds anything handed out as a stand-in, also inside a
    /// longer word: a name edited from what a screen shows, which must not
    /// be written back.
    #[cfg(feature = "tui")]
    pub(crate) fn holds_stand_in(&self, text: &str) -> bool {
        !self.stand_in_spans(text).is_empty()
            || self
                .mac_stand_ins
                .iter()
                .any(|mac| text.contains(mac.key().as_str()) || text.contains(&bare_mac(mac.key())))
            || self
                .real_ips
                .iter()
                .any(|ip| text.contains(&ip.key().to_string()))
    }

    /// Replace each IPv6 address in `text` with its documentation stand-in.
    ///
    /// An address is the longest stretch of a hex, colon, and dot run that
    /// parses as one and touches no letter or digit outside it, so it is
    /// found glued to a label (`addr:2001:db8::1`), before a colon or a
    /// prefix length, or at the end of a sentence. MACs and clock times
    /// never parse, and the letters around `::` in a Rust path keep it from
    /// counting. Loopback and the unspecified address identify nothing and
    /// stay.
    fn redact_ipv6(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut copied = 0;
        for run in self.ipv6_run.find_iter(text) {
            if run.as_str().matches(':').count() < 2 {
                continue;
            }
            let mut start = run.start();
            while start < run.end() {
                let Some((end, ip)) = ipv6_at(text, start, run.end()) else {
                    start += 1;
                    continue;
                };
                out.push_str(text.get(copied..start).unwrap_or_default());
                if ip.is_loopback() || ip.is_unspecified() {
                    out.push_str(text.get(start..end).unwrap_or_default());
                } else {
                    out.push_str(&self.sanitize_ipv6(ip).to_string());
                }
                copied = end;
                start = end;
            }
        }
        out.push_str(text.get(copied..).unwrap_or_default());
        out
    }

    // ── Entity-level sanitizers ────────────────────────────────────

    pub fn sanitize_device(&self, device: &Device) -> Device {
        let mut d = device.clone();
        // Addresses first: a name can spell out the MAC of its own device.
        if self.redact_macs {
            d.mac = self.sanitize_mac(&d.mac);
            d.uplink_device_mac = self.sanitize_mac_opt(&d.uplink_device_mac);
        }
        d.name = self.sanitize_name_opt(&d.name);
        // A port is labeled after what plugs into it, so its name gets the
        // stand-in that device or client shows under everywhere else.
        for port in &mut d.ports {
            port.name = self.sanitize_name_opt(&port.name);
        }
        d.ip = self.sanitize_ip_opt(&d.ip);
        if self.redacts_ipv6() {
            d.wan_ipv6 = d
                .wan_ipv6
                .as_deref()
                .map(|ip| self.sanitize_ipv6_subnet(ip));
            for ip in &mut d.ipv6_addresses {
                *ip = self.sanitize_ipv6(*ip);
            }
        }
        // A serial number is the MAC without its separators.
        d.serial = d.serial.map(|serial| self.redact_addresses(&serial));
        d
    }

    pub fn sanitize_client(&self, client: &Client) -> Client {
        let mut c = client.clone();
        // What a name can be made of goes first: the SSID the client is on
        // and its own MAC.
        if let Some(ref mut wi) = c.wireless {
            wi.ssid = wi.ssid.as_ref().map(|s| self.sanitize_ssid(s));
        }
        if self.redact_macs {
            // A client without an address keeps the stand-in for one, or a
            // masked one would pass for real.
            if let Some(mac) = client.hardware_mac() {
                c.mac = self.sanitize_mac(mac);
            }
            c.uplink_device_mac = self.sanitize_mac_opt(&c.uplink_device_mac);
            if let Some(ref mut wi) = c.wireless {
                wi.bssid = self.sanitize_mac_opt(&wi.bssid);
            }
        }
        c.name = self.sanitize_name_opt(&c.name);
        c.hostname = self.sanitize_name_opt(&c.hostname);
        // Networks are renamed by `sanitize_network`; the same mapping keeps
        // a client's network name matching its renamed network.
        c.network_name = self.sanitize_name_opt(&c.network_name);
        c.ip = self.sanitize_ip_opt(&c.ip);
        c.fixed_ip = c.fixed_ip.map(|ip| self.sanitize_ipv4(ip));
        if self.redacts_ipv6() {
            for ip in &mut c.ipv6_addresses {
                *ip = self.sanitize_ipv6(*ip);
            }
        }
        c
    }

    pub fn sanitize_network(&self, network: &Network) -> Network {
        let mut n = network.clone();
        n.name = self.sanitize_name(&n.name);
        n.subnet = n.subnet.map(|subnet| self.redact_addresses(&subnet));
        n.gateway_ip = n.gateway_ip.map(|ip| self.sanitize_ipv4(ip));
        n.ntp_server = self.sanitize_ip_opt(&n.ntp_server);
        n.tftp_server = n.tftp_server.map(|server| self.sanitize_text(&server));
        if let Some(dhcp) = &mut n.dhcp {
            // Stand-ins would be next to each other and make a pool of the
            // wrong size, so a redacted range reads as unknown.
            for bound in [&mut dhcp.range_start, &mut dhcp.range_stop] {
                *bound = bound.filter(|ip| !self.redacts_ipv4(*ip));
            }
            dhcp.gateway = dhcp.gateway.map(|ip| self.sanitize_ipv4(ip));
            for server in dhcp.dns_servers.iter_mut().chain(&mut dhcp.relay_servers) {
                *server = self.sanitize_ip(*server);
            }
        }
        for server in &mut n.ipv6_dns_servers {
            *server = self.sanitize_ip(*server);
        }
        if self.redacts_ipv6() {
            n.ipv6_prefix = n
                .ipv6_prefix
                .as_deref()
                .map(|subnet| self.sanitize_ipv6_subnet(subnet));
            for subnet in &mut n.ipv6_additional_subnets {
                *subnet = self.sanitize_ipv6_subnet(subnet);
            }
        }
        n
    }

    pub fn sanitize_event(&self, event: &Event) -> Event {
        let mut e = event.clone();
        e.ssid = e.ssid.as_deref().map(|ssid| self.sanitize_ssid(ssid));
        if self.redact_macs {
            e.device_mac = self.sanitize_mac_opt(&e.device_mac);
            e.client_mac = self.sanitize_mac_opt(&e.client_mac);
        }
        e.message = self.sanitize_text(&e.message);
        e
    }

    pub fn sanitize_alarm(&self, alarm: &Alarm) -> Alarm {
        let mut a = alarm.clone();
        a.ssid = a.ssid.as_deref().map(|ssid| self.sanitize_ssid(ssid));
        if self.redact_macs {
            a.device_mac = self.sanitize_mac_opt(&a.device_mac);
            a.client_mac = self.sanitize_mac_opt(&a.client_mac);
        }
        a.message = self.sanitize_text(&a.message);
        a
    }

    pub fn sanitize_wifi(&self, wifi: &WifiBroadcast) -> WifiBroadcast {
        let mut w = wifi.clone();
        w.name = self.sanitize_ssid(&w.name);
        w
    }

    pub fn sanitize_health(&self, health: &HealthSummary) -> HealthSummary {
        let mut h = health.clone();
        h.wan_ip = h.wan_ip.as_ref().map(|ip| self.sanitize_wan_ip_str(ip));
        h.gateways = h
            .gateways
            .as_ref()
            .map(|gws| gws.iter().map(|g| self.sanitize_wan_ip_str(g)).collect());
        // `extra` is the whole raw health payload, and the dashboard draws
        // addresses straight from it: the ISP gateway, the WAN IPv6, and
        // the DNS servers. They follow the WAN address setting like every
        // other address; the ISP has its own setting.
        h.extra = self.sanitize_json_value(&h.extra);
        if self.redact_isp {
            h.extra = self.sanitize_health_extra(&h.extra);
        }
        h
    }

    pub fn sanitize_firewall_policy(&self, policy: &FirewallPolicy) -> FirewallPolicy {
        let mut p = policy.clone();
        p.name = self.sanitize_name(&p.name);
        p.description = p.description.as_ref().map(|d| self.sanitize_text(d));
        p.source_summary = p.source_summary.as_ref().map(|s| self.sanitize_text(s));
        p.destination_summary = p
            .destination_summary
            .as_ref()
            .map(|s| self.sanitize_text(s));
        p.source.filter = p.source.filter.as_ref().map(|f| self.sanitize_filter(f));
        p.destination.filter = p
            .destination
            .filter
            .as_ref()
            .map(|f| self.sanitize_filter(f));
        p
    }

    /// A traffic filter with the addresses, MACs, and domains it names
    /// sanitized like any other drawn text: the Firewall screen's detail
    /// panel spells a filter out in full.
    fn sanitize_filter(&self, filter: &TrafficFilter) -> TrafficFilter {
        let clean = |items: &mut Vec<String>| {
            for item in items {
                *item = self.sanitize_text(item);
            }
        };
        let mut filter = filter.clone();
        match &mut filter {
            TrafficFilter::Network { mac_addresses, .. }
            | TrafficFilter::MacAddress { mac_addresses, .. } => clean(mac_addresses),
            TrafficFilter::IpAddress {
                addresses,
                mac_addresses,
                ..
            } => {
                clean(mac_addresses);
                for address in addresses {
                    match address {
                        IpSpec::Address { value } | IpSpec::Subnet { value } => {
                            *value = self.sanitize_text(value);
                        }
                        IpSpec::Range { start, stop } => {
                            *start = self.sanitize_text(start);
                            *stop = self.sanitize_text(stop);
                        }
                        IpSpec::MatchingList { .. } => {}
                    }
                }
            }
            TrafficFilter::Domain { domains, .. } => clean(domains),
            _ => {}
        }
        filter
    }

    pub fn sanitize_firewall_zone(&self, zone: &FirewallZone) -> FirewallZone {
        let mut z = zone.clone();
        z.name = self.sanitize_name(&z.name);
        z
    }

    pub fn sanitize_acl_rule(&self, rule: &AclRule) -> AclRule {
        let mut r = rule.clone();
        r.name = self.sanitize_name(&r.name);
        r.source_filter = None;
        r.destination_filter = None;
        r.enforcing_device_filter = None;
        r.network_id_filter = None;
        r.source_summary = r.source_summary.as_ref().map(|s| self.sanitize_text(s));
        r.destination_summary = r
            .destination_summary
            .as_ref()
            .map(|s| self.sanitize_text(s));
        r
    }

    pub fn sanitize_nat_policy(&self, policy: &NatPolicy) -> NatPolicy {
        let mut p = policy.clone();
        p.name = self.sanitize_name(&p.name);
        p.description = p.description.as_ref().map(|d| self.sanitize_text(d));
        p.dst_address = p.dst_address.as_ref().map(|a| self.sanitize_text(a));
        p.src_address = p.src_address.as_ref().map(|a| self.sanitize_text(a));
        p.translated_address = p.translated_address.as_ref().map(|a| self.sanitize_text(a));
        p
    }

    /// A record's name and answer are free text: either can hold a name to
    /// redact or a public address.
    pub fn sanitize_dns_policy(&self, record: &DnsPolicy) -> DnsPolicy {
        let mut r = record.clone();
        r.domain = self.sanitize_text(&r.domain);
        r.value = self.sanitize_text(&r.value);
        r.server_domain = r.server_domain.as_deref().map(|s| self.sanitize_text(s));
        r
    }

    /// A code lets anyone who reads it onto the hotspot, so a redacting
    /// session never shows one, whatever else it is set to hide. Its
    /// stand-in comes from the voucher's ID: there are few enough codes to
    /// find the one a stand-in was made from.
    pub fn sanitize_voucher(&self, voucher: &Voucher) -> Voucher {
        let mut v = voucher.clone();
        let stand_in = simple_hash(&format!("voucher {}", v.id)) % 10_000_000_000;
        v.code = format!("{stand_in:010}");
        v.name = v
            .name
            .as_deref()
            .map(|name| self.sanitize_text(&self.sanitize_name(name)));
        v
    }

    /// The far end of a VPN: an address like any other, or a host name.
    /// Public DNS turns a name into the address it stands for, so it goes
    /// with them. Documentation names say nothing and stay.
    fn sanitize_vpn_host(&self, host: &str) -> String {
        if !self.redact_wan_ips || host.parse::<IpAddr>().is_ok() || host.ends_with(".example") {
            return self.sanitize_wan_ip_str(host);
        }
        format!(
            "vpn-{:04x}.example",
            simple_hash(&host.to_lowercase()) & 0xFFFF
        )
    }

    /// A site's VPNs as the screen may show them. The raw records go: they
    /// hold everything the typed fields were taken from.
    pub fn sanitize_vpn_inventory(&self, vpn: &VpnInventory) -> VpnInventory {
        let host = |host: &mut Option<String>| {
            *host = host.as_deref().map(|host| self.sanitize_vpn_host(host));
        };
        // This end is an address, or the controller's word for any of them.
        let local = |address: &mut Option<String>| {
            *address = address.as_deref().map(|a| self.sanitize_wan_ip_str(a));
        };
        let name = |name: &mut String| *name = self.sanitize_text(&self.sanitize_name(name));
        let mut v = vpn.clone();
        for server in &mut v.servers {
            name(&mut server.name);
            local(&mut server.local_wan_ip);
            server.gateway_subnet = server
                .gateway_subnet
                .as_deref()
                .map(|subnet| self.redact_addresses(subnet));
            server.fields.clear();
        }
        for tunnel in &mut v.site_to_site {
            name(&mut tunnel.name);
            local(&mut tunnel.local_ip);
            host(&mut tunnel.remote_host);
            for subnet in &mut tunnel.remote_vpn_subnets {
                *subnet = self.sanitize_text(subnet);
            }
            tunnel.fields.clear();
        }
        for client in &mut v.clients {
            name(&mut client.name);
            client.username.iter_mut().for_each(name);
            host(&mut client.server_address);
            client.local_address = client
                .local_address
                .as_deref()
                .map(|a| self.sanitize_text(a));
            client.fields.clear();
        }
        for peer in v.peers.iter_mut().flatten() {
            name(&mut peer.name);
            peer.public_key = None;
            for address in [&mut peer.interface_ip, &mut peer.interface_ipv6]
                .into_iter()
                .flatten()
                .chain(&mut peer.allowed_ips)
            {
                *address = self.sanitize_text(address);
            }
            peer.fields.clear();
        }
        for connection in v.connections.iter_mut().flatten() {
            connection.name.iter_mut().for_each(name);
            connection.username.iter_mut().for_each(name);
            host(&mut connection.remote_address);
            connection.local_address = connection
                .local_address
                .as_deref()
                .map(|address| self.sanitize_text(address));
            connection.fields.clear();
        }
        for association in v.ipsec_sas.iter_mut().flatten() {
            association.name.iter_mut().for_each(name);
            host(&mut association.remote_ip);
            local(&mut association.local_ip);
            association.extra.clear();
        }
        for tunnel in v.magic_site_to_site.iter_mut().flatten() {
            for site in [
                &mut tunnel.name,
                &mut tunnel.local_site_name,
                &mut tunnel.remote_site_name,
            ] {
                site.iter_mut().for_each(name);
            }
            tunnel.fields.clear();
        }
        v
    }

    pub fn sanitize_rogue_ap(&self, ap: &RogueAp) -> RogueAp {
        let mut r = ap.clone();
        r.essid = r.essid.as_ref().map(|s| self.sanitize_ssid(s));
        // The same MAC mapping as every list, so a neighbor's BSSID that
        // is also one of ours shows the same stand-in in both.
        if self.redact_macs {
            r.bssid = self.sanitize_mac(&MacAddress::new(&r.bssid)).to_string();
            r.ap_mac = r
                .ap_mac
                .as_ref()
                .map(|mac| self.sanitize_mac(&MacAddress::new(mac)).to_string());
        }
        r
    }

    pub fn sanitize_rogue_aps(&self, v: &[RogueAp]) -> Vec<RogueAp> {
        v.iter().map(|ap| self.sanitize_rogue_ap(ap)).collect()
    }

    /// Sanitize a JSON payload such as a WiFi detail or a roam history
    /// row. The SSIDs its fields name are mapped first, so its text fields
    /// know every SSID the item carries, whatever order they come in.
    pub fn sanitize_json_value(&self, value: &serde_json::Value) -> serde_json::Value {
        self.map_json_ssids(value, None);
        self.clean_json(value, None)
    }

    fn map_json_ssids(&self, value: &serde_json::Value, parent: Option<&str>) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, field) in map {
                    if let Some(ssid) = json_ssid(key, parent, field) {
                        self.sanitize_ssid(ssid);
                    }
                    self.map_json_ssids(field, Some(key));
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    self.map_json_ssids(item, parent);
                }
            }
            _ => {}
        }
    }

    fn clean_json(&self, value: &serde_json::Value, parent: Option<&str>) -> serde_json::Value {
        match value {
            serde_json::Value::String(s) => serde_json::Value::String(self.sanitize_text(s)),
            serde_json::Value::Array(arr) => {
                serde_json::Value::Array(arr.iter().map(|v| self.clean_json(v, parent)).collect())
            }
            serde_json::Value::Object(map) => {
                let mut out = serde_json::Map::new();
                for (k, v) in map {
                    // Named fields map the way the lists map them; the rest
                    // is free text.
                    let clean = if let Some(ssid) = json_ssid(k, parent, v) {
                        serde_json::Value::String(self.sanitize_ssid(ssid))
                    } else if let (
                        "name" | "hostname" | "display_name" | "device_name",
                        serde_json::Value::String(name),
                    ) = (k.as_str(), v)
                    {
                        // A name can be an address: an access point nobody
                        // named reports its MAC. The text pass catches
                        // what the name mapping lets through.
                        serde_json::Value::String(self.sanitize_text(&self.sanitize_name(name)))
                    } else {
                        self.clean_json(v, Some(k))
                    };
                    out.insert(k.clone(), clean);
                }
                serde_json::Value::Object(out)
            }
            other => other.clone(),
        }
    }

    // ── Collection wrappers (for data bridge) ──────────────────────

    pub fn sanitize_devices(&self, v: &[Arc<Device>]) -> Arc<Vec<Arc<Device>>> {
        Arc::new(
            v.iter()
                .map(|d| Arc::new(self.sanitize_device(d)))
                .collect(),
        )
    }

    pub fn sanitize_clients(&self, v: &[Arc<Client>]) -> Arc<Vec<Arc<Client>>> {
        Arc::new(
            v.iter()
                .map(|c| Arc::new(self.sanitize_client(c)))
                .collect(),
        )
    }

    pub fn sanitize_networks(&self, v: &[Arc<Network>]) -> Arc<Vec<Arc<Network>>> {
        Arc::new(
            v.iter()
                .map(|n| Arc::new(self.sanitize_network(n)))
                .collect(),
        )
    }

    pub fn sanitize_events_vec(&self, v: &[Arc<Event>]) -> Vec<Arc<Event>> {
        v.iter().map(|e| Arc::new(self.sanitize_event(e))).collect()
    }

    pub fn sanitize_wifi_broadcasts(
        &self,
        v: &[Arc<WifiBroadcast>],
    ) -> Arc<Vec<Arc<WifiBroadcast>>> {
        Arc::new(v.iter().map(|w| Arc::new(self.sanitize_wifi(w))).collect())
    }

    pub fn sanitize_firewall_policies(
        &self,
        v: &[Arc<FirewallPolicy>],
    ) -> Arc<Vec<Arc<FirewallPolicy>>> {
        Arc::new(
            v.iter()
                .map(|p| Arc::new(self.sanitize_firewall_policy(p)))
                .collect(),
        )
    }

    pub fn sanitize_firewall_zones(&self, v: &[Arc<FirewallZone>]) -> Arc<Vec<Arc<FirewallZone>>> {
        Arc::new(
            v.iter()
                .map(|z| Arc::new(self.sanitize_firewall_zone(z)))
                .collect(),
        )
    }

    pub fn sanitize_acl_rules(&self, v: &[Arc<AclRule>]) -> Arc<Vec<Arc<AclRule>>> {
        Arc::new(
            v.iter()
                .map(|r| Arc::new(self.sanitize_acl_rule(r)))
                .collect(),
        )
    }

    pub fn sanitize_nat_policies(&self, v: &[Arc<NatPolicy>]) -> Arc<Vec<Arc<NatPolicy>>> {
        Arc::new(
            v.iter()
                .map(|p| Arc::new(self.sanitize_nat_policy(p)))
                .collect(),
        )
    }

    pub fn sanitize_dns_policies(&self, v: &[Arc<DnsPolicy>]) -> Arc<Vec<Arc<DnsPolicy>>> {
        Arc::new(
            v.iter()
                .map(|r| Arc::new(self.sanitize_dns_policy(r)))
                .collect(),
        )
    }

    pub fn sanitize_vouchers(&self, v: &[Arc<Voucher>]) -> Arc<Vec<Arc<Voucher>>> {
        Arc::new(
            v.iter()
                .map(|voucher| Arc::new(self.sanitize_voucher(voucher)))
                .collect(),
        )
    }

    pub fn sanitize_health_vec(&self, v: &[HealthSummary]) -> Arc<Vec<HealthSummary>> {
        Arc::new(v.iter().map(|h| self.sanitize_health(h)).collect())
    }

    // ── JSON sanitization for HealthSummary.extra ──────────────────

    fn sanitize_health_extra(&self, value: &serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::String(s) => serde_json::Value::String(self.sanitize_text(s)),
            serde_json::Value::Array(arr) => serde_json::Value::Array(
                arr.iter().map(|v| self.sanitize_health_extra(v)).collect(),
            ),
            serde_json::Value::Object(map) => {
                let mut out = serde_json::Map::new();
                for (k, v) in map {
                    let new_v = match k.as_str() {
                        "isp_name" | "isp_organization" => {
                            serde_json::Value::String("Demo ISP".to_owned())
                        }
                        "nameservers" => self.sanitize_nameservers(v),
                        _ => self.sanitize_health_extra(v),
                    };
                    out.insert(k.clone(), new_v);
                }
                serde_json::Value::Object(out)
            }
            other => other.clone(),
        }
    }

    fn sanitize_nameservers(&self, value: &serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Array(arr) => serde_json::Value::Array(
                arr.iter()
                    .map(|v| match v {
                        serde_json::Value::String(s) => {
                            serde_json::Value::String(self.sanitize_wan_ip_str(s))
                        }
                        other => other.clone(),
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

// ── Helpers ────────────────────────────────────────────────────────

fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => {
            !v4.is_private()
                && !v4.is_loopback()
                && !v4.is_link_local()
                && !v4.is_broadcast()
                && !v4.is_unspecified()
                && !is_cgnat(v4)
                && !is_documentation(v4)
                && !is_benchmark(v4)
        }
        IpAddr::V6(_) => false,
    }
}

fn is_cgnat(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    octets[0] == 100 && (64..=127).contains(&octets[1])
}

fn is_documentation(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    matches!(
        (octets[0], octets[1], octets[2]),
        (192, 0, 2) | (198, 51, 100) | (203, 0, 113)
    )
}

/// The range set aside for benchmarks, which no real host has.
fn is_benchmark(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    octets[0] == 198 && (octets[1] & 0xfe) == 18
}

/// The stand-in for the `index`th public address: the documentation ranges
/// first, then the benchmark range. A long session sees many public
/// addresses, firewall events alone name one after another, and two that
/// shared a stand-in could be mistaken for each other.
fn ipv4_stand_in(index: u32) -> Ipv4Addr {
    const DOCUMENTATION: [Ipv4Addr; 3] = [
        Ipv4Addr::new(198, 51, 100, 0),
        Ipv4Addr::new(203, 0, 113, 0),
        Ipv4Addr::new(192, 0, 2, 0),
    ];
    const HOSTS: u32 = 253;
    const BENCHMARK: Ipv4Addr = Ipv4Addr::new(198, 18, 0, 0);
    const BENCHMARK_SIZE: u32 = 1 << 17;

    let range = usize::try_from(index / HOSTS).unwrap_or(usize::MAX);
    match DOCUMENTATION.get(range) {
        Some(range) => Ipv4Addr::from_bits(range.to_bits() + 2 + index % HOSTS),
        None => Ipv4Addr::from_bits(BENCHMARK.to_bits() + index % BENCHMARK_SIZE),
    }
}

/// `text` with each match of `shape` that no letter or digit touches
/// replaced by what `stand_in` gives for it. `\b` in the shape would not do:
/// it takes an underscore for a letter and misses `WAN_8.8.4.1`. After a
/// match that stays, the search goes on one character later, since the real
/// one can overlap it, as in `mac12-aa-bb-cc-dd-ee-ff`. That holds for a
/// shape of ASCII characters only.
fn replace_whole(
    shape: &Regex,
    text: &str,
    stand_in: impl Fn(Range<usize>) -> Option<String>,
) -> String {
    let touches = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let mut out = String::with_capacity(text.len());
    let (mut kept, mut from) = (0, 0);
    while let Some(found) = shape.find_at(text, from) {
        let before = text.get(..found.start()).unwrap_or_default();
        let after = text.get(found.end()..).unwrap_or_default();
        let whole = !touches(before.chars().next_back()) && !touches(after.chars().next());
        if let Some(stand_in) = whole.then(|| stand_in(found.range())).flatten() {
            out.push_str(text.get(kept..found.start()).unwrap_or_default());
            out.push_str(&stand_in);
            kept = found.end();
            from = found.end();
        } else {
            from = found.start() + 1;
        }
    }
    out.push_str(text.get(kept..).unwrap_or_default());
    out
}

/// Where `text` holds any of `words`.
fn spans_of(words: &DashMap<String, ()>, text: &str) -> Vec<Range<usize>> {
    words
        .iter()
        .flat_map(|word| {
            let len = word.key().len();
            text.match_indices(word.key().as_str())
                .map(move |(start, _)| start..start + len)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Whether `found` lies inside one of `spans`.
fn within(spans: &[Range<usize>], found: &Range<usize>) -> bool {
    spans
        .iter()
        .any(|span| span.start <= found.start && found.end <= span.end)
}

/// `text` with every key of `known` that stands in it as a whole word, as
/// `same` compares them, replaced by its value, and where those values now
/// are. Longer keys win, a value once written is not scanned again, and
/// nothing inside `written`, the stand-ins the text came with, is touched.
fn replace_known(
    text: &str,
    known: &DashMap<String, String>,
    written: &[Range<usize>],
    same: fn(&str, &str) -> bool,
) -> (String, Vec<Range<usize>>) {
    if known.is_empty() {
        return (text.to_owned(), Vec::new());
    }
    let mut known: Vec<(String, String)> = known
        .iter()
        .filter(|entry| !entry.key().is_empty())
        .map(|entry| (entry.key().clone(), entry.value().clone()))
        .collect();
    known.sort_by_key(|(real, _)| std::cmp::Reverse(real.len()));

    let word_edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
    let mut out = String::with_capacity(text.len());
    let mut replaced = Vec::new();
    let mut rest = text;
    let mut before = None;
    while let Some(next) = rest.chars().next() {
        let at = text.len() - rest.len();
        let found = known.iter().find(|(real, _)| {
            word_edge(before)
                && rest.get(..real.len()).is_some_and(|head| same(head, real))
                && word_edge(
                    rest.get(real.len()..)
                        .and_then(|after| after.chars().next()),
                )
                && !within(written, &(at..at + real.len()))
        });
        let taken = if let Some((real, value)) = found {
            replaced.push(out.len()..out.len() + value.len());
            out.push_str(value);
            before = real.chars().last();
            real.len()
        } else {
            out.push(next);
            before = Some(next);
            next.len_utf8()
        };
        rest = rest.get(taken..).unwrap_or_default();
    }
    (out, replaced)
}

/// A MAC as hostnames spell it, without separators.
fn bare_mac(mac: &str) -> String {
    mac.replace(':', "")
}

/// Whether the MAC-shaped text at `span` is only part of something longer: a
/// chain of the same groups, such as `aabb.ccdd.eeff.0011`, or a UUID, whose
/// last group is twelve digits. A word like the one in `cafe-aabbccddeeff`
/// is no such group, whatever letters it is made of.
fn chained(text: &str, span: Range<usize>) -> bool {
    let before = text.get(..span.start).unwrap_or_default();
    let after = text.get(span.end..).unwrap_or_default();
    let mac = text.get(span).unwrap_or_default();
    let Some((group, separator)) = mac.char_indices().find(|(_, c)| !c.is_ascii_hexdigit()) else {
        return ends_as_a_uuid_begins(before);
    };
    let is_group = |word: &str| word.len() == group && word.chars().all(|c| c.is_ascii_hexdigit());
    let word_end = |c: char| !c.is_alphanumeric();
    let previous = before
        .strip_suffix(separator)
        .and_then(|rest| rest.rsplit(word_end).next());
    let next = after
        .strip_prefix(separator)
        .and_then(|rest| rest.split(word_end).next());
    previous.is_some_and(is_group) || next.is_some_and(is_group)
}

/// Whether `text` ends in all of a UUID but its last group.
fn ends_as_a_uuid_begins(text: &str) -> bool {
    let start = text.len().checked_sub("8bd4a0f2-1c3e-4a5b-9d6f-".len());
    start
        .and_then(|start| text.get(start..))
        .is_some_and(|groups| {
            groups.chars().all(|c| c == '-' || c.is_ascii_hexdigit())
                && groups.split('-').map(str::len).eq([8, 4, 4, 4, 0])
        })
}

/// The SSID a JSON field holds: an `ssid` or `essid` field, or the name of
/// a `WLAN` object, the shape roam history rows carry it in.
fn json_ssid<'a>(key: &str, parent: Option<&str>, value: &'a serde_json::Value) -> Option<&'a str> {
    let wlan_name =
        key == "name" && parent.is_some_and(|parent| parent.eq_ignore_ascii_case("wlan"));
    let holds_ssid =
        wlan_name || key.eq_ignore_ascii_case("ssid") || key.eq_ignore_ascii_case("essid");
    holds_ssid.then(|| value.as_str()).flatten()
}

/// The longest written IPv6 address is 45 characters, one with an IPv4
/// tail.
const MAX_IPV6_LEN: usize = 45;

/// The longest IPv6 address in `text` from `start` up to `limit` that no
/// letter or digit touches on either side, and where it ends. `start` and
/// `limit` fall inside a run of ASCII hex digits, colons, and dots.
fn ipv6_at(text: &str, start: usize, limit: usize) -> Option<(usize, Ipv6Addr)> {
    let glued = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    if glued(text.get(..start)?.chars().next_back()) {
        return None;
    }
    let longest = limit.min(start + MAX_IPV6_LEN);
    (start + 2..=longest).rev().find_map(|end| {
        if glued(text.get(end..)?.chars().next()) {
            return None;
        }
        let ip = text.get(start..end)?.parse::<Ipv6Addr>().ok()?;
        Some((end, ip))
    })
}

fn simple_hash(input: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::config::{DemoConfig, DemoShow};
    use crate::fixtures::{client, device, from_json};

    fn test_config() -> DemoConfig {
        DemoConfig {
            enabled: true,
            redact_names: vec!["Alice".into(), "Bob".into()],
            keep_names: vec!["Bliss".into()],
            show: vec![DemoShow::Macs, DemoShow::Isp],
            seed: None,
        }
    }

    #[test]
    fn a_vpn_shows_no_name_public_end_or_raw_record() {
        let vpn: unifly_api::VpnInventory = serde_json::from_value(serde_json::json!({
            "servers": [{
                "id": "s", "name": "Alice's VPN", "enabled": true,
                "vpn_type": "wireguard-server", "local_port": 51820, "local_wan_ip": "any",
                "interface": "wan", "gateway_subnet": "10.9.0.1/24",
                "radius_profile_id": null, "exposed_to_site_vpn": null,
                "fields": { "name": "Alice's VPN" },
            }],
            "site_to_site": [{
                "id": "t", "name": "Branch", "enabled": true, "vpn_type": "ipsec-vpn",
                "remote_site_id": null, "local_ip": "8.8.4.4", "interface": "wan",
                "remote_host": "branch.ddns.net", "remote_vpn_subnets": ["10.8.0.0/24"],
            }],
            "clients": [{
                "id": "c", "name": "Away", "enabled": true, "vpn_type": "openvpn-client",
                "server_address": "8.8.8.8", "server_port": 1194, "local_address": null,
                "username": "bob", "interface": null, "route_distance": null,
            }],
            "peers": [{
                "id": "p", "server_id": "s", "name": "alice-laptop",
                "interface_ip": "10.9.0.2", "interface_ipv6": null, "public_key": "a-key",
                "allowed_ips": ["10.9.0.2/32"], "has_private_key": false,
                "has_preshared_key": false,
            }],
            "connections": null,
            "ipsec_sas": [{
                "name": null, "remote_ip": "branch.ddns.net", "local_ip": "8.8.4.4",
                "state": "ESTABLISHED", "tx_bytes": null, "rx_bytes": null,
                "uptime": null, "ike_version": null,
            }],
            "magic_site_to_site": null,
        }))
        .expect("VPN fixture");
        let shown = Sanitizer::new(&test_config()).sanitize_vpn_inventory(&vpn);
        let text = serde_json::to_string(&shown).expect("JSON").to_lowercase();
        for real in ["alice", "bob", "8.8.", "ddns", "a-key"] {
            assert!(!text.contains(real), "{real} in {text}");
        }
        for kept in ["any", "10.9.0.1/24", "10.8.0.0/24"] {
            assert!(text.contains(kept), "{kept} missing from {text}");
        }
        // The tunnel still finds its association.
        let sas = shown.ipsec_sas.expect("associations");
        assert_eq!(shown.site_to_site[0].remote_host, sas[0].remote_ip);
    }

    fn hiding_addresses() -> Sanitizer {
        Sanitizer::new(&DemoConfig {
            show: vec![DemoShow::Isp],
            ..test_config()
        })
    }

    /// Fail if any field of `shown` holds one of the addresses the
    /// fixtures below use for real ones.
    fn assert_no_address(what: &str, shown: &impl serde::Serialize) {
        let text = serde_json::to_string(shown).expect("JSON").to_lowercase();
        for real in ["8.8.", "2607:f8b0", "aa:bb:cc", "aabbcc"] {
            assert!(!text.contains(real), "{what} shows {real}: {text}");
        }
    }

    #[test]
    fn no_field_of_a_network_shows_a_public_address() {
        let s = hiding_addresses();
        let network = s.sanitize_network(&from_json::<Network>(json!({
            "id": "n1", "name": "Uplink 8.8.4.1", "enabled": true, "management": "Gateway",
            "purpose": null, "is_default": false, "vlan_id": 40,
            "subnet": "8.8.4.1/28", "gateway_ip": "8.8.4.1",
            "dhcp": {
                "enabled": true, "range_start": "8.8.4.3", "range_stop": "8.8.4.12",
                "lease_time_secs": 86400, "dns_servers": ["8.8.8.8", "2607:f8b0::8", "10.0.0.2"],
                "gateway": "8.8.4.1", "relay_servers": ["8.8.4.2"],
            },
            "ipv6_enabled": true, "ipv6_mode": "Static", "ipv6_prefix": "2607:f8b0:1::1/64",
            "ipv6_additional_subnets": ["2607:f8b0:2::1/64"], "dhcpv6_enabled": true,
            "dhcpv6_range_start": "::2", "dhcpv6_range_stop": "::ffff", "slaac_enabled": true,
            "ipv6_dns_servers": ["2607:f8b0::9", "8.8.8.9"], "ipv6_ra_priority": null,
            "ipv6_wan_id": null, "ntp_server": "8.8.8.10", "pxe_enabled": true,
            "tftp_server": "8.8.8.11", "firewall_zone_id": null, "isolation_enabled": false,
            "internet_access_enabled": true, "mdns_forwarding_enabled": false,
            "cellular_backup_enabled": false, "origin": null,
        })));
        assert_no_address("a network", &network);
        // The gateway reads the same in both fields, and the subnet keeps
        // its size.
        let gateway = network.gateway_ip.expect("a gateway");
        assert_eq!(network.subnet, Some(format!("{gateway}/28")));
        let dhcp = network.dhcp.expect("a DHCP server");
        assert_eq!(dhcp.gateway, Some(gateway));
        assert_eq!(dhcp.dns_servers.len(), 3);
        assert_eq!(dhcp.dns_servers[2].to_string(), "10.0.0.2");
        // Two stand-ins would draw a pool of the wrong size.
        assert_eq!((dhcp.range_start, dhcp.range_stop), (None, None));
        assert_eq!(network.dhcpv6_range_start.as_deref(), Some("::2"));
    }

    #[test]
    fn no_field_of_a_device_or_client_shows_a_public_address_or_a_mac() {
        let s = hiding_addresses();
        let mut gateway = (*device(
            "d1",
            Some("GW 8.8.4.1"),
            "aa:bb:cc:00:00:01",
            Some("8.8.4.1"),
        ))
        .clone();
        gateway.serial = Some("AABBCC000001".into());
        gateway.wan_ipv6 = Some("2607:f8b0::1/64".into());
        gateway.ipv6_addresses = vec!["2607:f8b0::2".parse().expect("IPv6")];
        gateway.uplink_device_mac = Some(MacAddress::new("aa:bb:cc:00:00:02"));
        gateway.ports = serde_json::from_value(json!([{
            "index": 1, "name": "ISP 8.8.4.2", "state": "Up", "speed_mbps": null,
            "max_speed_mbps": null, "connector": null, "poe": null,
        }]))
        .expect("port fixture");
        assert_no_address("a device", &s.sanitize_device(&gateway));

        let mut host = (*client(
            "aa:bb:cc:00:00:03",
            "host-8.8.4.5",
            "aa:bb:cc:00:00:03",
            Some("8.8.4.5"),
        ))
        .clone();
        host.fixed_ip = Some("8.8.4.5".parse().expect("IPv4"));
        host.network_name = Some("Uplink 8.8.4.1".into());
        host.ipv6_addresses = vec!["2607:f8b0::5".parse().expect("IPv6")];
        let shown = s.sanitize_client(&host);
        assert_eq!(shown.fixed_ip.map(IpAddr::V4), shown.ip);
        assert_eq!(shown.network_name, Some(s.sanitize_name("Uplink 8.8.4.1")));
        assert_no_address("a client", &shown);

        // Its record's ID stands in for the address a VPN client lacks.
        host.mac = MacAddress::new("9b2f6c1e-7a3d-4c5b-8e9f-0a1b2c3d4e5f");
        assert_eq!(s.sanitize_client(&host).hardware_mac(), None);
    }

    #[test]
    fn no_field_of_a_rule_or_vpn_shows_a_public_address_or_a_mac() {
        let s = hiding_addresses();
        let endpoint = json!({ "zone_id": null, "filter": null });
        let policy = s.sanitize_firewall_policy(&from_json::<FirewallPolicy>(json!({
            "id": "p1", "name": "Block 8.8.4.6", "description": "from 8.8.4.6", "enabled": true,
            "index": 1, "action": "Block", "ip_version": "Both", "source": endpoint,
            "destination": endpoint, "source_summary": "8.8.4.6",
            "destination_summary": "aa:bb:cc:00:00:04", "protocol_summary": null,
            "schedule": null, "ipsec_mode": null, "connection_states": [],
            "logging_enabled": false, "origin": null,
        })));
        assert_no_address("a firewall policy", &policy);
        let zone = s.sanitize_firewall_zone(&from_json::<FirewallZone>(json!({
            "id": "z1", "name": "Vendor 8.8.4.7", "network_ids": [], "origin": null,
        })));
        assert_no_address("a firewall zone", &zone);
        let rule = s.sanitize_acl_rule(&from_json::<AclRule>(json!({
            "id": "a1", "name": "Camera aa:bb:cc:00:00:05", "enabled": true, "index": 1,
            "rule_type": "Mac", "action": "Block", "source_summary": "8.8.4.8",
            "destination_summary": "aa:bb:cc:00:00:05",
            "source_filter": { "mac": "aa:bb:cc:00:00:05" }, "destination_filter": null,
            "enforcing_device_filter": null, "protocol_filter": null,
            "network_id_filter": null, "origin": null,
        })));
        assert_no_address("an ACL rule", &rule);
        let nat = s.sanitize_nat_policy(&from_json::<NatPolicy>(json!({
            "id": "t1", "name": "8.8.4.9 to NAS", "description": "8.8.4.9", "enabled": true,
            "nat_type": "Destination", "interface_id": null, "protocol": "tcp",
            "src_address": "8.8.4.9", "src_port": null, "dst_address": "8.8.4.10/31",
            "dst_port": "443", "translated_address": "10.0.0.9", "translated_port": null,
            "rule_index": null, "origin": null,
        })));
        assert_no_address("a NAT rule", &nat);

        let vpn = s.sanitize_vpn_inventory(&VpnInventory {
            servers: vec![
                serde_json::from_value(json!({
                    "id": "s", "name": "Office 8.8.4.11", "enabled": true,
                    "vpn_type": "wireguard-server", "local_port": 51820,
                    "local_wan_ip": "8.8.4.11", "interface": "wan",
                    "gateway_subnet": "8.8.5.1/28", "radius_profile_id": null,
                    "exposed_to_site_vpn": null, "fields": {},
                }))
                .expect("VPN server fixture"),
            ],
            ..VpnInventory::default()
        });
        assert_no_address("a VPN server", &vpn);
    }

    /// A name to redact is redacted whatever carries it: SSIDs that stay
    /// readable are still names.
    #[test]
    fn an_ssid_left_readable_still_hides_a_redacted_name() {
        let s = Sanitizer::new(&DemoConfig {
            show: vec![DemoShow::Ssids, DemoShow::Macs, DemoShow::Isp],
            ..test_config()
        });
        assert_eq!(s.sanitize_ssid("Guest"), "Guest");
        let shown = s.sanitize_ssid("Alice's WiFi");
        assert!(!shown.contains("Alice"), "{shown}");
    }

    #[test]
    fn a_policy_filter_shows_no_real_wan_address_or_mac() {
        let policy: FirewallPolicy = serde_json::from_value(serde_json::json!({
            "id": "p1", "name": "Vendor session", "description": null, "enabled": true,
            "index": 1, "action": "Allow", "ip_version": "Both",
            "source": { "zone_id": null, "filter": {
                "kind": "ip_address", "match_opposite": false,
                "addresses": [
                    { "kind": "address", "value": "8.8.4.4" },
                    { "kind": "range", "start": "8.8.8.1", "stop": "8.8.8.9" }
                ],
                "mac_addresses": ["aa:bb:cc:dd:ee:ff"]
            }},
            "destination": { "zone_id": null, "filter": null },
            "source_summary": null, "destination_summary": null,
            "protocol_summary": null, "schedule": null, "ipsec_mode": null,
            "connection_states": [], "logging_enabled": false, "origin": null
        }))
        .expect("policy fixture");
        let sanitizer = hiding_addresses();

        let shown = sanitizer.sanitize_firewall_policy(&policy);

        let filter = serde_json::to_string(&shown.source.filter).expect("filter JSON");
        for real in ["8.8.4.4", "8.8.8.1", "8.8.8.9", "aa:bb:cc:dd:ee:ff"] {
            assert!(!filter.contains(real), "{real} survived: {filter}");
        }
    }

    #[test]
    fn a_devices_port_labels_are_redacted_like_names() {
        let mut switch = (*device("d1", Some("sw-core"), "aa:bb:cc:00:00:01", None)).clone();
        switch.ports = serde_json::from_value(serde_json::json!([
            { "index": 1, "name": "Alice's desk", "state": "Up", "speed_mbps": 1000,
              "max_speed_mbps": 1000, "connector": "Rj45", "poe": null },
            { "index": 2, "name": "Port 2", "state": "Down", "speed_mbps": null,
              "max_speed_mbps": 1000, "connector": "Rj45", "poe": null },
            { "index": 3, "name": null, "state": "Down", "speed_mbps": null,
              "max_speed_mbps": 1000, "connector": "Rj45", "poe": null }
        ]))
        .expect("port fixtures");
        let sanitizer = Sanitizer::new(&test_config());

        let shown = sanitizer.sanitize_device(&switch);

        let label = shown.ports[0].name.as_deref().expect("a label");
        assert!(!label.contains("Alice"), "{label}");
        assert_eq!(
            label,
            sanitizer.sanitize_name("Alice's desk"),
            "the same stand-in the port's profile shows once it loads"
        );
        assert_eq!(shown.ports[1].name.as_deref(), Some("Port 2"));
        assert_eq!(shown.ports[2].name, None);
    }

    #[test]
    fn redacted_name_is_replaced() {
        let s = Sanitizer::new(&test_config());
        let result = s.sanitize_name("Alice's iPhone");
        assert_ne!(result, "Alice's iPhone");
        assert!(CUTE_NAMES.iter().any(|&n| result.starts_with(n)));
    }

    #[test]
    fn kept_name_is_preserved() {
        let s = Sanitizer::new(&test_config());
        assert_eq!(s.sanitize_name("Bliss"), "Bliss");
    }

    #[test]
    fn unmatched_name_is_preserved() {
        let s = Sanitizer::new(&test_config());
        assert_eq!(s.sanitize_name("Living Room AP"), "Living Room AP");
    }

    #[test]
    fn deterministic_name_mapping() {
        let s = Sanitizer::new(&test_config());
        let first = s.sanitize_name("Alice");
        let second = s.sanitize_name("Alice");
        assert_eq!(first, second);
    }

    #[test]
    fn public_ip_is_replaced() {
        let s = Sanitizer::new(&test_config());
        let public = "8.8.8.8".parse().expect("valid IP");
        let result = s.sanitize_ip(public);
        assert_ne!(result, public);
        match result {
            IpAddr::V4(v4) => {
                assert_eq!(v4.octets()[0], 198);
                assert_eq!(v4.octets()[1], 51);
                assert_eq!(v4.octets()[2], 100);
            }
            IpAddr::V6(_) => panic!("expected IPv4"),
        }
    }

    #[test]
    fn private_ip_is_kept() {
        let s = Sanitizer::new(&test_config());
        let private: IpAddr = "192.168.1.1".parse().expect("valid IP");
        assert_eq!(s.sanitize_ip(private), private);
    }

    #[test]
    fn historical_session_event_seeds_unquoted_ssid_before_redaction() {
        let raw: unifly_api::session_models::SessionEvent =
            serde_json::from_value(serde_json::json!({
                "_id": "event-1", "key": "EVT_WU_Connected", "datetime": "2026-11-06T01:00:00Z",
                "msg": "Client connected to {essid}", "essid": "Retired Secret Network"
            }))
            .expect("session event");
        let event = Event::from(raw);
        assert_eq!(event.ssid.as_deref(), Some("Retired Secret Network"));
        let sanitizer = Sanitizer::new(&test_config());
        let clean = sanitizer.sanitize_event(&event);
        let stand_in = sanitizer.sanitize_ssid("Retired Secret Network");
        assert_eq!(clean.ssid.as_deref(), Some(stand_in.as_str()));
        assert_eq!(clean.message, format!("Client connected to {stand_in}"));
        assert!(
            !serde_json::to_string(&clean)
                .expect("JSON")
                .contains("Retired Secret Network")
        );
    }

    #[test]
    fn modern_and_websocket_events_preserve_ssid_redaction_context() {
        let modern: unifly_api::session::system_log::SystemLogEntry =
            serde_json::from_value(serde_json::json!({
                "timestamp": 1_794_001_000_000_i64,
                "message_raw": "Client connected to {WLAN}",
                "parameters": { "WLAN": { "name": "Historical Modern SSID" } }
            }))
            .expect("modern entry");
        let websocket: unifly_api::websocket::UnifiEvent =
            serde_json::from_value(serde_json::json!({
                "key": "EVT_WU_Connected", "subsystem": "wlan", "site_id": "default",
                "datetime": "2026-11-06T01:00:00Z", "msg": "Client connected to {ssid}",
                "ssid": "Historical Websocket SSID"
            }))
            .expect("WebSocket event");
        let sanitizer = Sanitizer::new(&test_config());
        for event in [
            Event::try_from(modern).expect("modern event"),
            Event::from(websocket),
        ] {
            let raw_ssid = event.ssid.as_deref().expect("SSID retained");
            let clean = sanitizer.sanitize_event(&event);
            let stand_in = sanitizer.sanitize_ssid(raw_ssid);
            assert_eq!(clean.ssid.as_deref(), Some(stand_in.as_str()));
            assert_eq!(clean.message, format!("Client connected to {stand_in}"));
            assert!(
                !serde_json::to_string(&clean)
                    .expect("JSON")
                    .contains(raw_ssid)
            );
        }
    }

    #[test]
    fn modern_wlan_parameter_shapes_seed_retired_ssids_before_rendering() {
        use serde_json::json;
        for wlan in [
            json!("Retired Net"),
            json!({"hostname": "Retired Net"}),
            json!({"name": "", "hostname": "Retired Net"}),
            json!({"id": "Retired Net"}),
            json!({"value": "Retired Net"}),
        ] {
            let entry: unifly_api::session::system_log::SystemLogEntry =
                serde_json::from_value(json!({
                    "timestamp": 1_794_001_000_000_i64,
                    "message_raw": "Client joined {WLAN}",
                    "parameters": {"WLAN": wlan}
                }))
                .expect("system log");
            let event = Event::try_from(entry).expect("event");
            assert_eq!(event.ssid.as_deref(), Some("Retired Net"));
            let sanitizer = Sanitizer::new(&test_config());
            let clean = sanitizer.sanitize_event(&event);
            assert_eq!(
                clean.message,
                format!("Client joined {}", sanitizer.sanitize_ssid("Retired Net"))
            );
            assert!(
                !serde_json::to_string(&clean)
                    .expect("JSON")
                    .contains("Retired Net")
            );
        }
    }

    #[test]
    fn blank_ssids_do_not_consume_stand_ins_or_hide_legacy_fallback() {
        let sanitizer = Sanitizer::new(&test_config());
        assert_eq!(sanitizer.sanitize_ssid(""), "");
        assert_eq!(sanitizer.ssid_counter.load(Ordering::Relaxed), 1);
        let entry: unifly_api::session::models::SessionEvent =
            serde_json::from_value(serde_json::json!({
                "_id": "event", "essid": "", "ssid": "Retired Net", "msg": "Joined {ssid}"
            }))
            .expect("session event");
        let clean = sanitizer.sanitize_event(&Event::from(entry));
        assert!(
            !serde_json::to_string(&clean)
                .expect("JSON")
                .contains("Retired Net")
        );
    }

    #[test]
    fn concurrent_ssid_and_public_ip_calls_publish_one_mapping() {
        let sanitizer = Sanitizer::new(&test_config());
        let barrier = std::sync::Barrier::new(16);
        let values = std::thread::scope(|scope| {
            let tasks: Vec<_> = (0..16)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        (
                            sanitizer.sanitize_ssid("Shared Network"),
                            sanitizer.sanitize_ip("8.8.4.4".parse().expect("public IP")),
                        )
                    })
                })
                .collect();
            tasks
                .into_iter()
                .map(|task| task.join().expect("thread"))
                .collect::<Vec<_>>()
        });
        assert!(values.iter().all(|value| value == &values[0]));
        assert_eq!(sanitizer.ssid_counter.load(Ordering::Relaxed), 2);
        assert_eq!(sanitizer.wan_ip_counter.load(Ordering::Relaxed), 1);
        assert_eq!(sanitizer.sanitize_ssid(&values[0].0), values[0].0);
        assert_eq!(sanitizer.sanitize_ip(values[0].1), values[0].1);
    }

    #[test]
    fn every_public_address_has_its_own_stand_in() {
        let sanitizer = Sanitizer::new(&test_config());
        let real: Vec<IpAddr> = (0..2_000_u32)
            .map(|index| IpAddr::V4(Ipv4Addr::from_bits(0x0808_0000 + index)))
            .collect();
        let shown: Vec<IpAddr> = real.iter().map(|ip| sanitizer.sanitize_ip(*ip)).collect();

        assert_eq!(shown[0].to_string(), "198.51.100.2");
        let distinct: std::collections::HashSet<_> = shown.iter().collect();
        assert_eq!(distinct.len(), real.len());
        for (real, shown) in real.iter().zip(&shown) {
            assert_ne!(real, shown);
            assert_eq!(sanitizer.sanitize_ip(*shown), *shown, "redacted twice");
        }
    }

    #[cfg(feature = "tui")]
    #[test]
    fn a_stand_in_leads_back_to_its_address_and_anything_else_is_as_typed() {
        let sanitizer = Sanitizer::new(&test_config());
        let ip = |text: &str| text.parse::<IpAddr>().expect("address");
        for real in ["8.8.8.8", "2606:4700::1111", "fe80::1", "10.40.0.1"] {
            let shown = sanitizer.sanitize_ip(ip(real));
            assert_eq!(sanitizer.real_ip(shown), ip(real));
        }
        for typed in ["9.9.9.9", "198.51.100.200", "2001:db8::5"] {
            assert_eq!(sanitizer.real_ip(ip(typed)), ip(typed));
        }
    }

    #[cfg(feature = "tui")]
    #[test]
    fn a_text_edited_from_a_shown_one_holds_the_stand_in() {
        let sanitizer = hiding_addresses();
        let mac = MacAddress::new("aa:bb:cc:dd:ee:ff");
        for shown in [
            sanitizer.sanitize_name("Alice's desk"),
            sanitizer.sanitize_ssid("HomeNet"),
            sanitizer.sanitize_name("WAN 8.8.4.1"),
            sanitizer.sanitize_name("tunnel 2606:4700::1111"),
            sanitizer.sanitize_mac(&mac).to_string(),
        ] {
            for edited in [
                shown.clone(),
                format!("{shown}2"),
                format!("old {shown} rack"),
            ] {
                assert!(sanitizer.holds_stand_in(&edited), "{edited}");
            }
        }
        for typed in ["Alice's desk", "HomeNet", "cam-dock", "WAN 10.0.0.1", ""] {
            assert!(!sanitizer.holds_stand_in(typed), "{typed}");
        }
    }

    #[test]
    fn ssid_is_replaced_when_enabled() {
        let s = Sanitizer::new(&test_config());
        let result = s.sanitize_ssid("MyHomeWifi");
        assert_ne!(result, "MyHomeWifi");
        assert!(CUTE_SSIDS.iter().any(|&n| result.starts_with(n)));
    }

    #[test]
    fn text_sanitization_replaces_names_and_ips() {
        let s = Sanitizer::new(&test_config());
        let text = "Alice connected from 73.45.67.89 to the network";
        let result = s.sanitize_text(text);
        assert!(!result.contains("Alice"));
        assert!(!result.contains("73.45.67.89"));
        assert!(result.contains("198.51.100."));
    }

    #[test]
    fn text_preserves_private_ips() {
        let s = Sanitizer::new(&test_config());
        let text = "Client at 192.168.1.50";
        let result = s.sanitize_text(text);
        assert!(result.contains("192.168.1.50"));
    }

    #[test]
    fn text_keeps_macs_times_and_paths_when_macs_may_show() {
        let s = Sanitizer::new(&DemoConfig {
            show: vec![DemoShow::Macs],
            ..DemoConfig::default()
        });
        for text in [
            "Device not found: aa:bb:cc:dd:ee:ff at 12:34:56 via unifly::tui",
            "AA-BB-CC-DD-EE-FF roamed at 09:41",
            "error in unifly_api::controller::refresh: timed out",
            "ratio 10:20:30, std::io::Error, a :: b",
        ] {
            assert_eq!(s.sanitize_text(text), text);
        }
    }

    #[test]
    fn demo_alone_hides_all_but_the_names_it_has_no_words_for() {
        let s = Sanitizer::new(&DemoConfig::default());
        let mac = MacAddress::new("aa:bb:cc:dd:ee:ff");
        assert_ne!(s.sanitize_mac(&mac), mac);
        assert_ne!(s.sanitize_ssid("Alice's WiFi"), "Alice's WiFi");
        assert_eq!(s.sanitize_name("Alice's Phone"), "Alice's Phone");
    }

    #[cfg(feature = "tui")]
    #[test]
    fn names_are_hidden_only_once_there_are_words_for_them() {
        assert!(!Sanitizer::new(&DemoConfig::default()).hides_names());
        assert!(Sanitizer::new(&test_config()).hides_names());
    }

    #[test]
    fn a_hostname_made_of_a_known_mac_hides_it() {
        let s = Sanitizer::new(&DemoConfig::default());
        let mac = s.sanitize_mac(&MacAddress::new("1c:2d:3e:4f:5a:6b"));
        let bare = mac.as_str().replace(':', "");
        for (name, shown) in [
            ("BRW1C2D3E4F5A6B", format!("BRW{bare}")),
            ("RINCON_1C2D3E4F5A6B01400", format!("RINCON_{bare}01400")),
            ("ESP321c2d3e4f5a6b", format!("ESP32{bare}")),
        ] {
            assert_eq!(s.sanitize_name(name), shown);
            assert_eq!(
                s.sanitize_name(&shown),
                shown,
                "a stand-in was mapped again"
            );
        }
        // Nothing has said that these digits are a MAC.
        assert_eq!(s.sanitize_name("job9f8e7d6c5b4a3"), "job9f8e7d6c5b4a3");
    }

    #[test]
    fn a_client_named_after_its_own_mac_hides_it() {
        let printer = client("Printer", "BRW1C2D3E4F5A6B", "1c:2d:3e:4f:5a:6b", None);
        let shown = Sanitizer::new(&DemoConfig::default()).sanitize_client(&printer);
        let hostname = shown.hostname.expect("hostname");
        assert!(!hostname.contains("1C2D3E4F5A6B"), "{hostname}");
    }

    #[test]
    fn text_shows_a_listed_name_as_the_lists_do() {
        let s = Sanitizer::new(&DemoConfig {
            redact_names: vec!["alice".into()],
            keep_names: vec!["printer".into()],
            ..DemoConfig::default()
        });
        let shown = s.sanitize_name("Alice Smith's iPhone");
        for text in ["Alice Smith's iPhone roamed", "alice smith's iphone roamed"] {
            assert_eq!(s.sanitize_text(text), format!("{shown} roamed"));
        }

        // A name to keep is one only a list can tell.
        let unlisted = s.sanitize_text("Alice Printer is offline");
        assert!(!unlisted.contains("Alice"), "{unlisted}");
        assert_eq!(s.sanitize_name("Alice Printer"), "Alice Printer");
        s.sanitize_name("alice");
        assert_eq!(
            s.sanitize_text("Alice Printer is offline"),
            "Alice Printer is offline"
        );
    }

    #[test]
    fn a_word_to_keep_nearby_does_not_show_another_name() {
        let s = Sanitizer::new(&DemoConfig {
            redact_names: vec!["alice".into(), "bob".into()],
            keep_names: vec!["printer".into(), "pixel".into()],
            ..DemoConfig::default()
        });
        s.sanitize_name("alice-printer");
        for text in [
            "client=alice-phone,ap=printer-room",
            r#"{"name":"alice-phone","group":"printer"}"#,
            "https://portal/alice?from=printer",
            "alice-phoneがprinterに接続しました",
            "bob/alice",
            "alice-printer2 joined",
        ] {
            let shown = s.sanitize_text(text);
            assert!(!shown.contains("alice"), "{shown}");
        }
    }

    #[cfg(feature = "tui")]
    #[test]
    fn a_network_named_like_a_site_ssid_shares_the_stand_in() {
        let on = |ssid: &str| {
            let mut held = (*client("Phone", "", "1c:2d:3e:4f:5a:6b", None)).clone();
            held.wireless =
                Some(serde_json::from_value(json!({ "ssid": ssid })).expect("wireless"));
            Arc::new(held)
        };
        let s = Sanitizer::new(&DemoConfig::default());
        s.sanitize_ssid("IoT");
        assert_eq!(s.sanitize_name("IoT"), "IoT", "a neighbor's SSID");

        assert!(s.learn(&[], &[on("Smith Family WiFi")]));
        assert!(!s.learn(&[], &[on("Smith Family WiFi")]));
        let ssid = s.sanitize_ssid("Smith Family WiFi");
        assert_eq!(s.sanitize_name("Smith Family WiFi"), ssid);
        assert_eq!(s.sanitize_name("Cameras"), "Cameras");

        let shown = Sanitizer::new(&DemoConfig {
            show: vec![DemoShow::Ssids, DemoShow::Macs],
            ..DemoConfig::default()
        });
        assert!(!shown.learn(&[], &[on("Smith Family WiFi")]));
        assert_eq!(
            shown.sanitize_name("Smith Family WiFi"),
            "Smith Family WiFi"
        );
    }

    /// Port labels are often a client's hostname, and the devices are on
    /// screen before a client joins.
    #[cfg(feature = "tui")]
    #[test]
    fn a_client_that_joins_is_new_even_after_an_event_named_it() {
        let printer = client("Printer", "", "1c:2d:3e:4f:5a:6b", None);
        let s = Sanitizer::new(&DemoConfig::default());
        s.sanitize_text("1c:2d:3e:4f:5a:6b joined");
        assert!(s.learn(&[], std::slice::from_ref(&printer)));
        assert!(!s.learn(&[], &[printer]));
        let label = s.sanitize_name("BRW1C2D3E4F5A6B");
        assert!(!label.contains("1C2D3E4F5A6B"), "{label}");
    }

    #[test]
    fn an_ssid_stand_in_in_text_is_not_mapped_again() {
        let s = Sanitizer::new(&DemoConfig::default());
        let (shown, word) = (0..20)
            .map(|n| s.sanitize_ssid(&format!("office-{n}")))
            .find_map(|shown| Some((shown.clone(), shown.split_once(' ')?.0.to_owned())))
            .expect("a stand-in of two words");
        // Another network goes by a word of that stand-in.
        assert_ne!(s.sanitize_ssid(&word), word);
        assert_eq!(s.sanitize_text(&shown), shown);
    }

    #[test]
    fn default_text_redacts_real_ipv6_addresses() {
        let s = Sanitizer::new(&DemoConfig::default());
        assert_eq!(
            s.sanitize_text("WAN up on 2001:470:1f0b:5c::2, gateway fe80::1."),
            "WAN up on 2001:db8:cafe::1, gateway fe80::cafe:2."
        );
        assert_eq!(
            s.sanitize_text("listening on [2600:1700:abcd::7]:443"),
            "listening on [2001:db8:cafe::3]:443"
        );
        // An address seen again gets the stand-in it got before.
        assert_eq!(
            s.sanitize_text("gateway fe80::1 again"),
            "gateway fe80::cafe:2 again"
        );
        // Loopback and the unspecified address identify nothing.
        assert_eq!(
            s.sanitize_text("bound to :: and ::1"),
            "bound to :: and ::1"
        );
    }

    #[test]
    fn default_text_redacts_ipv6_glued_to_its_neighbours() {
        for (text, expected) in [
            ("addr:2001:470::1", "addr:2001:db8:cafe::1"),
            ("IPv6:2001:470:1f0b::2/64", "IPv6:2001:db8:cafe::1/64"),
            ("2001:470::1_x", "2001:db8:cafe::1_x"),
            ("WAN 2001:470::1: down", "WAN 2001:db8:cafe::1: down"),
            ("fe80::1%eth0 is up", "fe80::cafe:1%eth0 is up"),
            ("2001:db8::cafe stays", "2001:db8::cafe stays"),
            (
                "EUI-64 0011:2233:4455:6677:8899:aabb:ccdd:eeff",
                "EUI-64 2001:db8:cafe::1",
            ),
        ] {
            let s = Sanitizer::new(&DemoConfig::default());
            assert_eq!(s.sanitize_text(text), expected, "{text}");
        }
        let s = Sanitizer::new(&DemoConfig::default());
        for text in [
            "Vec::new()",
            "Self::DEFAULT",
            "std::io::Error",
            "unifly::tui::app",
        ] {
            assert_eq!(s.sanitize_text(text), text);
        }
    }

    #[test]
    fn an_ipv6_stand_in_keeps_its_reach_and_is_not_mapped_again() {
        let s = Sanitizer::new(&DemoConfig::default());
        let stand_in = |text: &str| s.sanitize_ipv6(text.parse().expect("an IPv6 address"));
        let global = stand_in("2601:600:8284:c9d1::9");
        let unique_local = stand_in("fd00:c0de:babe:d::9");
        let link_local = stand_in("fe80::1c2d:3eff:fe4f:5a6b");
        assert_eq!(Ipv6Scope::of(&global), Ipv6Scope::Global);
        assert_eq!(Ipv6Scope::of(&unique_local), Ipv6Scope::UniqueLocal);
        assert_eq!(Ipv6Scope::of(&link_local), Ipv6Scope::LinkLocal);
        for redacted in [global, unique_local, link_local] {
            assert_eq!(s.sanitize_ipv6(redacted), redacted);
        }
    }

    /// Text and a field holding the same address show the same stand-in,
    /// an IPv4-mapped one included.
    #[test]
    fn an_ipv6_address_reads_the_same_in_text_and_in_a_field() {
        let s = Sanitizer::new(&DemoConfig::default());
        let mapped: Ipv6Addr = "::ffff:8.8.8.8".parse().expect("an IPv6 address");
        let in_text = s.sanitize_text("peer ::ffff:8.8.8.8 dropped");
        assert_eq!(in_text, format!("peer {} dropped", s.sanitize_ipv6(mapped)));
        let v6_ip = Some(IpAddr::V6(
            "2601:600:8284:c9d1::9".parse().expect("address"),
        ));
        assert_eq!(
            s.sanitize_ip_opt(&v6_ip),
            Some(IpAddr::V6(s.sanitize_ipv6(
                "2601:600:8284:c9d1::9".parse().expect("address")
            )))
        );
        assert_ne!(s.sanitize_ip_opt(&v6_ip), v6_ip);
    }

    /// A SLAAC address spells out the MAC it was built from.
    #[test]
    fn redacting_macs_redacts_ipv6_addresses_too() {
        let s = Sanitizer::new(&DemoConfig {
            show: vec![DemoShow::WanIps],
            ..DemoConfig::default()
        });
        let eui64 = "2601:600:8284:c9d1:6e63:f8ff:fe36:5342";
        assert!(
            !s.sanitize_text(&format!("from {eui64}"))
                .contains("fe36:5342")
        );
    }

    #[test]
    fn stand_ins_are_not_mapped_again() {
        let s = Sanitizer::new(&DemoConfig {
            redact_names: vec!["alice".into(), "pixel".into()],
            ..DemoConfig::default()
        });

        let mac = s.sanitize_mac(&MacAddress::new("aa:bb:cc:dd:ee:ff"));
        assert_eq!(s.sanitize_mac(&mac), mac);

        let ssid = s.sanitize_ssid("AliceNet");
        assert_eq!(s.sanitize_ssid(&ssid), ssid);

        // Enough names that a stand-in is itself a redacted word.
        let names: Vec<String> = (0..30)
            .map(|n| s.sanitize_name(&format!("alice-{n}")))
            .collect();
        for name in &names {
            assert_eq!(s.sanitize_name(name), *name, "{names:?}");
            assert_eq!(
                s.sanitize_text(&format!("Restart {name}?")),
                format!("Restart {name}?")
            );
        }
    }

    #[test]
    fn ssids_and_bssids_get_the_list_stand_ins_everywhere() {
        let s = Sanitizer::new(&DemoConfig {
            ..DemoConfig::default()
        });
        let ssid = s.sanitize_ssid("NeonHarbor");
        let bssid = s.sanitize_mac(&MacAddress::new("aa:bb:cc:00:11:22"));

        assert_eq!(
            s.sanitize_text(r#"Kai connected to "NeonHarbor" via AA:BB:CC:00:11:22"#),
            format!(r#"Kai connected to "{ssid}" via {bssid}"#)
        );
        assert_eq!(
            s.sanitize_text("NeonHarbor5G"),
            "NeonHarbor5G",
            "whole words only"
        );

        let detail = s.sanitize_json_value(&serde_json::json!({
            "ssid": "NeonHarbor",
            "nearest_neighbors": [{ "bssid": "aa:bb:cc:00:11:22", "essid": "CafeGuest" }],
        }));
        assert_eq!(detail["ssid"], serde_json::json!(ssid));
        assert_eq!(detail["nearest_neighbors"][0]["bssid"], bssid.as_str());
        assert_eq!(
            detail["nearest_neighbors"][0]["essid"],
            serde_json::json!(s.sanitize_ssid("CafeGuest"))
        );
    }

    #[test]
    fn bare_and_dotted_macs_are_redacted_but_other_hex_is_not() {
        let s = Sanitizer::new(&DemoConfig {
            ..DemoConfig::default()
        });
        let mac = s.sanitize_mac(&MacAddress::new("aa:bb:cc:dd:ee:ff"));
        for text in ["client aabbccddeeff joined", "client AABB.CCDD.EEFF joined"] {
            assert_eq!(
                s.sanitize_text(text),
                format!("client {mac} joined"),
                "{text}"
            );
        }
        for text in [
            "sha 0123456789abcdef0123456789abcdef",
            "id 0123456789abc and 0123456789a",
            "aabb.ccdd.eeff.0011 and aabb.ccdd",
            "EUI-64 aa-bb-cc-dd-ee-ff-00-11",
            "network 8bd4a0f2-1c3e-4a5b-9d6f-aabbccddeeff",
            "id_8BD4A0F2-1C3E-4A5B-9D6F-AABBCCDDEEFF_old",
        ] {
            assert_eq!(s.sanitize_text(text), text);
        }
    }

    #[test]
    fn an_address_inside_a_name_is_redacted() {
        let s = Sanitizer::new(&DemoConfig {
            ..DemoConfig::default()
        });
        let mac = s.sanitize_mac(&MacAddress::new("aa:bb:cc:dd:ee:ff"));
        for name in [
            "mac-aabbccddeeff",
            "aabbccddeeff-cafe",
            "4a5b-9d6f-aabbccddeeff",
            "esp_aabbccddeeff_2",
            "mac-aabb.ccdd.eeff",
            "cafe-aa-bb-cc-dd-ee-ff",
            "mac12-aa-bb-cc-dd-ee-ff",
            "ap_aa:bb:cc:dd:ee:ff_up",
        ] {
            let shown = s.sanitize_name(name);
            assert!(shown.contains(mac.as_str()), "{name} shows as {shown}");
        }

        let ip = s.sanitize_ip("8.8.4.1".parse().expect("ip"));
        assert_eq!(s.sanitize_name("WAN_8.8.4.1"), format!("WAN_{ip}"));
        assert_eq!(s.sanitize_name("8.8.4.1_backup"), format!("{ip}_backup"));
        assert_eq!(s.sanitize_name("eth1.8.8.4.1"), format!("eth1.{ip}"));
        for name in [
            "U7-8.0.28.1x",
            "v8.0.28.1",
            "WAN_192.168.1.1",
            "\u{0663}.\u{0663}.\u{0663}.\u{0663}",
        ] {
            assert_eq!(s.sanitize_name(name), name);
        }
    }

    fn event(message: &str) -> Event {
        serde_json::from_value(serde_json::json!({
            "id": "evt-1", "timestamp": "2026-10-12T09:00:00Z",
            "category": "Client", "severity": "Info", "event_type": "EVT_WU_Connected",
            "message": message, "device_mac": null, "client_mac": null,
            "site_id": null, "raw_key": null
        }))
        .expect("event fixture")
    }

    #[test]
    fn ssids_an_item_names_are_mapped_before_its_text() {
        let s = Sanitizer::new(&DemoConfig {
            ..DemoConfig::default()
        });

        // An event names its SSID only in its message.
        let clean = s.sanitize_event(&event(r#"Kai connected to "OtherNet" on ap-edit"#));
        let other = s.sanitize_ssid("OtherNet");
        assert_eq!(
            clean.message,
            format!(r#"Kai connected to "{other}" on ap-edit"#)
        );
        let clean = s.sanitize_event(&event(
            r#"User[aa:bb:cc:dd:ee:ff] has connected to AP[ap-1] with SSID "Home WiFi" on "channel 36(na)""#,
        ));
        assert!(!clean.message.contains("Home WiFi"), "{}", clean.message);
        assert!(
            clean.message.contains(r#""channel 36(na)""#),
            "{}",
            clean.message
        );

        // A disconnect names the SSID it left the same way.
        let clean = s.sanitize_event(&event(r#"Kai disconnected from "Secret Net""#));
        let secret = s.sanitize_ssid("Secret Net");
        assert_eq!(
            clean.message,
            format!(r#"Kai disconnected from "{secret}""#)
        );

        // A JSON item's text never runs ahead of the SSIDs its fields name.
        let roam = s.sanitize_json_value(&serde_json::json!({
            "msg": "roamed on CafeNet",
            "parameters": { "WLAN": { "name": "CafeNet" } },
        }));
        assert!(!roam.to_string().contains("CafeNet"), "{roam}");
        let detail = s.sanitize_json_value(&serde_json::json!({
            "note": "joined LabNet", "ssid": "LabNet",
        }));
        assert!(!detail.to_string().contains("LabNet"), "{detail}");

        // A neighbor's SSID is known once its record has been sanitized.
        let neighbor: RogueAp = serde_json::from_value(serde_json::json!({
            "bssid": "aa:bb:cc:00:11:22", "essid": "NeighborNet"
        }))
        .expect("rogue AP fixture");
        s.sanitize_rogue_ap(&neighbor);
        assert!(
            !s.sanitize_text("NeighborNet is loud")
                .contains("NeighborNet")
        );
    }

    #[test]
    fn a_json_name_that_is_a_mac_or_wan_address_is_redacted_like_any_other() {
        let s = Sanitizer::new(&DemoConfig {
            enabled: true,
            redact_names: vec!["Alice".into()],
            ..DemoConfig::default()
        });
        let ap = s.sanitize_mac(&MacAddress::new("aa:bb:cc:00:11:22"));
        let alice = s.sanitize_name("Alice's Phone");
        assert_ne!(alice, "Alice's Phone");

        // A roam row for an AP nobody named, and a WiFi detail's uplink.
        let roam = s.sanitize_json_value(&serde_json::json!({
            "parameters": {
                "DEVICE_FROM": { "name": "aa:bb:cc:00:11:22" },
                "DEVICE_TO": { "name": "Lobby AP" },
                "CLIENT": { "name": "Alice's Phone" },
            },
            "uplink": { "display_name": "AA-BB-CC-00-11-22", "hostname": "8.8.4.4" },
        }));
        assert_eq!(roam["parameters"]["DEVICE_FROM"]["name"], ap.as_str());
        assert_eq!(roam["parameters"]["DEVICE_TO"]["name"], "Lobby AP");
        assert_eq!(roam["parameters"]["CLIENT"]["name"], alice.as_str());
        assert_eq!(roam["uplink"]["display_name"], ap.as_str());
        let drawn = roam.to_string();
        assert!(!drawn.contains("8.8.4.4"), "{drawn}");
        assert!(
            !drawn.to_lowercase().contains("aa:bb:cc:00:11:22"),
            "{drawn}"
        );
    }

    #[test]
    fn a_dns_record_shows_no_real_name_or_wan_address() {
        let s = Sanitizer::new(&test_config());
        let record = |kind: &str, domain: &str, value: &str| {
            s.sanitize_dns_policy(
                &serde_json::from_value(serde_json::json!({
                    "id": "r1", "policy_type": kind, "enabled": true, "domain": domain,
                    "value": value, "server_domain": value, "origin": null, "ttl_seconds": null,
                }))
                .expect("DNS record fixture"),
            )
        };
        let spf = record("TxtRecord", "alice.example", "v=spf1 ip4:8.8.4.4 -all");
        assert!(!spf.domain.contains("alice"), "{}", spf.domain);
        assert!(!spf.value.contains("8.8.4.4"), "{}", spf.value);
        let alias = record("CnameRecord", "www.example", "alice.example");
        for shown in [Some(alias.value), alias.server_domain] {
            assert!(!shown.expect("kept").contains("alice"));
        }
        let host = record("ARecord", "nas.example", "10.0.10.5");
        assert_eq!(host.value, "10.0.10.5", "a LAN address gives nothing away");
    }

    /// Whatever else is redacted: a code on a shared screen is a way in.
    #[test]
    fn a_voucher_never_shows_its_code() {
        let s = Sanitizer::new(&DemoConfig {
            redact_names: Vec::new(),
            ..test_config()
        });
        let voucher = |id: &str| {
            s.sanitize_voucher(
                &serde_json::from_value(serde_json::json!({
                    "id": id, "code": "4861409510", "name": "Guests", "created_at": null,
                    "activated_at": null, "expires_at": null, "expired": false,
                    "time_limit_minutes": 60, "data_usage_limit_mb": null,
                    "authorized_guest_limit": null, "authorized_guest_count": 0,
                    "rx_rate_limit_kbps": null, "tx_rate_limit_kbps": null,
                }))
                .expect("voucher fixture"),
            )
            .code
        };
        let shown = voucher("v1");
        assert_ne!(shown, "4861409510");
        assert_eq!(shown.len(), 10, "{shown}");
        assert_eq!(shown, voucher("v1"), "a refresh keeps the stand-in");
        assert_ne!(shown, voucher("v2"), "it is not made from the code");
    }

    #[test]
    fn is_public_ip_classification() {
        assert!(is_public_ip("8.8.8.8".parse().expect("valid")));
        assert!(is_public_ip("1.1.1.1".parse().expect("valid")));
        assert!(!is_public_ip("192.168.1.1".parse().expect("valid")));
        assert!(!is_public_ip("10.0.0.1".parse().expect("valid")));
        assert!(!is_public_ip("172.16.0.1".parse().expect("valid")));
        assert!(!is_public_ip("127.0.0.1".parse().expect("valid")));
        assert!(!is_public_ip("100.64.0.1".parse().expect("valid")));
    }
}
