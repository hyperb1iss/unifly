//! What `y` and `Y` copy from a selection, and how it reaches the
//! terminal's clipboard.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use unifly_api::model::Voucher;
use unifly_api::{Client, Device, EntityId};

/// One value of the selected row worth pasting somewhere else.
///
/// Never a secret, with one exception. A passphrase or a preshared key is
/// typed or read, not left in a clipboard that every other program can
/// read. A voucher's code ([`Copyable::voucher_code`]) is the exception,
/// because handing it to a guest is what the voucher is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copyable {
    /// What the value is, as the toast names it: `Copied IP 10.40.0.2`.
    pub what: &'static str,
    pub value: String,
    /// Whether the app draws the value anywhere. A session that redacts
    /// what it shows has no stand-in for one it does not draw, so there
    /// the value is not offered.
    pub drawn: bool,
    /// Whether the toast says what was copied and leaves the value out. It
    /// stays in the notification history long after the copy is used.
    pub unsaid: bool,
}

impl Copyable {
    pub fn new(what: &'static str, value: impl Into<String>) -> Self {
        Self {
            what,
            value: value.into(),
            drawn: true,
            unsaid: false,
        }
    }

    /// The code a guest types in. The only secret that may be copied.
    pub fn voucher_code(voucher: &Voucher) -> Self {
        Self {
            unsaid: true,
            ..Self::new("voucher code", voucher.code.as_str())
        }
    }

    /// The ID the CLI takes for a record.
    pub fn id(id: &EntityId) -> Self {
        Self {
            drawn: false,
            ..Self::new("ID", id.to_string())
        }
    }

    /// A device's address, then its MAC.
    pub fn device(device: &Device) -> Vec<Self> {
        let ip = device.ip.map(|ip| Self::new("IP", ip.to_string()));
        ip.into_iter()
            .chain([Self::new("MAC", device.mac.to_string())])
            .collect()
    }

    /// The address the client lists show, then its MAC when it has one.
    pub fn client(client: &Client) -> Vec<Self> {
        let ip = client
            .primary_address()
            .map(|ip| Self::new("IP", ip.to_string()));
        let mac = client
            .hardware_mac()
            .map(|mac| Self::new("MAC", mac.to_string()));
        ip.into_iter().chain(mac).collect()
    }

    /// A record known by its name, then its ID.
    pub fn named(name: impl Into<String>, id: &EntityId) -> Vec<Self> {
        vec![Self::new("name", name), Self::id(id)]
    }
}

/// The sequence that asks the terminal to put `text` on the clipboard.
///
/// OSC 52 travels the same way as the rest of the output, so it reaches
/// the clipboard of the machine the user sits at, over SSH too. tmux takes
/// the plain sequence with `set-clipboard on`, and hands a wrapped one to
/// the terminal outside with `allow-passthrough on`, so inside tmux both
/// are sent.
pub fn clipboard_sequence(text: &str, tmux: bool) -> String {
    let copy = format!("\x1b]52;c;{}\x07", STANDARD.encode(text));
    if !tmux {
        return copy;
    }
    let wrapped = copy.replace('\x1b', "\x1b\x1b");
    format!("{copy}\x1bPtmux;{wrapped}\x1b\\")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::tui::screens::devices::fixtures;

    #[test]
    fn the_text_is_encoded_so_it_cannot_end_the_sequence() {
        assert_eq!(
            clipboard_sequence("10.40.0.2", false),
            "\x1b]52;c;MTAuNDAuMC4y\x07"
        );
        let hostile = clipboard_sequence("\x07\x1b]0;title\x07", false);
        assert_eq!(hostile.matches('\x1b').count(), 1);
        assert_eq!(hostile.matches('\x07').count(), 1);
    }

    #[test]
    fn tmux_gets_the_sequence_for_itself_and_for_the_terminal_outside() {
        assert_eq!(
            clipboard_sequence("a", true),
            "\x1b]52;c;YQ==\x07\x1bPtmux;\x1b\x1b]52;c;YQ==\x07\x1b\\"
        );
    }

    #[test]
    fn a_row_without_an_address_leads_with_its_mac() {
        let whats = |values: Vec<Copyable>| -> Vec<&'static str> {
            values.into_iter().map(|copy| copy.what).collect()
        };
        let device = |patch| Copyable::device(&fixtures::device(1, "ap", &patch));
        assert_eq!(whats(device(json!({}))), ["IP", "MAC"]);
        assert_eq!(whats(device(json!({ "ip": null }))), ["MAC"]);
        let client = |patch| Copyable::client(&fixtures::client(1, "tv", &patch));
        assert_eq!(whats(client(json!({ "ip": null }))), ["MAC"]);
    }
}
