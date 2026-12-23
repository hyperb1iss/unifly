//! Controller event keys in a person's words. Only the dashboard reads
//! them so far, so a CLI-only build leaves the module out.

/// What an event did to a client's connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConnectionChange {
    Connected,
    Disconnected,
    Roamed,
    /// Taken off the network by an administrator.
    Removed,
}

/// Spellings a plain lowercase word would get wrong.
const SPELLINGS: [(&str, &str); 14] = [
    ("acl", "ACL"),
    ("ap", "AP"),
    ("dhcp", "DHCP"),
    ("dns", "DNS"),
    ("ip", "IP"),
    ("ips", "IPS"),
    ("lan", "LAN"),
    ("nat", "NAT"),
    ("poe", "PoE"),
    ("roam", "roamed"),
    ("vpn", "VPN"),
    ("wan", "WAN"),
    ("wifi", "WiFi"),
    ("wlan", "WiFi"),
];

/// The words of `key`, lowercase, without what only the controller needs:
/// the `EVT_WU_` that says which subsystem logged it, and the `CLIENT_`
/// and `_WIRELESS` around a system log key.
fn words(key: &str) -> Vec<String> {
    let key = key.trim();
    let core = key
        .strip_prefix("EVT_")
        .map(|rest| rest.split_once('_').map_or(rest, |(_, name)| name))
        .or_else(|| key.strip_prefix("CLIENT_"))
        .unwrap_or(key);
    let core = ["_WIRELESS", "_WIRED"]
        .iter()
        .find_map(|suffix| core.strip_suffix(suffix))
        .unwrap_or(core);

    let mut words = Vec::new();
    let mut word = String::new();
    let mut chars = core.chars().peekable();
    let mut previous = ' ';
    while let Some(ch) = chars.next() {
        // `WANLatency` breaks before the capital that starts `Latency`,
        // and `PoeDisconnect` before the one that follows a small letter.
        let starts = ch.is_uppercase()
            && (previous.is_lowercase()
                || (previous.is_uppercase()
                    && chars.peek().is_some_and(|next| next.is_lowercase())));
        let breaks = !ch.is_alphanumeric();
        if (starts || breaks) && !word.is_empty() {
            words.push(std::mem::take(&mut word));
        }
        if !breaks {
            word.extend(ch.to_lowercase());
        }
        previous = ch;
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// `EVT_WU_Roam` and `CLIENT_ROAMED` as "Roamed", `EVT_AP_Lost_Contact` as
/// "Lost contact". A key this has never seen still comes out as words.
pub(crate) fn event_name(key: &str) -> String {
    let words: Vec<String> = words(key)
        .into_iter()
        .map(|word| {
            SPELLINGS
                .iter()
                .find(|(plain, _)| *plain == word)
                .map_or(word, |(_, spelled)| (*spelled).to_owned())
        })
        .collect();
    let mut name = words.join(" ");
    if name.is_empty() {
        return "Event".into();
    }
    if let Some(first) = name.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    name
}

/// What the event `key` names did to a client's connection, or `None` when
/// it is about something else.
pub(crate) fn connection_change(key: &str) -> Option<ConnectionChange> {
    let words = words(key);
    match words
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["connected"] => Some(ConnectionChange::Connected),
        ["disconnected"] => Some(ConnectionChange::Disconnected),
        ["roam" | "roamed"] => Some(ConnectionChange::Roamed),
        ["kicked" | "blocked"] => Some(ConnectionChange::Removed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_logs_name_the_same_event_alike() {
        for (legacy, system_log, name, change) in [
            (
                "EVT_WU_Connected",
                "CLIENT_CONNECTED_WIRELESS",
                "Connected",
                ConnectionChange::Connected,
            ),
            (
                "EVT_WU_Disconnected",
                "CLIENT_DISCONNECTED_WIRELESS",
                "Disconnected",
                ConnectionChange::Disconnected,
            ),
            (
                "EVT_WU_Roam",
                "CLIENT_ROAMED",
                "Roamed",
                ConnectionChange::Roamed,
            ),
        ] {
            for key in [legacy, system_log] {
                assert_eq!(event_name(key), name);
                assert_eq!(connection_change(key), Some(change), "{key}");
            }
        }
    }

    #[test]
    fn any_other_key_reads_as_words_with_its_acronyms_kept() {
        assert_eq!(event_name("EVT_AP_Lost_Contact"), "Lost contact");
        assert_eq!(event_name("EVT_SW_PoeDisconnect"), "PoE disconnect");
        assert_eq!(event_name("EVT_GW_WANLatency"), "WAN latency");
        assert_eq!(event_name("DEVICE_UPLINK_FAILED"), "Device uplink failed");
        assert_eq!(event_name("connected"), "Connected");
        assert_eq!(event_name(""), "Event");
        assert_eq!(connection_change("DEVICE_UPLINK_FAILED"), None);
    }
}
