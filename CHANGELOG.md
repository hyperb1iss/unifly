# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/),
and this project adheres to [Semantic Versioning](https://semver.org/).

## [Unreleased]

## [0.19.0] - 2026-12-31

### Added

- Preview network and WiFi updates with `--dry-run`, including options that a change removes.
- Manage content filters and ad blocking, classic traffic rules, network objects and member groups.
- Inspect WAN runtime addresses and change DNS or IPv6 settings. Manage static routes and dynamic DNS under `wans`.
- Configure DNS Shield, IPS, suppressions, honeypots, country restrictions, mDNS, Syslog and NetFlow with typed settings commands.
- Edit AP group membership, tune individual radios and manage switch port profiles.
- `nat port-forwards` lists and manages classic forwarding rules separately
  from v2 NAT policies.
- `networks update` can change DHCP ranges, lease time, DNS servers, isolation,
  internet access and the firewall zone. `--clear-dns` restores automatic DNS.
- `firewall policies update` accepts an action, name and description, including
  in previews. `wifi update` accepts a network, security mode, bands and broadcast type.
- Read dedicated threat alerts with `events threats`.

### Changed

- Settings output also protects IPS tokens and DNS stamps by default.
- **Breaking for scripts.** `settings set`, `networks update` and `wifi update` exit nonzero if requested fields differ
  or readback fails. Verification skips credentials. Some changes may
  have applied.
- **Breaking for Rust callers.** `UpdateNetworkRequest` and
  `UpdateWifiBroadcastRequest` have new optional fields. Use
  `..Default::default()` to leave unspecified fields alone.
  A verified Integration WiFi update returns `CommandResult::WifiBroadcast` with the saved detail.

## [0.18.0] - 2026-12-23

### Added

- **Needs attention** on the TUI dashboard lists what is wrong on the site,
  worst first: devices that are down, failing links, active alarms, weak WiFi,
  waiting firmware. `Enter` or a tap opens the problem.
- `Ctrl+k` in the TUI jumps to any screen, device, client, network, SSID,
  firewall rule, DNS record or VPN by name, IP or MAC.
- `y` and `Y` copy the selected row's address and its MAC or ID through the
  terminal, over SSH too.
- The Networks screen has tabs for local DNS records, VPNs and hotspot
  vouchers.
- Topology draws the site as a tree of connections that fits the screen, with
  mesh links, trouble marked in place, search, and a panel for the selected
  device.
- Client diagnosis fills the screen: the verdict first, then the evidence and
  a timeline in local time.
- Lists show more on wide terminals, such as uplink, MAC and firmware for
  devices, a Link column for clients, and busy air per band for access points.
- Firewall policy commands and `firewall policies reorder` accept zone names
  as well as UUIDs, in flags and in files.
- `dns update` takes `--enabled`, `--value`, `--domain`, `--ttl` and
  `--priority`, so a record can be switched off or moved without a file.
- `firewall policies create` and `update` take `--protocol`: `tcp`, `udp`,
  `tcp_udp`, `icmp`, another name, a number, or `any`.
- `nat policies` accepts a network's name for `--interface-id`.
- `events list` and `alarms list` accept `--all`. `vpn servers` and
  `vpn tunnels` accept `list`, like the other groups.
- The demo fleet previews `firewall policies create --dry-run`, so a policy
  can be tried without a controller. It also has DNS records and vouchers for
  `dns` and `hotspot` to read, and VPNs to look at in the TUI.
- A note on stderr when `UNIFI_DEMO_FLEET` turns the demo fleet on, so its data
  is not mistaken for your network.
- `/unifly:unifly-diagnose` in the Claude Code plugin traces why a client or
  device is slow, dropping or offline.

### Changed

- **Breaking for scripts.** These commands now ask first and need `--yes`
  without a terminal: `devices restart`, `upgrade`, `provision` and
  `port-cycle`, `vpn connections restart`, and `delete` for `vpn
  site-to-site`, `remote-access`, `clients` and `peers`.
- **Breaking for scripts.** `--from-file` refuses the flags it used to ignore
  for DNS, NAT, networks, WiFi, traffic lists, zones and groups. `stats site`
  and `stats gateway` no longer accept `--macs`, which had no effect.
- **Breaking for scripts.** More failures exit 1 instead of 0:
  `firewall policies create --after-system` when the new policy could not be
  moved, `firewall policies reorder` and `acl reorder` when the controller kept
  another order, and reads whose output cannot be written. A write that went
  through but could not be printed still exits 0 and warns.
- **Breaking for request files and Rust callers.** Create and update requests
  for networks, WiFi, DNS, NAT, traffic lists, zones and groups refuse unknown
  keys. A misspelled key used to be dropped.
- **Breaking for Rust callers.** `UpdateWireGuardPeerRequest` is its own type
  with an optional `preshared_key`. `enabled` is optional in the VPN requests:
  left out, a create turns the VPN on and an update leaves it as it is. Both
  firewall policy requests have a new `protocol` field. The `body` of
  `Error::Deserialization` is a `SecretString`. `Alarm`, `DeviceStats`,
  `DnsPolicy` and `SessionClientEntry` have new fields. The
  [library guide](https://hyperb1iss.github.io/unifly/reference/library/#to-0-18)
  lists them.
- `nat policies create` takes either `--name` or `--description`. They set the
  same label, and the second used to be dropped.
- In Topology the arrow keys move between devices, the wheel scrolls and
  `Ctrl` with the wheel zooms. `H` `J` `K` `L` pan.
- Every TUI dialog shares one look, help and notifications scroll, and toasts
  sit at the bottom right, clear of the selected row. Details open beside the
  list on wide terminals and under it on narrow ones. Numbers line up.
- Long TUI lists draw only the rows on screen, so they stay quick with
  thousands of clients or events.
- The TUI opens on your network: it waits up to a quarter second for the first
  data, then reveals the finished screen at 60 frames a second. It used to
  sweep over a dim copy of it while the traffic chart popped in.
- A key press shows on the next frame instead of up to 33 ms later.
- Built-in dashboard themes now match their original palettes more closely.
  Inactive panel borders are fainter in SilkCircuit, and key hints, chart
  labels, and empty states no longer share the border color.
- The agent guide answers most questions from one page. `unifly skill` maps
  questions to commands and lists JSON field names and exit codes.
- `--help` describes every argument and groups the global options.

### Fixed

- The Linux binaries run on glibc 2.28 and newer, which covers Ubuntu 20.04,
  Debian 10 and RHEL 8. The x86_64 binaries from 0.13.0 to 0.17.0 need glibc
  2.43 and do not start on Ubuntu 24.04 or Debian 13.
- The install script checks the binary it installed and reports one that
  cannot run. It used to report success.
- Firewall policies show the protocol and schedule they are limited to. The TUI
  said `Any` and `Always` for every policy, and JSON left both empty.
- The TUI no longer stalls each time a traffic chart changes. In terminals with
  kitty graphics, such as Ghostty and kitty, every chart went out as megabytes
  of raw pixels. It is compressed now, about 1% of the size, which SSH feels
  most.
- The fade between TUI screens plays every time. It used to be skipped when the
  screen had stood still for a moment.
- A TUI chart changes with its data. After a switch from `1h` to `24h` in Stats,
  the old curve could stay under the new labels for up to a second.
- Charts drawn as images fill their panel after you zoom the terminal's font. They
  kept the size they had at launch.
- A light theme can be read in a dark terminal, and a dark one in a light terminal.
  The TUI asks the terminal for its background and paints the theme's own when the
  two do not match. A transparent terminal stays transparent when they do.
- The dashboard's traffic chart no longer cuts off the top of a short burst.
- The dashboard's traffic chart covers the 60 seconds its axis says. Samples came
  every 1.25 s, so it held about 75.
- Light themes no longer flash dark between TUI screens, and chart grid lines
  follow the theme.
- Closing the terminal window while the TUI runs no longer crashes it.
- A TUI confirmation takes `y` only once all of it has been on screen, and
  never from a key held down since before. A long one scrolls.
- A key or a click in the TUI acts on what was on screen when it was pressed.
  One pressed just before a question or a refreshed row appeared used to land
  on that.
- `--demo` refuses a port or network name edited from a masked one. It used to
  write the made-up name to the controller.
- After a switch to another controller, nothing from the one before shows up.
  A change sent there that failed is still reported.
- Client diagnosis counts two disconnects a second apart as two, and says `at
  least` or `none in what could be read` when part of the history is missing.
- The TUI shows a dash or `unknown` for what the controller did not say, such
  as a client's signal, a client count or a port's state, instead of 0 or
  `down`.
- `devices locate` uses the Session API with an API key on UniFi OS. The
  Integration action it used is not in the controller's published API.
- A `--from-file` that cannot be read is named in the error.
- Profiles that sign in with a password alone show site health in the TUI.
- Stats charts of a week or more label their axis with dates.
- `[defaults] output` and `color` in the config file take effect.
- Vouchers show whether they expired. The table had it backwards.
- `vpn servers` and `vpn tunnels` refuse list options placed before `list`,
  which were ignored.
- `events watch --types` refuses an unknown category instead of showing
  nothing.
- Wired clients show the traffic their switch counts, and clients and SSIDs show
  live rates.
- 6 GHz clients are no longer listed as 2.4 GHz.
- `vpn status` keeps an IPsec tunnel in its list when the controller sends one of
  its fields as text instead of a number, or the other way around.
- A VPN client shows no MAC address instead of one made from its ID, and block
  and forget refuse it instead of sending that ID.
- Piping `topology`, `devices ports-export` or `completions` into `head` no
  longer panics.
- Updating a VPN from a file without `enabled` no longer turns it on.
- `vpn site-to-site`, `remote-access` and `clients` refuse to update or delete
  a record of another kind, and to create one from a file with another kind's
  `purpose`. They used to send the write for any network's ID, a LAN's included.
- `vpn connections`, `peers` and `magic-site-to-site` fail when the controller
  lists rows unifly cannot read, instead of showing none.
- `hotspot create` prints the new codes. It used to report a failure although
  the vouchers were made.
- A `--theme` that does not exist is reported when the TUI opens. It used to
  show the default without a word.
- `dns update` refuses a field the record's type does not have, such as a TTL
  on an MX record. It used to report the update as made.
- `dns create` accepts a CNAME TTL of up to 604800 seconds, as the controller
  does. It stopped at 86400.
- `dns list` and `dns get` show whether a record is enabled, and write an SRV
  service as `_ldap._tcp`. The dot was missing.
- A refusal that comes with HTTP 200 fails the command, whatever it was. Device
  actions and Integration deletes used to report success.
- A create the controller accepted with an answer unifly cannot read exits 0
  with a warning. It used to fail, which invited a second create.
- `unifly api` writes and `hotspot guests end` exit 0 when the change was made
  but the answer could not be printed.
- A record unifly cannot decode is reported with the field that is wrong.
- `dpi status` honors `-o`, and port writes accept `passive24v`, the name port
  reads use.
- Errors for MFA logins, refused connections and missing files say what to do
  next.

### Security

- `vpn remote-access get` and `vpn clients get` masked only some secrets. Since
  0.8.1 their JSON and YAML output could include an OpenVPN server's CA and
  server keys, or an uploaded client configuration with its private key. If you
  shared or logged that output, replace those keys.
- A masked secret can no longer overwrite the real one. `settings set`, VPN
  and WiFi writes refuse a secret that still reads `***` or `***REDACTED***`
  and name the field.
- A VPN update keeps the secrets its file leaves out. Leaving out a WireGuard
  peer's preshared key used to remove it.
- `--demo` hides SSIDs, MAC addresses and the ISP's name from the start. They
  stayed on screen unless `[demo]` in the config file asked for each. To show
  one, list it: `show = ["isp"]`. The `redact_ssids`, `redact_macs`,
  `redact_isp` and `redact_wan_ips` switches are no longer read, because unifly
  itself wrote most of them into new config files as `false`. If you shared a
  recording made with `--demo`, check what it shows.
- Under `--demo`, names are still found by the words in `redact_names`. The TUI
  now warns at launch when that list is empty.
- `--demo` masks what it used to miss: public addresses in a network's gateway,
  DHCP and DNS settings, a client's fixed IP and a VPN server's subnet, device
  serial numbers, addresses joined to a name, as in `WAN_8.8.4.1`, a hostname
  made from the device's MAC, as in `BRW1C2D3E4F5A6B`, and a network named after
  its SSID.
- Events and alarms under `--demo` replace a name whole when one of the lists
  does, and keep it when `keep_names` does there. They used to replace only the
  listed word, which is still so for a name that is in no list.
- Errors about an answer unifly cannot read name its fields without their
  values. They used to quote the start of the answer, which could hold a VPN
  key or a voucher code.
- The log of `-vv` and the error of a failed request leave out the values of
  query parameters. A `hotspot purge` filter on a voucher code used to put the
  code in both.

## [0.17.0] - 2026-12-22

### Added

- Check for a newer stable release with `unifly check-update`. The dashboard
  and interactive CLI also check GitHub in the background. Set
  `UNIFLY_NO_UPDATE_CHECK=1` to opt out. Neither check installs updates.
- Preview ACL and firewall policy creates and updates with `--dry-run`.
  Use `-o json` to compare the current settings and proposed request.
- Find firewall policies that use a zone or traffic list with
  `firewall zones refs` and `traffic-lists refs`. The scan includes disabled
  rules and negated matches.

### Fixed

- ACL writes now use Network 11 IPv4 and MAC selectors. Port edits keep
  existing address restrictions. The CLI list and both detail views show
  the rule scope.
- Firewall policy edits keep address limits when changing ports and keep
  ports when changing addresses. Policy files reject unknown fields so a
  misspelled filter cannot silently broaden a rule.
- Fleet commands no longer reuse saved local controller keys. Cloud setup
  stops when no sites are visible and prints commands for the saved profile.

### Changed

- **Breaking for ACL scripts.** Replace firewall zone flags with network
  UUIDs, IPv4 addresses or MAC selectors. See the
  [CLI reference](https://hyperb1iss.github.io/unifly/reference/cli/#acl)
  for flag and file examples. Rust callers can follow the
  [API migration guide](crates/unifly-api/README.md#migrating-from-016).
- **Breaking for Rust callers.** In `unifly-api`, timestamps now use Jiff's
  `Timestamp` and `DataStore::data_age()` returns `Option<SignedDuration>`.
  Import both types from `unifly_api`. JSON timestamps still use UTC and
  retain the same fractional precision.

## [0.16.0] - 2026-12-20

### Added

- Check the selected console, site and API access with `unifly doctor`.
  Inspect Site Manager key grants and expiry with `unifly cloud whoami`.
- Investigate client disconnects with `clients diagnose <MAC> --since 7d`
  or press `D` in Clients, Events or WiFi. The timeline separates current
  readings from event and roam history and identifies missing evidence.
- Review configured policies by zone pair with `firewall audit`.
  Network 11.1.61 source domain filters survive policy updates.
- Preview port changes with `devices port-set --dry-run`. The preview
  shows before and after settings, attached clients and known uplinks.
- Inspect and end active guest authorizations with `hotspot guests`.
  Issued personal WiFi passwords go to the OS keyring.
- Rust callers can select a delegation WAN with the new
  `UpdateNetworkRequest::ipv6_wan_id` field. Set it to `None` for automatic
  selection when the site has a single choice. The Integration API
  `ClientResponse` gains `uplink_device_id`. The `Client` model gains
  `link_last_observed_at` for retained measurements. Use `None` for unknown
  values when constructing either type.

### Security

- Verbose dispatch logs include the command path only. Raw request data
  and passphrases stay out of the dispatch trace.
- Updated `url`, `cookie`, and `serde_json` to address five RustSec advisories
  (RUSTSEC-2026-0592, 0594, 0649, 0650, and 0659). The published crates
  also require the patched versions of `url` and `serde_json`.

### Fixed

- DNS, ACL, firewall, NAT, voucher and traffic-list reads fail on denied
  or incomplete data. The dashboard marks retained data and verifies rule
  changes against a fresh read. VPN health checks the current session.
- Switch updates preserve omitted tagged VLANs on existing JSONC trunks,
  skip unchanged ports and verify changes on the controller. New file
  trunks require a list or `tagged_all: true`. Inline trunks that allow
  all VLANs now ask for confirmation unless you pass `--yes`.
- Switch writes require a unique MAC match. Client diagnostics keep
  different devices separate when DHCP reuses an IP address. WiFi detail
  can request a routable IPv6 address for a client without IPv4.
- Network edits reject ambiguous WAN selection, unknown file fields and
  mixed file and flag updates. WiFi deletion forwards `--force`.
  Invalid NAT types and protocols fail before any write.
- Port filters refuse port 0 (`1-65535`), on CLI input and on writes.
- A raw Integration response of only whitespace counts as an empty
  success, like an empty body.

## [0.15.0] - 2026-11-16

### Added

- **IPv6 across the board.** Clients and devices carry every IPv6 address
  the controller reports (`ipv6_addresses`, widest reach first), and the
  TUI shows the first global and unique local one in each detail with a
  count of the rest. Search on Clients, Devices, and WiFi matches any
  address, `clients get` and `devices get` accept an IPv6 address, the
  Events detail names a client or device behind an IPv6 address in a
  message, and a client with no IPv4 address shows its IPv6 one in lists.
- **Networks show their real IPv6 setup.** The prefix a prefix-delegation
  network serves now comes from the gateway, which is the only place the
  controller reports what the WAN was delegated. The TUI detail and
  `networks get` add aliases, SLAAC and DHCPv6 with its range, router
  advertisement priority, and IPv6 DNS servers, and `networks list` gains
  an IPv6 column.
- **IPv6 can be turned on, not only off.** The TUI network editor and
  `networks update --ipv6 true` set up prefix delegation from the WAN the
  site already uses (else the primary), handed out by SLAAC, with router
  advertisements on: what the controller's own form starts from.

### Fixed

- `wan_ipv6` named every device's own LAN address as its WAN address,
  falling back to it whenever a device had no WAN. It is now set on
  gateways only, from their WAN.
- A network's IPv6 prefix showed its unique local alias, and DHCPv6 always
  read off, because both were read from fields the Network 11 API does not
  have. The prefix comes from the gateway, aliases are listed as aliases,
  and DHCPv6 reads on where the address assignment carries a DHCP
  configuration.
- Redacted screenshots gave every IPv6 address one stand-in, so two hosts
  could share one, and missed IPv6 in a client's or device's `ip`. Each
  address now gets its own stand-in of the same reach, and IPv6 is also
  redacted when only MACs are hidden, since a SLAAC address spells out its
  MAC.
- A hybrid client with no IPv4 address took nothing from the session
  records, because the merge matched by IPv4 alone. It now matches by MAC
  first.

## [0.14.0] - 2026-11-16

### Added

- **The TUI can change the network, not only watch it.** Every screen was
  reworked and most gained write actions, each confirmed where it is
  disruptive and reported through one feedback path (below).
- **Devices**: adopt, provision, remove, and gateway speed test join
  restart, locate, and upgrade. Devices waiting for adoption are listed
  beside the adopted ones, so adopt has something to act on. The detail's
  Ports and Clients tabs have their own cursor, so every row is reachable on
  a short terminal. A gateway's Clients tab lists every client that reaches
  it and names the switch or access point each one attaches to. The Ports
  tab can power cycle a PoE port, turn its
  PoE off and back on in the mode it had, and rename it. The table filters
  by type and sorts by column (`s`, `r` to reverse), and the Updates filter
  counts the devices with firmware waiting.
- **Clients**: `b` blocks or unblocks by the client's state, `x` kicks a
  wireless client, `I` sets or removes a fixed IP, `A` authorizes a guest
  for a number of minutes or revokes one, and `F` forgets the client. A
  Blocked filter lists the blocked clients, the offline ones the controller
  remembers included, so they can be unblocked or forgotten.
- **Networks**: create (`c`) and delete (`D`) alongside edit. The form has
  cursor editing, takes a paste, validates under the field it is about, and
  covers the gateway and prefix, the DHCP range and DNS servers, and only
  the fields the network's kind can take. A save that deletes settings (a
  DHCP server's range and options, IPv6) or cuts devices off (internet
  access, isolation) says so and asks first. Delete asks the controller what
  uses the network and names it in the confirmation. A network that relays
  DHCP reads `Relay`, and its detail names the servers.
- **Firewall**: `Enter` opens a detail panel for policies, zones, ACL rules,
  and NAT rules with the full filters the table cuts. Policies, ACL rules,
  and NAT rules can be enabled, disabled, and deleted, and a policy's
  logging toggled. Every switch is checked against the list read back from
  the controller, so one that was accepted but not applied is an error, not
  a success. Rules the controller owns (system-defined, or derived from
  another rule) refuse those keys with the reason; logging is the one switch
  a system-defined policy takes. Sub-tabs carry counts, and policies are
  numbered by their place in their zone pair.
- **WiFi**: a new SSIDs sub-tab lists every broadcast and can enable,
  disable, hide, rename, change the passphrase of, and delete one. Each of
  those asks first: `E` before enabling as well as disabling, and `H` after
  reading the SSID, as `Hide X?` or `Announce X again?`. A new passphrase is
  typed twice, and `P` is refused on open and enterprise SSIDs and on one
  that gives each network its own key. A second write to an SSID while one
  is in flight is refused, and each write is checked against the record read
  back. The settings the controller's list leaves out (hidden, isolation,
  steering, fast roaming, MLO) are read per SSID and show as `…` or unknown
  until then, never as off. The Clients sub-tab gains forget and jumps to
  the Clients screen, access points can be upgraded and opened on the
  Devices screen, an explicit AP focus (`Space`) narrows the other sub-tabs
  to one access point, and the WiFi experience panel shows the client's
  uplink path.
- **Events**: a cursor with a detail pane (`Enter`) that jumps to the
  event's device or client and names the device or client behind an address
  the message spells out, a category filter (`h`/`l`), search by message
  text, older history a page at a time from the oldest event shown (`o`,
  with `Esc` to cancel a load), firewall blocks on demand (`f`), and an
  Alarms view (`v`) that archives one alarm or all of them. The toolbar
  says whether events arrive live, by polling, or not at all, and counts the
  active alarms, the top border says how far back the feed reaches, and the
  Dashboard title counts the active alarms too.
- **Topology**: the map opens fitted to the screen, never below 80% so names
  stay whole, `f` fits and `r` resets to 100%, `[` and `]` walk a device
  cursor, and `Enter` or a second tap opens the selected device. The legend
  sits on the map's bottom border.
- **Dashboard**: arrows and `hjkl` move a focus across the panels, `Enter`
  opens the focused panel's screen or the gateway, a tapped access point or
  client row opens it, and `S` runs a WAN speed test whose result shows on
  the Gateway panel's new `Speed` line. The Networks panel is one headed
  line per network, and the Gateway panel spells its labels out.
- **Feedback for every command.** A progress toast appears when a command
  starts and becomes its result, and the controller's data is fetched again
  when it lands, so the screens show the change at once. Toasts stack and
  wrap, `n` opens a history of the last 50, confirmation dialogs size to
  their text and say what yes costs, and a one-line prompt takes single
  values such as a fixed IP, a port name, or a passphrase (`Ctrl+t` shows or
  hides a masked one). A confirmation that arrives late, from a check that
  ran in the background, never replaces an open dialog or opens over a
  prompt or the search bar: it is dropped with a notice to press the key
  again.
- `F1` opens help everywhere, including over the setup wizard and Settings
  where `?` types into a field. The overlay lists the active screen's keys
  for the mode it is in beside the global ones, wraps a long description
  instead of cutting it, and lists `/` only on screens where search filters.
- `PgUp`, `PgDn`, `Home`, and `End` work in every list, and `Ctrl+l` redraws
  the screen.
- Setup and Settings share one form with a one-time MFA code field, a site
  picker fed by the controller, editable CA certificate and timeout, and in
  Settings a profile picker that can start the wizard for a new profile.
  Both take a paste.
- The demo fleet simulates the new writes offline: network create, edit, and
  delete, policy and rule toggles, deletes, and reorders, SSID edits and
  deletes, alarm archiving, port PoE and rename, guest authorization, fixed
  IPs, forgetting a client, and removing and adopting an access point.
- `clients set-ip` and `clients remove-ip` take `--network` as an
  Integration ID, a session `_id`, or a name, and work on session-only
  profiles.
- `devices list` includes devices waiting for adoption on profiles that
  reach the Integration API.

### Changed

- **`Tab` always switches screens.** It no longer cycles the Clients filter
  or the WiFi sub-tabs. `h`/`l` and the left and right arrows step sub-tabs,
  filters, and periods on every screen, in both directions.
- **Stats periods step with `h`/`l`** (or the arrows) instead of the `h`,
  `d`, `w`, and `m` keys. `r` still reloads, and re-reads the DPI totals
  with the period.
- **Firewall reordering is pick up, move, apply.** `K` or `J` picks the
  selected policy up and moves it on screen only, `Enter` writes the result
  as one ordering, and `Esc` puts it back. Each press used to write to the
  controller. The ordering is written only if the controller still has the
  order the table showed; otherwise the list is refreshed and nothing is
  written.
- Toasts moved from the bottom-right to the top-right corner, under the
  toolbar row, and no longer replace one another. The newest is always
  drawn, and a toast that just arrived is never the one evicted.
- `Ctrl+r` refreshes the data while connected. It still retries the
  connection while disconnected. Held down it is one refresh, and it does
  nothing while a form is open.
- `Esc` closes one thing per press: the screen's detail, then a warning or
  error toast, then a kept search filter, then the screen, going back once.
- WiFi AP focus is set with `Space` instead of following the cursor, and
  each WiFi sub-tab keeps its own sort, search, and panel. `b` on the WiFi
  Clients sub-tab blocks or unblocks by the client's state.
- Locate is a toggle: `L` again turns the LED back off. The LED is marked as
  flashing only once the controller has accepted the command.
- The setup wizard asks for the auth mode first, skips the address for
  Cloud, and makes TLS verification an explicit choice, worded as turning
  certificate checks off. A connection test that passes is what gets saved
  and applied, and `Esc` asks before dropping unsaved edits. Launch flags
  such as `--site` and `--insecure` survive a Settings save until the form
  changes what they cover; `--timeout` and `--no-cache` are never written to
  a profile. A save keeps the keys the form did not change, such as
  `api_key_env`, `host_id_env`, and the credentials of auth modes not in
  use.
- **One footer replaces the per-screen hint rows.** The status bar shows
  the connection state, then the actions the selected row or the screen can
  take, as many as fit, with `/ search`, `^r retry` while disconnected, and
  `? help` against the right edge. Navigation keys, `^r refresh`,
  `, settings`, and `q quit` still work and are listed in the help overlay
  instead. Tabs and filters no longer put the active one in brackets: every
  tab keeps its width and the active one is bold and underlined. The sort
  and other view state sit at the right of the toolbar row as a chip that
  shows its key (`s sort name ↑`), and row counts are in the screen title.
- The status bar and the help overlay list only the keys that work for the
  row, sub-tab, and mode on screen, and while a form has the keyboard the
  status bar shows only `F1 help` and `^c quit`. Empty tables and panels say
  whether they are waiting, have nothing, or need access this profile lacks,
  and a key the profile's access cannot serve says so instead of sending a
  command that fails.
- `firewall policies patch --enabled` now performs a full update: it fetches
  the policy and writes it back whole. The controller's PATCH takes only
  logging and flow reporting, so the old request was accepted and ignored.
- `networks create` and `networks update` refuse settings the network's kind
  has no field for (isolation, internet access, mDNS, IPv6) instead of
  dropping them from the request. An update also refuses more than four DNS
  servers, a DNS server that is not IPv4, and turning IPv6 on where the
  network has no IPv6 configuration to keep.
- `clients block`, `clients unblock`, and `clients kick` go through the
  session station manager whenever the profile has a session, which reaches
  a blocked client that is offline. The Integration action is used only
  without one.
- `wifi list -o json` and `-o yaml` leave out `hidden`, `client_isolation`,
  `band_steering`, `mlo_enabled`, and `fast_roaming` when the controller did
  not report them, where they used to print `false`, and add
  `preshared_key_count`. `wifi get` prints `-` for a setting the controller
  did not report. `wifi update --passphrase` on an SSID with per-network
  keys is a validation error.
- Network JSON output gains `dhcp.relay_servers`.
- `unifly-api`: from the second failed periodic refresh in a row, the
  controller publishes `ConnectionState::Reconnecting` with the count of
  failures, and any full refresh that succeeds publishes `Connected` again.
  One failed refresh publishes nothing. The clients stay installed
  throughout, so `Reconnecting` can now be seen on a connected controller.
  Full refreshes run one at a time. Events new to a refresh are broadcast
  oldest first. A failed connect names its underlying cause.
- **Breaking for `unifly-api` consumers:**
  - `WifiBroadcast`: `hidden`, `client_isolation`, `band_steering`,
    `mlo_enabled`, and `fast_roaming` are `Option<bool>`. The controller's
    list does not carry them, so they are `None` until the broadcast's
    detail is read. `preshared_key_count` is a new field, and
    `WifiBroadcast::summary()` and `Controller::wifi_passphrase_matches` are
    new.
  - `FirewallPolicyPatch.enabled` is removed. An enable or disable goes
    through the full policy update.
  - `IntegrationClient::delete_network` takes a `force` argument.
  - `Command::SetClientFixedIp.network_id` is `Option<EntityId>`. `None`
    picks the network whose subnet holds the address.
  - `EventHistoryQuery` gains `until`, the newest moment the window covers,
    so struct literals need it or `..Default::default()`.
  - `DhcpConfig.relay_servers`, `AclRuleResponse.extra`, and
    `AclRuleCreateUpdate.extra` are added, which breaks struct literals of
    those types.
  - `Controller::logout_session()` and `session_cache::cache_dir()` are new.
  - `ConnectionState::Reconnecting` is published while the controller is
    connected (above). It reports a link that is failing, not one that is
    gone: commands still run.

### Fixed

- **Updating an ACL rule or a firewall policy no longer drops the fields the
  update did not name.** Any ACL rule update, including a plain enable or
  disable, rewrote the rule without its protocol filter, and the controller
  reads a missing filter as every protocol: a "block TCP" rule became "block
  everything". A MAC rule lost its network filter the same way. `firewall
  policies update --ip-version` dropped the policy's protocol filter, and
  unset optional fields were written as explicit nulls. Updates now send
  back everything they fetched.
- `networks delete --force` reaches the controller. The flag was accepted
  and dropped, so a network in use could not be deleted.
- A fixed IP is written under the network's session ID. API-key and Hybrid
  profiles sent the Integration ID, which the controller's reservation does
  not use.
- Guest and blocked state reach clients on API-key and Hybrid profiles, so
  the guest filter fills and a blocked client can be unblocked.
- A one-time TOTP code (`--totp`, `UNIFI_TOTP`, `totp_env`, or typed into a
  form) is sent once per controller and never replayed on a reconnect, where
  each retry was a failed MFA login. A reconnect asks `totp_command` for a
  fresh code, or stops at the two-factor challenge.
- `Ctrl+c` quits from every state. It used to toggle the WiFi channel map
  and was ignored under the confirm, help, about, and search overlays.
  `SIGTERM`, `SIGHUP`, `SIGINT`, `SIGQUIT`, and a closed input stream also
  quit cleanly and restore the terminal.
- `?` opens help on terminals that report Shift with it, and a `Ctrl` or
  `Alt` chord no longer acts as its plain letter (`Ctrl+b` opened the block
  dialog).
- Pasted text no longer runs as keystrokes. A paste goes to the search bar
  or the focused field and is dropped anywhere else; before, a paste
  containing `J` could reorder firewall policies.
- A link lost after a good connect shows as reconnecting instead of leaving
  frozen data under a connected status. A single failed refresh does not
  count as one: the screens keep their data, and commands are still sent.
- Events land in time order and are no longer doubled by a reconnect or a
  settings save, and a live event and the copy a later poll lists show as
  one event.
- A network save the controller refuses keeps the form open with the draft
  and the reason. The form used to close before the save was sent.
- The connection test validates what was typed, not a cached session or
  `UNIFI_PASSWORD`, fails when a hybrid connect only half worked, and can be
  cancelled without a late result saving or reconnecting. Failures are
  explained by kind, including an address that is not a UniFi controller and
  a refused or missing one-time code.
- Error text in toasts and failure messages wraps instead of being cut at 55
  columns.
- Stats shows loading, error, and no-access states instead of leaving the
  previous period's charts under the new period. DPI read failures show in
  their panel instead of as a repeating toast.
- The WiFi channel map counts every radio of every online access point, so
  your own APs show on 5 GHz and 6 GHz, marks DFS channels, and counts a
  neighbor once however many access points hear it. Roam history sorts by
  timestamp, shows local time, and says on its toolbar when a refresh
  failed.
  Client counts that are unknown without a session read as unknown instead
  of zero.
- The Dashboard no longer draws a stalled WAN rate as a flat line, and
  panels with missing data say so instead of showing guesses.
- A device or client detail stays readable on short and narrow terminals,
  and names cut to fit a column end in an ellipsis.
- A jump to a device or client that has left the controller says so instead
  of switching to a screen that cannot show it.
- A demo session redacts the addresses and MACs inside firewall policy
  filters, switch port labels, a MAC or WAN address that stands in for a
  name, and the controller's address in an error. Settings stays redacted
  through a failed test, the setup wizard masks its values, and a
  `totp_command` is shown by its program name only.

## [0.13.0] - 2026-11-07

### Added

- Read Network 11 site, device, client, and gateway statistics through the
  modern time-series API. Reports preserve native bucket durations,
  fractional values, device dimensions, and monthly retention. The TUI
  calculates bandwidth from the returned duration and retains its last
  chart when a refresh fails.
- Inspect link aggregation groups, MC-LAG domains, and switch stacks with
  `devices lags`, `devices mc-lag-domains`, and `devices switch-stacks`.
  Each group provides list and get commands backed by Network API 11.
- Configure firewall flow reporting with `--report-flow`, and WiFi's
  2.4 GHz channel and DTIM locks with `--channel-2g-locked-to-6` and
  `--dtim-period-2g-locked-to-3`. Updates preserve existing values.

- Read event history from the system log on modern Network controllers,
  including the TUI history feed. Event lists paginate through the requested
  time window and count visible results toward `--limit`. Firewall blocks
  are hidden by default; `--include-firewall` restores them while
  intrusion-prevention events remain visible in either mode.
  The refresh snapshot now holds up to 100 visible events from the last
  24 hours; older history remains available through `events list --within`.
- Read dashboard alert groups and acknowledge them through the modern
  critical-alert API. Older controllers retain legacy event and alarm
  support. An empty modern response does not trigger a legacy fallback.

### Changed

- The library's pinned Integration specification is Network API 11.0.97.
  Remove five unsupported Integration NAT methods; use the Session NAT
  methods or controller commands instead.
- The library site-create method and `Command::CreateSite` take one display
  name. The controller assigns the internal reference. CLI `--description`
  is an alias for `--name`, rather than a separate required value.
- New allow policies and block-to-allow updates leave mirrored return traffic disabled unless
  `--allow-return-traffic true` is explicit. Network 11 rejects mirrored
  return policies for external and gateway destination zones.

### Fixed

- Create switch-managed networks with their owning device UUID and IPv4
  settings. Gateway and switch DHCP creation share range validation with
  updates; unmanaged VLANs reject DHCP and IPv4 settings.
- Resolve network names consistently for update, delete, and dependency
  queries. Missing and ambiguous names fail before confirmation or writes.
- Resolve firewall network names before writes, preserve Network 11 VPN
  and IPv6 filters, and reject updates that cannot preserve an unfamiliar
  filter. Domain, IP-range, and nested MAC filters follow the controller's
  wire shapes. Native WiFi bindings use the controller's native network type.
- Share configuration resolution across CLI and TUI startup, including
  direct flags, profile settings, TLS, timeout, site, and TOTP behavior.
  Config saves preserve comments and unknown keys, and URL diagnostics
  mask malformed slash-containing passwords.
  Explicit controller and API-key overrides select direct API-key auth
  without forwarding a saved profile's password.
  A key-only override also selects API-key auth for Session and legacy
  profiles. Environment variables have the same effect as their flags.
  Cloud host discovery is shared by CLI and TUI startup. On Windows, an
  absolute `APPDATA` override selects the existing `unifly/config` directory;
  configuration tests verify their temporary path before making edits.
- Send only edited network form fields and allow DHCP range updates.
  Creating or updating a network with DHCP off sends a null configuration;
  enabling it again requires an explicit range.
  Client kicks require confirmation. Event lists, heatmaps, and dashboard
  events use local time. Topology labels stay inside their borders across
  zoom levels, and WiFi sorting indexes client associations once.
- Preserve SSID identity through event conversion so demo sanitization can
  redact historical wireless names. WiFi details resolve displayed public
  IPs back to real client addresses; concurrent sanitization reuses one
  mapping per SSID or public IP.
- Delete sites with their Session API ID instead of sending an internal
  reference in the wrong wire field. Invalid identifiers fail before
  confirmation.
- Report DPI permission and server errors explicitly. The TUI still updates
  successful bandwidth and client-count history when DPI is unavailable.
- Accept successful empty raw Integration responses so completed device
  actions are not reported as failures.
- Honor `--start` and `--end` for device and client statistics.
- Route raw Integration requests through API-key authentication, including
  hybrid profiles and cloud connector paths.
- Release shared Session client locks before HTTP calls so unrelated reads
  can progress concurrently. Keep whole-array port updates atomic per
  switch.
- Warn on stderr when an optional inventory fetch fails, including 404s,
  while retaining the last successful collection.
- Follow system-log continuation flags beyond lower-bound page totals,
  retain distinct ID-less records, and bound retained history in memory.
- Decode numeric CPU and load-average fields without dropping device
  inventory.

## [0.12.1] - 2026-11-06

### Security

- Update `ctutils`, `rustls-webpki`, `tokio`, `webpki-root-certs`, and
  `webpki-roots` to patched releases, addressing RUSTSEC-2026-0381,
  RUSTSEC-2026-0382, RUSTSEC-2026-0383, RUSTSEC-2026-0385, and
  RUSTSEC-2026-0386. Restore the `cargo-deny` CI gate so dependency
  advisories block builds and releases.
- Library consumers must update the affected dependencies in their own
  lockfiles. Updating `unifly-api` alone may retain vulnerable versions of
  the verifier, root certificates, or other affected dependencies.

### Fixed

- **Session-only auth works on controllers without `stat/event`.** Network
  10.x answers `stat/event` with 404, and a username/password profile
  treated that as fatal, so every command that loads the controller failed
  with `api.err.NotFound`, raw `api` included. Recent events are now
  optional in the session-only refresh, as they already were with an API
  key: a missing endpoint leaves the event list as it was and the other
  collections load.

## [0.12.0] - 2026-10-25

### Added

- **Mouse and touch input across the TUI** (#67). Tabs, list rows, key
  hints, dialogs, and dashboard panels take a click or a tap, so
  `unifly tui` runs on a touchscreen kiosk without a keyboard. Tabs
  switch screens and sub-tabs.
  A tap selects a row and a second tap opens it, and an open device detail
  follows a tap on another device while keeping its tab, so stepping from
  switch to switch stays on their ports. Key hints are buttons that press
  their key, including the status bar's help, settings, and quit, and its
  search button on the Devices, Clients, and WiFi screens.
  Confirmations take `y` and `n` taps, overlays close on a tap outside
  them, a tap dismisses a notification, and dashboard panels open their
  screens. The wheel scrolls lists and the event feed (scrolling back
  pauses a live feed), zooms the topology, and walks the theme picker, and
  a drag pans the topology map. Typing still needs a keyboard.

### Changed

- **VPN server and tunnel JSON and YAML drop their duplicated raw keys.**
  Fields the typed record already carries (`localNetworks`, `peerIp`,
  `psk`, and the like) no longer appear a second time under their raw
  names; scripts that read the raw copies should read the typed fields.
- **A `config.toml` that fails to load now stops every command**,
  including runs that pass the controller and API key by flag or
  environment variable, which used to ignore the broken file. The error
  names the file and the problem and exits 2.
- **Cloud fleet commands with no profile and no `--api-key` exit 1**
  (configuration error) instead of 3 (missing credentials), reporting a
  missing config file or an undefined profile.

### Fixed

- **The TUI tab bar draws all nine tabs.** Full labels need 120 columns
  but switched on at 100, and short labels need 92 but were used at every
  width below 100, so the WiFi tab (and at some widths Stats) was cut off
  on common terminal sizes. The bar now takes the roomiest style that
  fits, dropping padding before it shortens labels, and draws every tab
  from 74 columns up.
- **Typing in the TUI Networks edit form stays in the form.** `Tab`, the
  form's next-field key, also switched to the next screen, a digit typed
  into a field jumped to that screen, and `q` quit. Keys now stop at a
  screen that is taking typed input, and `Ctrl+C` still quits.
- **An Esc that closes part of a TUI screen stays on that screen.**
  Collapsing a network detail, closing the WiFi channel map, or clearing
  the WiFi roaming focus also ran the global Esc and jumped back to the
  previous screen.
- **`Tab` in a TUI client detail switches the type filter**, closing the
  detail, instead of jumping to the next screen.
- **The TUI Stats screen reloads the period it shows.** Returning to Stats
  always fetched one hour, while the period strip kept highlighting the
  period picked last.
- **Clicks in the TUI Settings form redraw right away** instead of waiting
  for the next data refresh to repaint the toggled field.
- **The TUI Firewall hint bar drops `Enter detail`**, which it advertised
  though Firewall has no detail view and never handled `Enter`.
- **Commands fail at once when no controller connection is up.** A
  command issued before connecting, after disconnecting, or after a failed
  connect waited forever, and one left waiting ran at the next connect,
  long after its caller gave up. It now fails right away with a
  disconnected error, and only a live connection runs commands.
- **Refresh time, data age, and connection state report real values.**
  `last_full_refresh()`, `last_ws_event()`, and `data_age()` always came
  back empty, and a subscriber that arrived after connect saw the
  controller as disconnected. A connect that fails now reports `Failed`
  instead of staying at `Connecting`.
- **A non-ASCII response body no longer crashes the client.** When an
  Integration or Site Manager response could not be decoded, building the
  error preview panicked if byte 200 fell inside a multi-byte character,
  which could take down the TUI's refresh task.
- **Network updates apply subnet and DHCP changes.** The TUI network
  form's DHCP toggle and the `subnet` and `dhcp_enabled` fields of
  `networks update --from-file` were dropped while the update reported
  success. The subnet now sets the gateway address and prefix, and DHCP
  turns the network's DHCP server on or off. Turning it off keeps the
  range, lease, and DNS settings, so turning it back on restores the same
  server. Turning DHCP on needs a DHCP range already set on the network,
  and is refused with a clear error when there is none.
- **Timeouts name the configured limit.** A request that timed out said
  "Request timed out after 0s"; it now reports the `--timeout` value.
- **Platform detection honors TLS settings and `--timeout`.** The two
  login probes that open every connection accepted any certificate and
  had no timeout, so strict or custom-CA verification was skipped for
  them and an unresponsive host could hang the connect. They now use the
  configured TLS mode and timeout, and run at the same time.
- **The session cookie cache is written privately.** The cache was staged
  under a fixed file name that other users could read until a later
  chmod, that two processes saving at once could clobber, and that
  followed a symlink planted in its place. It is now staged under a
  unique name, created owner-only, and renamed into place.
- **A NAT rule the controller rejects is no longer reported as created.**
  UniFi OS can refuse a request with HTTP 200 and an error body. NAT,
  WireGuard, VPN, and `unifly api` requests passed that body back as a
  result, so `nat policies create` reported success for a rule that was
  never made. These requests now surface the controller's error.
- **Network DHCP ranges show their end address.** The end of a network's
  DHCP range was read from field names the Integration API never sends,
  so `networks get` and the TUI network detail always showed a range
  with no upper bound.
- **A write after a NAT, WireGuard, or VPN change sends the current CSRF
  token.** UniFi OS rotates the token on responses, and those requests
  (and `unifly api`) never picked up the new one, so on a
  username/password session the next write could carry a retired token.
- **Connecting a controller again no longer hangs the next disconnect.**
  A second `connect()` left the first connection's background tasks
  running with nothing to stop them, so a later `disconnect()` waited on
  them forever whenever periodic refresh was on. Connecting again now
  shuts the previous connection down first, and a reconnect that fails
  leaves no session from the old connection behind.
- **TUI firewall policy moves reach the controller.** `J` and `K` on the
  Policies tab only swapped rows on screen, so the table showed an
  evaluation order the controller did not have until the next refresh put
  the real one back. A move now reads the zone pair's ordering, steps the
  policy once, and writes it to the controller; a step past the fixed
  block of system-defined policies crosses all of it, and its toast says
  so. A toast shows each move as it starts, presses while one is in
  flight are ignored with a note, and the table follows once the
  controller has the new order. A refused move raises an error and
  leaves the table as the controller has it, and a move while the
  controller is disconnected is refused up front.
- **`--demo` sanitizes TUI dialogs and toasts.** Confirmations and toasts
  looked names and MACs up in the unsanitized store, so a recording could
  show a real device name in "Restart ...?", a real MAC in "Locating ...",
  or a real client name in "Kicked ...". They now use the same stand-ins
  as the lists, and every toast, confirmation, and status-bar connection
  error passes through the sanitizer.
- **`--demo` no longer turns MACs, clock times, and Rust paths into IPv6
  stand-ins.** With the default demo config, a MAC, a time such as
  12:34:56, or a path such as `unifly::tui` in an event, a policy
  summary, or an error became `2001:db8::cafe`, and real IPv6 addresses
  came out garbled. Only text that parses as an IPv6 address is replaced
  now, including one glued to a label (`addr:2001:db8::1`) or followed by
  a colon or a prefix length, and a value that already carries a
  stand-in keeps it.
- **`--demo` hides SSIDs and BSSIDs outside the lists too.** The WiFi
  client detail showed the real SSID and the neighbors' BSSIDs, event
  messages kept the SSIDs they quote, even ones no list names, and a
  client's BSSID was never mapped. All of them now show the same
  stand-ins as the lists, and with MAC redaction on, MACs written as
  twelve bare hex digits or dotted quads are redacted as well.
- **`--demo` hides WAN addresses in the dashboard's Gateway panel.** The
  ISP gateway, WAN IPv6 address, and DNS servers came straight from the
  raw health payload, which was only sanitized with ISP redaction on. They
  now follow the WAN address setting, on by default; ISP names still
  change only with ISP redaction.
- **TUI roam history loads under `--demo` with MAC redaction.** It asked
  the controller for the stand-in MAC, which the controller has never
  seen, so the Roaming tab never filled.
- **TUI lists keep their scroll position.** Past the first page, the
  selected row stayed pinned to the bottom of every list, and moving back
  up never showed the rows below the cursor.
- **TUI search keeps its filter on `Enter` and clears it on `Esc`.**
  `Enter` did nothing, and `Esc` closed the bar but left the list
  filtered. Reopening search starts from the filter in place. Search opens
  only on the Devices, Clients, and WiFi screens, where it filters;
  elsewhere `/` says so instead of opening a bar that filters nothing.
- **The TUI WiFi client detail and roam history follow the selected
  client.** Moving the selection showed the previous client's signal,
  radio, and neighbor data under the new client's name, and a late roam
  history answer could show the previous client's roams. A failed fetch of
  either stayed stuck and was never asked for again; both now retry every
  15 seconds.
- **A paused TUI Events feed holds still.** Each new event shifted the
  paused view down a row.
- **Switching the TUI Stats period sizes its charts afresh** instead of
  easing out of the old period's scale and pulsing as a new peak.
- **The TUI status bar says "connecting" on the first connect** rather
  than "reconnecting", and a connection that drops or fails to come back
  names its cause instead of reading "connection failed: connection
  failed".
- **The TUI help overlay lists only keys that work everywhere.** It showed
  `s` (sort) and `f` (filter) as global keys, though they act only on the
  WiFi and Topology screens.
- **The TUI and cloud references match what the TUI does.** The demo fleet
  section promised a PoE power cycle that no key triggers, the key table
  was missing `U` (upgrade firmware), and cloud mode was said to block
  restart and locate, which go through the connector; only upgrade and
  provisioning need a direct connection.
- **Demo mode no longer lets CLI commands print real data.** `--demo`,
  `UNIFI_DEMO`, and `[demo] enabled = true` promise PII sanitizing, but
  only the TUI sanitizes, so `unifly --demo clients list` printed real
  names, MACs, and IPs. Controller and cloud commands in demo mode now exit
  5 before they connect, with a hint that turns off whichever switch is on,
  naming the config file and key for the file switch. `config`, `skill`,
  `completions`, and `--demo-fleet` still run.
- **YAML output stays valid and reads the same in YAML 1.1 parsers.** The
  colon quoting for YAML 1.1 readers such as PyYAML left apostrophes
  unescaped, so a name like `Bob's AP:5G` broke the document, and it
  rewrote lines inside multi-line values. Quoting now works on the values
  themselves and covers every string, key, and list item a YAML 1.1
  resolver would retype: booleans such as `off`, nulls, integers like
  `1_000`, floats, dates like `2024-01-01`, `<<`, and `=`. A PoE mode of
  `off` no longer reads back as false.
- **`vpn servers` and `vpn tunnels` no longer print pre-shared keys or
  panic in YAML.** VPN records repeated their typed fields in a flattened
  map, so JSON output carried keys such as `id` twice, a tunnel's
  pre-shared key appeared in clear text, and the YAML writer panicked on
  the duplicates. The map now holds only fields no typed field covers,
  and YAML output can no longer panic on data it cannot re-read.
- **`events watch -o yaml` and `acl reorder -o yaml` emit valid YAML.**
  Each watched event is its own `---` document, and the reorder IDs come
  out as a YAML list instead of one ID per line.
- **`wifi channels` output parses when a controller reports more than one
  country.** JSON, YAML, and plain output render every country's rows as
  one document, each row carrying `country` and `country_code`, instead
  of one document per country back to back.
- **`topology -o json` and `-o yaml` emit data.** They printed the ASCII
  tree. They now carry the gateway, each device with the clients uplinked
  to it, and the clients with no uplink. The table still draws the tree.
- **A malformed `--filter` is a usage error.** It used to match nothing
  and exit 0, which read as an empty collection. It now fails argument
  parsing with exit 2 and the accepted grammar before anything is
  fetched. An empty expression still applies no filter.
- **`-q` silences the "Showing N of M results" hint.**
- **`UNIFI_INSECURE=1` works.** The configuration guide documents `1`, but
  the flag accepted only `true` and `false`, so every command failed.
  `--insecure` and `UNIFI_INSECURE` now take `1`/`0`, `yes`/`no`, and
  `on`/`off` too.
- **Missing credentials exit 3 with the hint that fixes them.** A profile
  missing a secret exited 1 with a bare message, and every case offered
  the same remedies. Each now names the fix for what is missing: the API
  key, the password, or the username and then the password, with the
  `unifly config set-password` or `config set` command that stores it,
  or `--api-key` for ad-hoc runs. An invalid profile value exits 2 like
  the same mistake made with flags.
- **`wifi get` reports failures by kind.** A rejected API key, a timeout,
  or a server error read as "WiFi broadcast not found" with exit 4; only a
  missing broadcast does now.
- **Error hints name commands and profiles that exist.** Not-found hints
  no longer suggest `wifi broadcasts list` or `NAT rules list` or spell
  "firewall policys". Authentication failures name the profile in use,
  quoted so names like `my lab` paste as is, instead of a profile called
  `current`, and point at the key itself when it came from `--api-key`.
- **Unusable controller URLs are reported as configuration errors.** A URL
  such as `foo:bar` or `ftp://192.0.2.1` failed as "Configuration file
  not found" or "API error: builder error" with exit 1; it is now an
  invalid configuration error with exit 2 that names the problem, and any
  password in the URL is masked in the message.
- **A config file that fails to load is never saved over.** `config set`,
  `config use`, `config theme`, `config init`, `config cloud-setup`,
  `cloud switch`, and the TUI saves fell back to the built-in defaults
  when `config.toml` failed to parse, then saved them, so one typo such
  as `timeout = "thirty"` erased every profile. They now stop with an
  error naming the file and the key at fault and leave the file as it
  was. The error repeats a value only for plain settings, never a
  password, API key, TOTP command, or URL credentials.
- **Commands say why they found no profile.** A `config.toml` with a typo,
  or `-p` naming a profile the file does not define, reported
  "Configuration file not found" for a file that was there, and cloud
  commands reported missing credentials. The error now names the file and
  the problem, or the undefined profile, the profiles the file does
  define, and how to create one. `unifly tui` reports a config that fails
  to load the same way instead of opening the setup wizard.
- **`UNIFI_DEMO` and `UNIFI_DEMO_SEED` no longer hide every profile.** The
  config loader also read each `UNIFI_*` variable as a config key, where
  these two collided with the `[demo]` table and failed the load, so every
  command acted as if no config existed. The variables still drive their
  flags; the loader now reads only the file.
- **The TUI no longer writes over profiles it was not asked to touch.**
  The onboarding wizard saved a new file holding only a profile named
  `default`, so `unifly tui -p work` replaced a working `default` profile
  and its keyring secret, and repairing a profile that could not connect
  dropped its CA certificate, timeout, and TOTP command. Settings always
  edited the default profile, whatever profile the session used. Both
  now work on the session's profile, onboarding starts from that profile
  when it exists, and other profiles and settings are kept.
- **`config init` adds a profile instead of replacing the file.** Running
  it to set up a second controller erased the first. It now adds or
  replaces only the profile it sets up, asks before replacing one that
  exists, and asks whether a new profile becomes the default.
- **The setup wizards store secrets only once they finish.** `config init`
  and `config cloud-setup` wrote the keyring mid-wizard, so aborting at a
  later prompt or failing the save left the old config pointing at a
  keyring entry that now held a new secret, and they saved the config as
  it was when they started, undoing changes made meanwhile. Secrets are
  now stored after the last prompt and put back if the save fails, and
  the config is reloaded just before the new profile goes in.
- **`config show` masks stored secrets in every output format.** JSON,
  compact JSON, and YAML printed plaintext `api_key` and `password`
  values, full `totp_command` arguments, and credentials embedded in a
  controller URL; only the table masked any of them. Every format now
  masks all of them, and so do the TUI's startup log and URL errors.
- **`config.toml` is saved atomically and is never readable by others.**
  A save wrote the file in place and only then restricted it to its owner,
  so a new file was briefly readable under the umask and a crash
  mid-write left it truncated. Saves now go to an owner-only staging file
  that replaces the config in one rename, a symlinked config stays a
  link, a config bind-mounted as a single file is still written in place,
  and a failed save names the file and exits 1.

### Security

- **rustls moves to 0.23.46** for RUSTSEC-2026-0346 through 0349: TLS
  secrets exposed by client session `Debug` impls, buffered data sent to
  the outer server after an ECH rejection, a 1 GiB allocation during
  Brotli certificate decompression before authentication, and an
  unauthenticated ServerHello downgrading later connections to classical
  key exchange.

## [0.11.0] - 2026-10-12

### Added

- **Synthetic demo fleet for screenshots and recordings.**
  `unifly tui --demo-fleet` runs the real TUI against an offline, fictional
  network with no controller, credentials, or network access: "Neon Harbor
  Studios", with a UDM Pro Max gateway, three switches, nine access points,
  about 140 clients on six VLANs and four SSIDs, a zone-based firewall, NAT,
  ACLs, and a week of events. A once-a-second simulation keeps WAN traffic
  (with render-upload and asset-sync bursts), device telemetry, client roams
  and arrivals, and security events moving, and the on-demand queries behind
  the Stats and WiFi screens answer from the same fleet. The same
  `--demo-seed` replays the same fleet and the same animation. Device
  actions (restart, locate, upgrade, PoE power cycle) and client actions
  (block, unblock, kick) play out in the simulation; configuration changes
  are refused with a clear error. Plain `--demo` still sanitizes a real
  controller, and now falls back to the demo fleet when no controller is
  configured instead of opening onboarding.
  `--demo-fleet` and `--demo-seed` are global flags (`UNIFI_DEMO_FLEET`,
  `UNIFI_DEMO_SEED`), and a curated set of read-only CLI commands answers
  from the same fleet in every output format: devices, clients, networks,
  WiFi, firewall, NAT, ACL, events, stats, topology, and sites listings,
  plus the first reads of a diagnosis. `system health` and `system info`,
  `wans list` (WAN up on 203.0.113.42, WAN2 without link), and `alarms
  list` all answer from the fleet's standing problems (the offline AP, the
  AP with firmware waiting, the dark camera port, the unplugged WAN2), so
  they agree with `events list` and `devices get`. `wifi get` and
  `devices stats` answer too, and so do the switch port views: `devices
  ports` and `devices ports-export`, with or without `--with-clients`,
  show each port's VLANs, PoE, and link state from the same fleet (the
  dark camera port, the two 100 Mbps ports, every AP and switch uplink,
  WAN2 without link), and the export matches the JSONC `ports-export`
  writes for a real controller. Its `// last-seen` markers carry a fixed
  time, so the same seed exports the same bytes on every run. `devices
  port-set` stays refused like every other write.
  Any other command fails with a "not available in demo mode" error before
  it reads config or touches the network. Library users get the same fleet
  from `Controller::demo` behind the new `demo` feature of `unifly-api`.
