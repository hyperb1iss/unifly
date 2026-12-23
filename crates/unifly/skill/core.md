## Start here

Use unifly to inspect and manage UniFi Network infrastructure. This guide
ships inside the installed binary, so it matches that binary's commands.

**This page is enough for most read-only questions.** Pick a command below,
take its field names from the cheat sheet, and answer. Every other topic costs
context, so load one only when the task reaches it:

- `unifly skill workflows`: plan a change, prove isolation or exposure, trace
  an outage, or write a monitor.
- `unifly skill commands`: notes per command family, mostly about writes, plus
  every command path. It is by far the longest, so read one section
  (`unifly skill commands | sed -n '/^## Firewall/,/^## /p'`, which also covers
  NAT and ACL) or one family's paths (`unifly skill commands | grep 'unifly vpn'`).
  `unifly skill commands | grep '^## '` lists the sections.
- `unifly skill concepts`: set up access, handle secrets, parse stats rows, or
  use the raw `api` command.
- `unifly skill examples`: list payload templates; add a name to print one.
- `unifly <command> --help`: exact flags, defaults, and accepted values.

## Pick the command

Add `-o json` to each of these, because the user's config can change the default
format. Add `-p PROFILE` or `-s SITE` when the user names a controller or site.

- Is anything wrong? `system health` (WAN latency and speed test included),
  `alarms list`, and `devices list --all` for any `state` other than `Online`.
- What happened, and when? `events list --within 48 --limit 1000` (hours,
  newest first).
- What did an outage affect? `devices get NAME`, then the events around its
  `last_seen` and the switch port it hangs from.
- Why did a client drop or roam? `clients diagnose NAME --since 24h`. It already
  merges events, roams, and the current connection.
- Clients by SSID, AP, band, VLAN, or signal? `clients list --all`.
- AP radios, channel load, firmware, or uptime? `devices list --all`.
- What is on a switch port? `devices ports SWITCH --with-clients`.
- Does anything have this address? `clients list --all`, `devices list --all`,
  and `clients reservations` for a machine that is off.
- Why does a name not resolve? `dns get NAME`: a record can exist with `enabled`
  false. `dns update ID --enabled true` turns it on.
- Who is using the bandwidth now? `clients list --all`, ranked by `bandwidth`;
  `stats gateway --interval 5m` for WAN totals.
- Can one network reach another? `networks list --all` for each one's zone,
  then `firewall audit --source-zone ZONE` and `acl list --all`.
- What is reachable from the internet? `nat policies list --all` and
  `firewall audit --source-zone External`.
- What depends on this record? `networks refs`, `firewall zones refs`, or
  `traffic-lists refs`.
- What would this change do? `--dry-run` on `devices port-set`,
  `acl create|update`, and `firewall policies create|update`. No other write has
  a preview, `nat` and `dns` included.
- What can this profile reach? `doctor`.

Names match exactly, ignoring case. A device takes a name, ID, IP, or MAC; a
client also takes its hostname. `clients find TEXT` matches substrings.

## Read the output

- Save a big list once and query the file:
  `unifly clients list --all -o json > clients.json`. Lists are JSON arrays.
- Lists stop at 25 rows unless you pass `--all`; `events list` and `alarms list`
  stop at 100. `hotspot list` has no `--all`, so raise its `--limit`.
- `--filter "state.eq('Offline')"` takes one `eq`, `contains`, or `in`
  expression. A misspelled field matches nothing and still exits 0.
- A client's `name` is often `null`. Label clients with
  `.name // .hostname // .mac`, and guard before `test()` or `contains()`.
- Timestamps are UTC. Bandwidth is bytes per second (`* 8 / 1e6` for Mbps). The
  output does not say whether a client's `tx` is its upload or its download, so
  rank by the sum.
- Check the exit status before trusting an empty result: a failed read never
  proves that a rule, client, or reference is absent. `0` is success, `1`
  general failure, `2` usage or an unanswered confirmation, `3`
  authentication, `4` not found, `5` unsupported with this access, `6`
  conflict, `7` connection or TLS, `8` timeout.

## JSON field names

Each line names a record and its keys; `[]` marks the elements of an array.
Keys are snake_case, and the controller's wire names (`uplink`, `radio_table`,
`datetime`, `msg`) do not appear. For a record not listed, read its keys with
`jq '.[0] | keys'`.