- **`totp_command` profile setting: MFA sessions that renew themselves.** A
  profile can name a command that prints the current TOTP code, as an argv
  array run without a shell, e.g. `totp_command = ["op", "item", "get",
  "UniFi", "--otp"]`. unifly runs it (no stdin, 10 s limit, trimmed stdout)
  for every login that needs a code, so a long-running TUI on an MFA account
  keeps its Session-backed features past the first cookie expiry. A non-zero
  exit, a timeout, or empty output counts as no code and is logged without
  the output. On Unix the command runs in its own process group, which is
  stopped on a timeout or when something the command started still holds its
  output open after it exits; a background process with its output
  redirected (a cache daemon) is left running. A locked password manager may
  prompt on each attempt, about every 30 s while the session is expired. An
  explicit one-off code (`--totp`, `UNIFI_TOTP`, or `totp_env`) still serves
  the first login; the command feeds every re-login, and the first login too
  when there is no explicit code. The CLI and the TUI launch paths resolve
  it through the same helper, so the TUI's direct `--controller` /
  `--api-key` path now also honours a hybrid profile's `totp_env`.
- **MFA sessions can renew themselves when a fresh code is available.**
  `unifly-api` gains `TotpProvider`, a closure that returns the current TOTP
  code, set as `ControllerConfig::totp_provider` (or
  `ReauthCredentials::totp_provider` on a bare `SessionClient`). The
  automatic re-login after a cookie expiry asks it for a code on every
  attempt. When it has none, returns something other than six digits, or
  repeats the code the last login sent, no login is sent and the 30 s
  cooldown applies, so a provider that cannot really produce fresh codes
  never presents the password with a spent one. At connect it supplies the
  code when `totp_token` is unset, and only if the controller actually
  issues the MFA challenge, so a restored cached session never runs it. The
  CLI and TUI build one from a profile's `totp_command`; `--totp`,
  `UNIFI_TOTP`, and `totp_env` are each read once at startup, so they never
  become a provider.
- **Version-matched agent guidance** via `unifly skill`, available offline
  without controller configuration. The installed skill and network manager
  agent now load the binary's guide, with on-demand concepts, workflows,
  payload examples, and a command inventory generated from Clap. Corrected
  authentication boundaries, raw API paths, identifiers, and output recipes.
  Older binaries need an update before they can serve the new discovery skill.
- **`unifly skill --install` puts the discovery skill where agents look.**
  It writes `~/.agents/skills/unifly/SKILL.md` for the current user, or
  targets Claude Code's skills directory with `--claude` or any skills
  directory with `--dir`, without reading configuration or touching a
  controller. A rerun is a no-op, and a skill from `npx skills add` or an
  earlier release is upgraded in place; any other `SKILL.md` stays untouched
  unless `--force` is given. A symlinked skill directory or file is managed
  elsewhere, so it is reported and never written, even with `--force`. The
  installed path is printed on stdout.
  Homebrew and AUR install system-wide and cannot write into a home
  directory, so the formula's caveats and the AUR package's install message
  point users at the command instead. The `install.sh` and `install.ps1`
  installers run as the user, so they install the skill themselves once the
  binary supports it (skip with `UNIFLY_NO_SKILL=1`, or `-NoSkill` in
  PowerShell); `install.sh` skips it when running as root.