```text
device: id mac ip name model serial device_type state firmware_version
  firmware_updatable adopted_at last_seen client_count uplink_device_id
  uplink_device_mac uplink_port_idx uplink_medium ports radios stats
  ipv6_addresses wan_ipv6
device.ports[]: index name state speed_mbps max_speed_mbps connector poe
device.radios[]: frequency_ghz channel channel_width_mhz wlan_standard
  channel_utilization_pct tx_retries_pct
device.stats: uptime_secs cpu_utilization_pct memory_utilization_pct
  load_average_1m load_average_5m load_average_15m last_heartbeat
  uplink_bandwidth
device.stats.uplink_bandwidth: tx_bytes_per_sec rx_bytes_per_sec
client: id mac ip name hostname client_type connected_at uplink_device_id
  uplink_device_mac switch_port network_id network_name vlan is_guest
  blocked tx_bytes rx_bytes bandwidth os_name device_class use_fixedip
  fixed_ip wireless ipv6_addresses
client.bandwidth: tx_bytes_per_sec rx_bytes_per_sec
client.wireless: ssid bssid channel frequency_ghz signal_dbm noise_dbm
  satisfaction tx_rate_kbps rx_rate_kbps
event: id timestamp category severity event_type raw_key message
  device_mac client_mac site_id
alarm: id timestamp category severity message archived device_mac client_mac
  site_id
health[]: subsystem status num_adopted num_sta tx_bytes_r rx_bytes_r
  latency wan_ip gateways extra
wan: id name ip gateway dns
switch_port: index name link_state mode native_network_name native_vlan_id
  tagged_network_names tagged_vlan_ids tagged_all poe_mode speed_setting
  link_speed_mbps stp_state connections
switch_port.connections[]: kind mac ip name vlan_id
diagnosis: conclusion current timeline gaps unavailable_sources since
network: id name enabled management vlan_id subnet gateway_ip dhcp
  firewall_zone_id isolation_enabled internet_access_enabled
wifi: id name enabled security broadcast_type network_id frequencies_ghz
zone: id name network_ids origin
policy: id name enabled index action source destination source_summary
  destination_summary protocol_summary schedule connection_states ip_version
  logging_enabled origin
audit: source_zone destination_zone findings policy
nat: id name enabled nat_type protocol src_address src_port dst_address
  dst_port translated_address translated_port interface_id rule_index
acl: id name enabled index rule_type action source_summary
  destination_summary origin
dns: id domain policy_type value enabled ttl_seconds origin
voucher: id name code created_at activated_at expires_at expired
  time_limit_minutes authorized_guest_limit authorized_guest_count
```

- `switch_port` rows come from `devices ports`, with `connections` only under
  `--with-clients`. `diagnosis` comes from `clients diagnose`, and `audit` rows
  from `firewall audit`. The rest match their `list` and `get` commands.
- Join a client to its AP or switch on `uplink_device_mac`, the other device's
  `mac`. A policy carries only zone IDs (`source.zone_id`); `firewall audit`
  adds both zone names.
- Enum values are PascalCase: `device_type` is `Gateway`, `Switch`,
  `AccessPoint`, or `Other`; `state` is `Online`, `Offline`, `Updating`,
  `PendingAdoption`, and so on; `client_type` is `Wired`, `Wireless`, `Vpn`,
  `Teleport`, or `Unknown`; `severity` is `Info`, `Warning`, `Error`, or
  `Critical`; `action` is `Allow`, `Block`, or `Reject`; `nat_type` is
  `Masquerade`, `Source`, or `Destination`.
- These are lowercase: health `status` (`ok` when healthy), port `mode`
  (`access`, `trunk`), `poe_mode`, `uplink_medium`, and `connections[].kind`
  (`client`, `device`).
- `wireless` is `null` for wired clients. On cloud or Integration-only access it
  can be `null` for any client, as can `bandwidth`, the byte counters, and
  `uplink_device_mac`. Tell wired from wireless by `client_type`.

## Work against the right controller

Take the profile and site from the user's request. `config profiles` lists
profiles, and `config show` prints them with secrets masked. Never print
credential files or secret environment variables. The profile's `auth_mode`
decides what works:

- `integration`: an API key. Integration API and, on UniFi OS, Session HTTP.
- `session`: username and password. Session HTTP and live events.
- `hybrid`: both of the above.
- `cloud`: `cloud` fleet reads and the Integration API, nothing that needs
  Session.

Events, alarms, stats, health, NAT, switch port settings, and site settings
need Session HTTP. `events watch` needs a password (`session` or `hybrid`).
After an exit 3 or 5, run `doctor -o json` and read `capabilities` before
changing credentials. If no profile exists, have the user run
`unifly config init`, or `unifly config cloud-setup` for Site Manager, and type
the credentials in themselves.

## Change something

1. Read the record and note its ID and current values.
2. Preview with `--dry-run -o json` where the command has it. Elsewhere, show
   the user the exact command or payload and what it replaces. Write
   `<passphrase>` or the like for a secret, there and in reports, and pass real
   ones in a file only you and the user can read, not as a flag.
3. Apply only what the user authorized. `--yes` skips the CLI's prompt; it does
   not grant permission. Complex payloads go in `-F FILE`, and `list` output is
   not a valid write payload.
4. Read the record back and compare the fields you meant to change. After a
   timeout or an unclear failure, read before retrying, because a second create
   makes a duplicate.

Creates print the new record on stdout, so `-o plain` captures its ID. Backups and
sites print none: list afterward.

## Demo fleet

`unifly --demo-fleet COMMAND` answers from a synthetic, offline network: a safe
place to try a read or a filter. Commands it cannot answer exit 5 with "not
available in demo mode". When `UNIFI_DEMO_FLEET` turns it on, a note on stderr
says the data is synthetic: tell the user that this is not their network. The separate `--demo` flag redacts a real network in the TUI; it
does not make a command safe or offline.