- **Device commands accept names, IPs, and any MAC spelling.** `devices
  get`, `stats`, `restart`, `locate`, `upgrade`, `provision`, `remove`,
  `port-cycle`, `ports`, `ports-export`, and `port-set` used to need the
  exact device ID or a lowercase, colon-separated MAC, so `unifly devices
  get ap-roof` failed with "not found". They now take the ID, the device
  name (case-insensitive), its IP, or its MAC with colons, dashes, dots
  (`aabb.ccdd.eeff`), or no separators, in any case. An identifier spelled
  like a MAC or IP only ever matches a MAC or IP, never a device name, so a
  device named after another address cannot capture a command aimed at
  it. A name two devices share is an error that lists both (exit 2), never
  a guess, and an identifier that matches nothing exits 4 and points at
  `devices list`.
  `devices adopt` stays MAC-only, since a pending device is not in the
  adopted inventory yet, and now rejects a malformed MAC before sending it.
  The client actions that take a MAC (`block`, `unblock`, `kick`, `forget`,
  `set-ip`, `remove-ip`) reject a malformed one the same way, so an IPv6
  address can no longer be read as a MAC.
  `MacAddress` in `unifly-api` parses the dotted form too.
- **Get commands accept display names.** `networks get Studio`, `firewall
  policies get "drop inbound ssh"`, and the same for WiFi, firewall zones
  and groups, NAT, ACL, traffic lists, DNS policies (by domain), and
  hotspot vouchers (by code) now resolve the name case-insensitively
  instead of demanding the UUID. `clients get` takes a name, hostname, IP,
  or MAC in any spelling, matching what `clients roams` and `clients wifi`
  already accepted, and all three now report a name two clients share
  instead of silently picking the first. Every lookup goes through one
  shared resolver, so ambiguity and not-found errors read the same
  everywhere.
- **The agent guide lists JSON field names.** `unifly skill concepts`
  now spells out the keys of devices, clients, events, alarms, site health,
  WANs, and stats rows, and names the controller wire fields (`uplink`,
  `radio_table`, `system_stats`, `datetime`, `msg`) that typed output does
  not use, so agents stop probing with `jq` fallbacks such as
  `.uplink // .uplink_info`. A test checks every listed key against real
  output.
- **TUI tables use the room a wide terminal gives them.** From 120 columns
  the Devices table adds Clients and Firmware, marking a version that has an
  update waiting with an arrow; its filter bar counts pending firmware
  updates at any width. The Clients table adds Network and Uplink: the
  access point for a wireless client, the switch and port for a wired one
  ("sw-core port 14"). The WiFi AP Health table lists every radio in 2.4, 5,
  and 6 GHz columns as channel and width instead of one band per AP, and the
  wireless client table adds each client's band and channel. Firewall
  policies show their source and destination zone from 96 columns, zones
  list their member networks and how many policies touch them, and ACL and
  NAT rules lead with their index.
- **`Client::network_name` in `unifly-api`**, the network name the Session
  API reports for a client, filled by the session conversion and the hybrid
  merge. Session `network_id`s are legacy record IDs that never match the
  Integration API's network UUIDs, so this name is what ties a hybrid or
  session client to its network. JSON and YAML client output gains the
  field.

### Security

- **Settings output no longer leaks credentials.** `settings export`, and
  JSON/YAML output from `settings list` and `settings get`, used to include
  every `x_`-prefixed credential field (only the table view masked them).
  They now leave those fields out at any depth, and a new `--with-secrets`
  flag includes them when you need the real values. Table output from
  `settings get` now masks nested credentials too, not just top-level ones.
  `settings set` carries over credentials that an update leaves out of an
  object (at any depth), so an edited export can be applied back safely.
  An array that holds credentials is replaced only when the update's
  version carries at least one of them, and the update is then taken as
  written; otherwise `set` refuses and names the fields.
  `--allow-secret-removal` overrides the check. Scripts that read `x_`
  fields from these commands need `--with-secrets`.

### Fixed

- **List output and paging are deterministic.** Lists read from the
  controller store came out in a different order on every run, because the
  store is a concurrent map, so `--offset`/`--limit` pages could overlap or
  skip records and `--limit` on `events list` kept arbitrary events instead
  of the newest. Every store-backed list now sorts before filtering and
  paging, and every output format gets the same order. Devices, clients,
  networks, WiFi, sites, zones, firewall groups, DNS policies, and traffic
  lists sort case-insensitively by name with a stable tie-breaker (clients
  by alias, else hostname, then IP and MAC). `firewall policies list` shows
  policies in evaluation order: grouped by source then destination zone, by
  ascending `index` within each pair (user rules, then system rules, then
  the pair's default). ACL rules follow their evaluation `index` and NAT
  rules their `rule_index`, both now carried in JSON output. Events and
  hotspot vouchers list newest first.
- **Session expiry no longer kills a long-running TUI.** The session cookie
  lapses roughly an hour in; previously every Session-backed fetch (client
  details, health, events, NAT, firewall groups, Wi-Fi neighbours, switch
  ports) failed with "Session expired" from then on and the WebSocket never
  came back, because login only ever ran at connect. `SessionClient` now
  keeps the login credentials (`enable_reauth`) and on `SessionExpired`
  re-logs in once and refreshes the session cache. A **read** is then
  retried transparently; a **state-changing request is not replayed** --
  the client re-authenticates so the next call succeeds and surfaces the
  error, because a 401 is normally raised before the controller dispatches
  the write but nothing in the API contract guarantees it, and a replayed
  `POST` would create a second record or repeat a device command. Failed
  re-logins are rate-limited to one per 30 s, and a successful one clears
  that cooldown so a later expiry is not blocked by it. Each request records
  the session generation it was sent under, so a late 401 for a cookie that
  another request already replaced retries on the new session instead of
  clearing it. Stale cookies are cleared before the re-login and a login that
  returns no new cookie is reported as a failure rather than silently
  retried. A session opened with a fixed TOTP code does not renew itself,
  because replaying a spent code would fail every attempt while still
  presenting the correct password; MFA sessions renew only through a
  `TotpProvider`, which the CLI and TUI build from `totp_command` (see
  Added). A session restored from cache for an MFA
  account with no TOTP source stops re-logging in after the first re-login
  meets the MFA challenge, instead of repeating it every 30 s for as long as
  the process runs. The WebSocket reads its cookie from the session client
  on every reconnect, and a server-side clean close now waits the initial
  backoff instead of reconnecting immediately.
- **A failed fetch during refresh keeps the last known data.** Firewall
  policies, firewall zones, ACL rules, DNS policies, vouchers, NAT policies,
  firewall groups, and events come from optional endpoints. A timeout, 5xx,
  or 404 on any of them used to count as an empty list, so one transient
  error wiped that collection from the store while the refresh still
  reported success, and the TUI and CLI showed nothing until the next good
  refresh. A failed optional fetch now leaves its collection untouched, and
  only a successful response (empty or not) replaces it. Site health follows
  the same rule, so a successful empty health response now clears it.
- **Networks and NAT rules survive partial failures during refresh.** A
  network whose detail fetch failed used to drop out of the refresh and
  vanish from the store; it now keeps its last known record, or its summary
  if it was never loaded. A NAT listing that answers HTTP 200 with something
  other than a rule array (UniFi OS can wrap errors this way) is now an error
  instead of an empty list, so the refresh keeps the current NAT rules
  rather than clearing them.
- **Clients and devices keep their session details through a failed session
  fetch.** When a session lookup that enriches Integration data failed,
  clients lost their hostname, traffic counters, Wi-Fi details, uplink, and
  DHCP reservation for a refresh cycle, and devices lost their client count,
  WAN IPv6, uplink, ports, and radios, so the TUI flickered to blanks. Those
  fields now carry over from the last good refresh, and anything the
  Integration API reports itself still wins.
- **Saving in the TUI settings screen no longer erases profile settings.**
  Test and Apply rebuilt the profile from the form alone, so `totp_env`,
  `totp_command`, `ca_cert`, and `timeout` were deleted from `config.toml`,
  and an unset `insecure` came back as an explicit `false` that overrode
  `[defaults].insecure`. Fields the form does not show are now written back
  as loaded. `insecure` keeps its stored value, unset included, until you
  touch the toggle, which then saves exactly what it shows; an unset value
  displays what it inherits (verification when the profile has a
  `ca_cert`, otherwise `[defaults].insecure`).
- **The TUI no longer writes keyring credentials to `config.toml`.** A
  profile whose API key or password lives in the OS keyring loaded into the
  settings form as an empty field, failed validation until the secret was
  retyped, and then saved it to `config.toml` in plaintext. The form now
  shows such a credential as "stored in keyring", accepts it without
  retyping, connects with the keyring value, and leaves the entry alone. A
  newly typed credential (in settings or the first-run setup) goes to the
  keyring, as `config init` stores it, with plaintext only as a reported
  fallback when no keyring is usable (none running, locked, or failing). A
  keyring that refuses the secret stops the save with a message naming the
  field, leaves `config.toml` unchanged, and puts back any keyring entry
  the same save had already written. An existing entry that cannot be read
  back first is never overwritten; that stops the save the same way. If
  writing `config.toml` fails after the keyring step, those keyring changes
  are put back too, so a failed save never pairs the old profile with a
  new credential.
  `config init` and
  `config set-password` classify keyring errors the same way. Credentials
  already kept in `config.toml` stay there.

- **The Firewall screen's NAT tab was always empty.** NAT policy updates
  reached the TUI but were never handed to the screens, so the tab stayed
  blank on every controller.

- **Stats time axis.** `stat/report` rows carry `time` in milliseconds and
  the Stats screen plotted them as seconds, so the axis showed unrelated
  clock times. Timestamps are converted before plotting.

- **Event backlog order.** Events loaded at connect now reach the Events
  screen and the dashboard oldest first; the store's unordered snapshot used
  to arrive in arbitrary order.

- **Topology draws the real uplink tree.** The Topology screen used to
  connect every switch to every access point, whatever the cabling. It now
  lays devices out under the device they report as their uplink, gateway at
  the root, with the parent's port number on each wired link, uplinks the
  controller reports as wireless (Session `uplink.type`, now carried as
  `Device::uplink_medium`) dashed, and devices with no reported uplink
  attached to the gateway by a dim dotted line. Boxes are sized to their
  names and wide sibling sets wrap onto extra rows, so at 100% zoom every
  name is drawn whole even at 80 columns.
- **TUI table columns fit what they hold.** Name columns took every spare
  cell while fixed-width columns clipped their values ("U6 Enterprise",
  "151.4G/352.0G", the IPv6 mode), and short headers rendered as "Sta" and
  "Typ". Columns are now sized from their contents, spare width spreads
  over the gaps between them, and a narrow terminal shrinks name columns
  first, so every table stays readable at 80 by 24. `Ipv6Mode` now displays
  "Prefix Delegation" instead of the truncated "Prefix Del".
- **TUI lists follow the CLI's order and keep the selection on the same
  entity.** Devices, clients, networks, firewall policies, zones, ACL
  rules, and NAT rules appeared in raw store order, so firewall policies
  read like a shuffled evaluation order. The list screens now sort with the
  same functions as the CLI list commands (policies grouped by zone pair,
  then by index), the WiFi tables break ties the same way, and a refresh or
  re-sort keeps the cursor on the entity it was on.
- **The Events heatmap lines up.** Its hour labels sat at a fixed spacing
  wider than the grid and pointed at the wrong hours; each label now starts
  over its own hour, and the grid widens with the terminal instead of
  staying a 24-cell strip. The live event list also keeps the newest event
  on screen, where it used to fall one row below the bottom edge.
- **A TUI network edit saves to the network it was opened on.** Enter saved
  to whichever network held the selected row, so a refresh that removed the
  network being edited sent the edit to a different one.

- **Pixel charts no longer flash, blank rows, or squash upload traffic.** On
  kitty-graphics terminals such as Ghostty and kitty, the WAN and stats charts
  blanked the rest of a row wherever a marker or value label sat on the image,
  flashed off whenever a screen transition or the new-peak pulse recolored the
  image's cells, gave the upload lane a single row when download dwarfed it,
  and clamped a burst still on screen flat against the top. Markers now come
  from the image itself with value labels in a rail beside it, effects leave
  image cells alone, the two lanes split 2:1 with their own scales, and the
  scale covers the whole visible window. New images are sent ahead of the
  frame, so a help overlay or dialog over a chart can no longer lose one.
- **Sponsor and About links no longer corrupt the screen.** The browser
  opener inherited the TUI's terminal, so anything `xdg-open` or the browser
  printed landed on the display, and it could read keystrokes. It now runs
  detached and is reaped in the background.

### Performance

- **TUI memory and idle CPU.** The dashboard used ~100 MB RSS at start and
  grew without bound overnight (250 MB+). Root cause was glibc per-thread
  malloc arena fragmentation fed by a full controller refresh every 10 s
  that parsed the entire `stat/device` / `stat/sta` / `rest/user` payloads
  into flattened `serde_json` maps on a one-worker-per-core tokio runtime.
  - The binary now builds its own tokio runtime: one worker for `tui`, two
    for CLI commands, instead of tokio's one-per-core default. Refresh
    cadence is unchanged.
  - `polling_interval_secs` is now honoured: when no WebSocket is available
    (API-key or cloud auth) and it is shorter than the full refresh, the
    controller polls only per-device statistics from the Integration API in
    between. Results are applied onto the current store records, so a full
    refresh that lands mid-poll keeps its names, ports, and removals.
    Previously the setting was unused.
  - WebSocket `device:sync` decode failures are logged (once at warn) instead
    of silently disabling live stats; all numeric fields accept number or
    string encodings.
  - Session models (`SessionDevice`, `SessionClientEntry`, `SessionUserEntry`)
    carry typed fields instead of a `#[serde(flatten)]` catch-all map; the
    switch-port commands fetch the raw record on demand.
  - WebSocket `device:sync` frames are parsed into a typed `DeviceSync`
    instead of retaining the raw JSON and coalesced into one store snapshot
    per second, merging partial frames field by field. `WebSocketHandle` no
    longer holds an idle broadcast receiver, which had kept every one of the
    ring's 1024 slots (each a full device record) alive indefinitely.
  - Session list responses decode per record: a record with an unexpected
    shape is skipped with a warning instead of failing the whole collection.
  - Session bodies decode from bytes without an intermediate UTF-8 `String`.
  - Dashboard traffic chart records one real sample per second (was four,
    with exponential smoothing interpolating between controller updates that
    arrive ~1/s). The chart still redraws on every 250 ms tick while focused,
    scrolling continuously by the fraction of the interval elapsed and
    holding the last real value out to "now", so motion is smooth without
    plotting invented points. Window is 60 samples (one minute).
- **Binary size.** Release builds use fat LTO, reqwest is built with
  `rustls-no-provider` so only `ring` is linked (aws-lc-rs removed), and 17
  unused dependencies were dropped (six ratatui widget crates, two panic
  handlers, `strum`, `arc-swap`, `async-stream`, `bytes`, `indicatif`,
  `bytesize`, `humantime`, `indexmap`, `flate2`, plus the unused
  `tracing-subscriber/json` feature). Stripped x86_64 binary: 22.0 MB → 18.2 MB.
  A new `release-small` cargo profile (`opt-level = "s"`) builds a 13.0 MB
  binary for low-power hosts at ~5% more TUI CPU.

- **The TUI frees chart images it no longer shows.** Each chart refresh sent
  a fresh kitty image, about 3 MB decoded, and none were ever deleted, so the
  terminal's image store filled within minutes and images outlived the
  session. unifly now keeps at most four images per chart, deletes each one
  it drops in the same update as the frame that replaced it, and deletes the
  rest on exit.

### Changed

- **`unifly-api` breaking changes.** `SessionDevice`, `SessionClientEntry`,
  and `SessionUserEntry` no longer carry a flattened `extra` map; use
  `SessionClient::get_device_raw` when the full device record is needed.
  `WebSocketHandle::new` takes a `CookieProvider` closure instead of a fixed
  cookie string, and `SessionClient::enable_reauth` with `ReauthCredentials`
  is new. `ControllerConfig` has a new `totp_provider` field, so struct
  literals need `totp_provider: None` or `..Default::default()`.

## [0.10.0] - 2026-08-07

This section also covers 0.9.0, 0.9.1, and 0.9.2, which shipped from the
same running notes. Each of those releases has its own notes on the
[GitHub releases page](https://github.com/hyperb1iss/unifly/releases).

### Added

- **Create commands print the created entity on stdout** in the requested
  `--output` format (`-o plain` emits the new ID), so pipelines can
  capture IDs directly: `unifly networks create ... -o json | jq -r .id`.
  Covers networks, wifi, firewall policies/zones/groups, NAT, ACL, DNS,
  traffic-lists, hotspot vouchers (codes included), and the VPN create
  surface (session records, with private keys and PSKs redacted). The
  human confirmation stays on stderr. `sites create` is unchanged: the
  controller returns no record.

- **TUI auto-reconnect**: a failed controller connection no longer leaves
  the dashboard dead. The data bridge retries with exponential backoff
  (2s doubling to a 30s cap, indefinitely), the status bar shows the
  attempt number while reconnecting, and `Ctrl+r` triggers an immediate
  manual retry when disconnected.
- **Switch port management as code**: `devices ports`, `devices ports-export`,
  and `devices port-set` cover the full per-port surface (mode, native VLAN,
  tagged VLANs, PoE, speed). `port-set --from-file` accepts a JSONC payload
  matching `ApplyPortsRequest` with splice semantics (ports omitted from the
  file keep their existing override; per-port `"reset": true` clears one).
  `ports-export` emits sparse JSONC by default and `--all` for first-time
  bootstrapping. `--with-clients` annotates `ports` output with connected
  clients, and `ports-export --with-clients` injects
  `// last-seen <ISO8601>: <mac>` comments before each port for git-diff
  drift detection on config-as-code repos.
- **`Client::switch_port`** populated from the session-side `sw_port` and
  merged onto integration-only clients via the hybrid join. `clients get`
  detail view shows the wired port when present.
- **`settings` top-level command**: `list / get <KEY> / set <KEY> / export`
  for site-level Session API settings.
- **Full VPN management surface**: `vpn site-to-site` CRUD; `vpn
  remote-access` CRUD plus `suggest-port` and `download-config <id>`; `vpn
  clients` CRUD; `vpn connections` list/get/restart for the legacy v2
  connection inventory; `vpn peers` list/get/create/update/delete plus
  `subnets`; `vpn magic-site-to-site` list/get; `vpn settings`
  list/get/set/patch with `teleport`, `magic-site-to-site`, `openvpn`, and
  `peer-to-peer` flag groups. Most write paths accept `--from-file` for
  declarative config.
- **TUI HyperChart widget** with tachyonfx-driven effects, an Octant Canvas
  bandwidth chart with live legend on the Stats screen, a rank column on
  ranked-bar lists, and a 160ms `fade_from_fg` transition between screens.
- **`--after-system` on `firewall policies create`** to place a newly
  created policy after system-defined rules in one step (previously only
  available on `reorder`).
- **`--from-file` shorthand fields** for firewall policies: `dst_ip`,
  `dst_port`, `src_ip`, `src_port`, `dst_network`, `src_network` in
  policy JSON files are now resolved into the canonical
  `source_filter`/`destination_filter` before submission. Combined IP +
  port filters correctly nest `portFilter` inside `ipAddressFilter`.
- **`firewall groups`** CRUD commands for managing port groups, address
  groups, and IPv6 address groups via the Session API (`rest/firewallgroup`).
  Supports `list` (with `--type` filter), `get`, `create`, `update`, and
  `delete`.
- **Port/address group references in firewall policies**: `--dst-port-group`,
  `--src-port-group`, `--dst-address-group`, `--src-address-group` CLI flags
  and corresponding `dst_port_group` / `dst_address_group` shorthand fields
  in `--from-file` JSON. Group names are resolved to `external_id` UUIDs at
  create/update time.
- **`config cloud-setup`** guided onboarding for Site Manager profiles with
  API key validation, console selection, site discovery, and profile writing
- **`cloud` command group** for Site Manager fleet visibility: `hosts`,
  `sites`, `devices`, `isp`, and `sdwan`
- **`cloud switch <site>`** to retarget the active cloud profile to a different
  controller site using connector-resolved site names, internal references, or
  UUIDs
- **Site Manager fleet client** in `unifly-api` with `nextToken` pagination
  and cloud rate-limit handling
- **Cloud host auto-resolution** for controller-bound Integration commands
  when a profile omits `host_id` but the API key can unambiguously identify
  a console
- **`vpn servers get <id>`** and **`vpn tunnels get <id>`** for full VPN
  detail views with subnet, port, peer address, IKE version, and raw fields
- **`vpn status`** for live IPsec security association status from the
  Session API `stat/ipsec-sa` endpoint
- **`vpn health`** for the VPN subsystem slice of `stat/health`
- **`wifi neighbors`** to list neighboring and rogue APs seen by your access
  points, including signal, channel, SSID, and observer AP MAC
- **`wifi channels`** to show per-radio regulatory channel availability from
  the Session API
- **`clients roams <mac>`** to surface a client's connection timeline from the
  v2 system-log endpoint
- **`clients wifi <ip>`** to show per-client Wi-Fi experience metrics such as
  signal/noise, `wifi_experience`, link rates, nearest neighbors, and uplink
  chain data

### Changed

- **Breaking for `unifly-api` consumers:** the lossy
  `From<DnsPolicyResponse> for DnsPolicy` impl is replaced by `TryFrom`,
  returning a typed `UnrecognizedDnsRecordType` error instead of
  mislabeling unknown record types as `ForwardDomain`.
- **Credential precedence reversed**: when both an explicit `api_key` (or
  `password`) is set in a profile's TOML config and a corresponding keyring
  entry exists, the explicit config value now wins. This is the opposite of
  the older behavior and makes headless and shared-machine workflows
  predictable. See PR #22.
- Cloud auth now works end-to-end in CLI, TUI settings, and onboarding:
  `auth_mode = "cloud"` preserves `host_id`, `host_id_env`, `api_key_env`,
  defaults the controller URL to `https://api.ui.com`, and forces strict TLS
- Config and auth error guidance now points to both `config init` for local
  controllers and `config cloud-setup` for Site Manager onboarding
- Cloud authentication failures now mention Site Manager RBAC and console
  access, instead of only local controller password guidance
- Enriched `vpn servers` and `vpn tunnels` list output with subnet, port,
  protocol, peer, and IKE visibility where the controller returns those
  fields
- **Renamed "legacy" nomenclature to "session" throughout.** The UniFi
  `/api/*` and `/v2/api/*` HTTP surface is not deprecated — Ubiquiti ships new
  functionality there regularly, and with the API-key discovery it is no
  longer even tied to cookie session auth. It is now consistently called the
  **Session API** in code, types, docs, and user-facing messages.
  - Rust: `legacy/` module → `session/`, `LegacyClient` → `SessionClient`,
    `LegacyClientEntry` / `LegacyDevice` / `LegacyEvent` / `LegacySite` /
    `LegacyAlarm` / `LegacyUserEntry` → `Session*`, `Error::LegacyApi` →
    `Error::SessionApi`, `require_legacy` → `require_session`,
    `has_legacy_access` → `has_session_access`, `legacy_prefix` →
    `session_prefix`, `ensure_legacy_access` → `ensure_session_access`.
  - Config: `auth_mode = "legacy"` → `auth_mode = "session"`. This is a
    breaking change to config files; update existing profiles by hand or run
    `unifly config init` to regenerate.
  - TUI: `AuthMode::Legacy` → `AuthMode::Session`; the onboarding wizard's
    auth mode picker now shows "Username / Password (Session API)".
  - CLI errors: "session expired or invalid credentials" is now
    "API key rejected..." or "session expired..." depending on the client's
    auth kind.
  - Docs: AGENTS.md, README.md, CHANGELOG.md, `skills/unifly/**`, and
    `docs/guide/**` updated to reflect the new nomenclature.
  - `EntityId::Legacy(String)` is **kept** — that variant names an ID
    format (MongoDB ObjectId string vs UUID), not the API surface.

### Fixed

- The `[defaults]` config fields `insecure` and `timeout` are now honored
  during profile resolution instead of being parsed and ignored. Precedence
  is CLI flags > env vars > profile > `[defaults]` > builtin. A profile's
  `ca_cert` beats an inherited `[defaults]` `insecure = true`, and
  `--insecure=false` / `UNIFI_INSECURE=false` explicitly re-enables
  verification over any profile or defaults setting (bare `--insecure`
  still means true).
- `config init` now asks whether the controller uses a self-signed
  certificate (defaulting yes for IPs, `.local`/`.lan`-style hosts, and
  single-label hostnames) and writes `insecure = true` into the profile,
  so the canonical UDM/UCG setup no longer produces a profile that fails
  TLS everywhere `-k` isn't passed.
- **NAT policies appear in `nat policies list` under session-only auth.**
  The session-only refresh snapshot omitted NAT entirely, so rules
  created and persisted on the controller were invisible to the list
  command while update and delete still worked against them.
- **DNS policies parse modern `*_RECORD` type tokens** (#27). Controllers
  send `A_RECORD`-style identifiers; the old short-name tables mislabeled
  every non-forward record as `ForwardDomain` with an empty value, and
  `dns create` / `dns update` emitted tokens the controller rejects. One
  canonical mapping now covers read and write, unknown record types are
  skipped with a warning instead of mislabeled, and the CLI shows short
  DNS names (`A`, `CNAME`, `Forward`).
- **Firewall policy lists survive real controller payloads** (#26). Port
  ranges arrive as `start`/`stop` per Ubiquiti's OpenAPI spec; the model
  demanded invented `startPort`/`endPort` names, and one failing policy
  blanked the entire list. Integration list pages now also decode
  per-item, so a single unparseable record can never empty a collection,
  and pagination advances by the server-reported wire count so dropped
  items cannot truncate a scan.
- **The TUI honors CLI flag and env overrides** (#25). The profile path
  dropped `--insecure`, `--site`, `--api-key`, `--totp`, `--no-cache`,
  and `--controller`, so `UNIFI_INSECURE=true unifly tui -k` failed TLS
  against self-signed certs while the CLI worked; connect failures now
  show the reason in the status bar instead of a silent "disconnected".
- **Profile `timeout` takes effect.** The `--timeout` flag's baked-in
  clap default made every profile timeout dead weight; resolution now
  follows flag/env, then profile, then the 30-second default, including
  cloud transports.
- Port range items in firewall policy payloads now serialize as
  `PORT_NUMBER_RANGE` instead of `PORT_RANGE`, which the UDM API rejects.
  `PORT_RANGE` is still accepted on read for backward compatibility.

## [0.8.0] - 2026-04-05

### Added

- **`api` command** for raw API passthrough (`unifly api <path>` with GET/POST)
- **NAT policy management** with `nat policies` CRUD for masquerade, source NAT, and destination NAT rules (CLI + TUI)
- **v2 API support** with `site_url_v2` and `get_raw` helpers for Network App 9+ endpoints
- **DPI multi-endpoint cascade** that tries v2 traffic-flow, then `stat/sitedpi`, then `stat/dpi` fallback
- **`dpi status`, `dpi enable`, `dpi disable`** subcommands for toggling Deep Packet Inspection
- **`clients reservations`** subcommand for DHCP reservation listing
- **`--network` flag** for scoped `clients remove-ip`
- **`--from-file` support** for firewall zones create and update
- **`dns_servers` support** in network create and update payloads
- **`--after-system` flag** for firewall policy ordering
- **Windows installer** (`install.ps1`) and platform-native config paths
- **Animated TUI tour GIF** in docs
- **Cursor plugin** manifest (`.cursor-plugin/plugin.json`)

### Fixed

- Client MAC addresses now read from top-level Integration API field instead of `access` object (was showing UUID as MAC)
- Replaced archived `serde_yml` with maintained `serde_yaml_ng` fork (unsoundness issues in serde_yml)
- NAT policy CRUD uses v2 API (`/v2/api/site/{site}/nat`) instead of non-existent Integration API endpoint
- WiFi detail endpoint fetched correctly for `wifi get`
- WiFi `--from-file` JSON field aliases work properly
- `bssTransitionEnabled` only sent for STANDARD wifi broadcasts
- `fastRoamingEnabled` added to wifi security config
- Correct network reference structure for wifi create
- Correct security configuration field name for wifi
- Avoided f32 precision artifacts in wifi frequency values
- Ordering envelope deserialized correctly for firewall policies
- `allowReturnTraffic` included in firewall policy action payloads
- Port filter values serialized as integers
- Required defaults added for gateway-managed network creation
- Correct DHCP range property name in network create
- Network management type serialized correctly in create request
- Truncation hint shown when list results exceed default limit
- Legacy API access enabled in API-key auth mode
- Legacy 401 responses distinguish rejected API keys from expired sessions (`Error::InvalidApiKey` vs `Error::SessionExpired`); controller runtime tests verify API-key auth reaches legacy HTTP routes and raw POST/PUT/DELETE paths stay CSRF-free
- Clippy path resolution idioms satisfied

### Changed

- Plugin manifests synced to v0.8.0 and Cursor plugin added
- Skill documentation streamlined with example payloads
- README intro streamlined and skill install section collapsed

## [0.7.0] - 2026-04-01

### Added

- **MFA/TOTP support** with persistent session caching
- **About overlay** and section headers in TUI settings form
- **Donate button** in TUI status bar with settings toggle

### Fixed

- Firewall policy and zone endpoints treated as non-fatal during refresh
- Event message placeholder templates resolved correctly
- Firewall ordering and ACL update alignment
- Refresh event deduplication and bounded controller fanout
- Firewall traffic filter and device MAC handling hardened
- Config profile flows work as documented
- Blank events fixed and event display cleaned up
- XDG config path used consistently across platforms

### Changed

- Major refactoring wave across the entire codebase:
  - API layer: split integration client domains, controller modules (lifecycle, runtime, query, refresh, commands, payloads, subscriptions), websocket runtime, typed command request payloads, response types
  - CLI layer: split args into submodules, split command handlers (devices, clients, firewall, acl, config), extracted shared command helpers
  - TUI layer: split all screen modules (dashboard, devices, clients, networks, firewall, topology, stats, events, onboarding, settings), extracted app navigation/lifecycle/action/render helpers, shared controller widgets
- Added funding config and upgraded release notes model

## [0.6.0] - 2026-03-27

### Added

- **`topology` command** for network tree visualization with device hierarchy
- **`clients find`** for quick client lookup by name, IP, or MAC
- **SilkCircuit themed CLI output** powered by opaline across all commands
- **Firewall traffic filter support** with read (Phase 1) and write (Phase 2)
- **DHCP reservation management** for create, list, and delete static mappings
- **Legacy site listing** so `sites list` works with legacy API auth
- **One-line installer** (`install.sh`) for Linux and macOS

### Fixed

- WebSocket TLS fixed for rustls 0.23 and tungstenite 0.29
- Integration API paths aligned with OpenAPI spec
- Store batch refresh snapshot rebuilds
- CLI rejects empty update requests and unavailable integration surfaces
- Legacy event behavior restored
- TUI traffic chart stability improvements
- Local list filter parsing

### Changed

- Merged `unifly-tui` into single binary as `unifly tui` subcommand
- Bumped MSRV to 1.94 and fixed new clippy lints
- Upgraded all dependencies to latest
- Updated justfile for single-binary layout
- Switched opaline to crates.io 0.4.0
- Overhauled agent skill with missing commands and flag fixes

## [0.2.0] - 2026-03-03

### Added

- **Interactive theme selector** in TUI settings screen via Opaline engine
- **Opaline token-based theme engine** integrated into TUI

### Changed

- **Consolidated from 5 crates to 2** by merging `unifly-core` into `unifly-api` and absorbing `unifly-config` and `unifly-tui` into `unifly`
- Switched opaline dependency from local path to crates.io
- Migrated CI workflows to shared-workflows
- Added justfile for workspace dev recipes

### Fixed

- Default impls added for all TUI screen structs
- Bumped Node to 24 in docs workflow
- Bumped action versions and switched to trusted publishing
- Release note generation for first release

## [0.1.1] - 2026-02-25

### Fixed

- README pointer fixed for workspace root

## [0.1.0] - 2026-02-23

### Added

- **CLI** with 22 resource commands: `devices`, `clients`, `networks`, `wifi`, `firewall`, `dns`, `vpn`, `acl`, `admin`, `alarms`, `dpi`, `events`, `hotspot`, `radius`, `sites`, `stats`, `system`, `traffic-lists`, `wans`, `countries`, `config`, `completions`
- **TUI** with 8 real-time screens: Dashboard, Devices, Clients, Networks, Firewall, Topology, Events, Stats
- **Dual-API engine** with Integration API (REST, API key auth) and Legacy API (session-based, cookie/CSRF) with automatic Hybrid negotiation
- **WebSocket event streaming** with 10K rolling buffer, severity filtering, pause/scroll-back
- **Area-fill traffic charts** with Braille line overlay, auto-scaling axes, and period selection (1h/24h/7d/30d)
- **Dashboard** with btop-style overview: WAN traffic chart, gateway info, connectivity health, CPU/MEM gauges, network/WiFi panels, top clients, recent events
- **Device management** with list, get, restart, locate (LED flash), adopt, forget; 5-tab detail panel in TUI (Overview, Performance, Radios, Clients, Ports)
- **Client management** with list with type filtering (All/Wireless/Wired/VPN/Guest), block/unblock, kick
- **Network management** with list, get, create, update, delete VLANs; inline edit overlay in TUI
- **Firewall management** with policies, zones, ACL rules across three sub-tabs with visual rule reordering
- **Zoomable topology view** with gateway-to-AP tree, pan, zoom, fit-to-view, color-coded by device type and state
- **Historical statistics** with WAN bandwidth, client counts, DPI application/category breakdown
- **Hotspot voucher management** with create, list, delete, revoke guest vouchers
- **DNS policy management** with local DNS record CRUD
- **VPN, RADIUS, WAN interface inspection** for read-only views of VPN servers/tunnels, RADIUS profiles, WAN interfaces
- **Multi-profile configuration** with named controller profiles and interactive setup wizard (`config init`)
- **5 output formats**: table, JSON, compact JSON, YAML, plain text (`-o` flag)
- **OS keyring credential storage** for API keys and passwords with plaintext fallback
- **Environment variable support**: `UNIFI_API_KEY`, `UNIFI_URL`, `UNIFI_PROFILE`, `UNIFI_SITE`, `UNIFI_OUTPUT`, `UNIFI_INSECURE`, `UNIFI_TIMEOUT`
- **Shell completions** for Bash, Zsh, Fish via `completions` command
- **SilkCircuit theme** with neon-on-dark color palette, semantic highlighting, and ANSI fallback
- **Published library crate** (`unifly-api` on crates.io) for building custom UniFi tools
- **AI agent skill** that teaches coding assistants UniFi infrastructure management via the CLI
- **Cross-platform distribution** via Homebrew tap, shell/PowerShell installers, cargo install, GitHub releases for Linux (x86_64, aarch64), macOS (x86_64, aarch64), Windows (x86_64)

### Security

- TLS verification defaults to system CA store (self-signed certs require explicit `--insecure` flag)
- Config file permissions restricted to owner (0600) on Unix
- Credential storage via OS keyring with plaintext fallback only when keyring is unavailable

[Unreleased]: https://github.com/hyperb1iss/unifly/compare/v0.19.0...HEAD
[0.19.0]: https://github.com/hyperb1iss/unifly/compare/v0.18.0...v0.19.0
[0.18.0]: https://github.com/hyperb1iss/unifly/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/hyperb1iss/unifly/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/hyperb1iss/unifly/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/hyperb1iss/unifly/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/hyperb1iss/unifly/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/hyperb1iss/unifly/compare/v0.12.1...v0.13.0
[0.12.1]: https://github.com/hyperb1iss/unifly/compare/v0.12.0...v0.12.1
[0.12.0]: https://github.com/hyperb1iss/unifly/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/hyperb1iss/unifly/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/hyperb1iss/unifly/compare/v0.8.0...v0.10.0
[0.8.0]: https://github.com/hyperb1iss/unifly/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/hyperb1iss/unifly/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/hyperb1iss/unifly/compare/v0.2.0...v0.6.0
[0.2.0]: https://github.com/hyperb1iss/unifly/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/hyperb1iss/unifly/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/hyperb1iss/unifly/releases/tag/v0.1.0
