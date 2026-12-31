# Operational command notes

These notes cover what `unifly <command> --help` cannot tell you: transports,
prompts, defaults that change scope, and identifiers that look interchangeable
but are not. Sections follow the command families. The inventory at the end
lists every command path.

## Files and writes

`-F FILE` takes JSON or JSONC, comments and trailing commas included. Start
from `unifly skill examples`. Put the whole request in the file or in inline
flags: a request flag beside `-F` exits 2. `--dry-run` and `--after-system` still
work with a file.

Unknown keys are rejected by name, so a misspelled one never passes. VPN
payloads are the exception: they send extra keys on to the controller, because
its VPN records differ by type. Read a VPN record back after a write. An update
file holds only what changes, except that a VPN one always needs `name` and
`vpn_type`, or `name`, `interface_ip`, and `public_key` for a peer. A
create-only key such as `record_type` on `dns update` is rejected there.

These prompt, and exit 2 without a terminal unless you pass `--yes`:

- every `delete`, plus `devices remove`, `clients forget`, `admin revoke`,
  `hotspot purge`, `alarms archive-all`, and the `hotspot guests` writes;
- `devices restart`, `upgrade`, `provision`, and `port-cycle`, and
  `vpn connections restart`;
- `devices port-set` when it applies a file, a reset, or a trunk that allows all
  VLANs;
- `devices radio set`, `devices port-profiles update`, `wans update` and changes
  to `wifi ap-groups` membership on update;
- `system reboot` and `system poweroff`.

Everything else runs at once, including `clients block` and `kick`,
`networks update`, `wifi update`, `settings set`, every `reorder`, and raw `api`
writes.

Most get commands, device commands, and network `update`, `delete`, and `refs`
accept names. Other `update` and `delete` commands take the ID, and so do `vpn
servers get`, `vpn tunnels get`, `lags get`, `mc-lag-domains get`,
`switch-stacks get`, and the VPN records that need Session.

Creates print the new record, and `-o json | jq -r .id` captures its ID. The
exceptions include Session records with `_id`, vouchers come as an array, and
`sites create` and `system backup create` have no record to print. `-o plain`
prints the bare ID of all that have one. When the controller answers with
success and unifly cannot read the rest, a create warns on stderr, prints no
record, and exits 0. Commands that verify writes can instead exit nonzero
when readback fails. Look for the record before you send it again.

## Devices and switch ports

Transport decides which profiles can run a device command:

- `adopt` and `restart` use the Integration API when the profile has it,
  otherwise Session. A failure is not retried on the other path.
- `locate` uses Session when the profile has it. The Integration API documents no
  locate action, so expect a cloud profile to be refused.
- `remove` and `port-cycle` need the Integration API.
- `upgrade`, `provision`, `speedtest`, `ports`, `ports-export`, and `port-set`
  need Session HTTP.
- `lags`, `mc-lag-domains`, and `switch-stacks` need the Integration API from
  Network 11.

`port-set` works on 1-based port numbers and verifies the change against the
controller. Preview every one with `--dry-run -o json`, which prints an array
with `before`, `after`, `uplink`, and `connections` for each changed port. An
empty array means the port already matches. Stop and tell the user if `uplink`
is true or `connections` lists something they did not mention.

- VLAN flags take network names or Session IDs, not VLAN numbers and not the
  UUIDs from `networks list`. A name shared by two networks fails.
- `--mode trunk` without `--tagged-vlans` allows **every** VLAN. In a file, an
  omitted tag list keeps an existing trunk's list; a new trunk needs a list or
  `"tagged_all": true`. An empty array clears the list.
- PoE is `auto`, `off`, `pasv24`, or `passthrough`; `auto` is the "on" setting.
  Output spells passive PoE `passive24v`, which writes accept too.
- A file changes only the ports it lists, each by `index`. `"reset": true` (or
  `--reset`) removes a port's override.

`ports-export` always writes JSONC for `port-set -F`. It lists only ports with
an override; add `--all` for the rest. `--with-clients` adds
`// last-seen TIME: MAC (NAME, KIND)` comments, which make two exports
comparable with `git diff`.

## Clients and WiFi diagnostics

`block`, `unblock`, and `kick` go over Session HTTP whenever the profile has it.
Integration-only access can act only on clients that are connected now, and
Network 11 documents no such action there, so expect a refusal. Those three,
`forget`, `set-ip`, and `remove-ip` take a MAC, while `authorize` and
`unauthorize` take the client's ID. `-o plain` prints IDs, so read `mac` from
JSON. A VPN client has no MAC: its `mac` holds a stand-in made from its ID, and
these commands refuse it.

`roams`, `wifi`, reservations, `forget`, and guest authorization need Session
HTTP. `diagnose` also answers without it, from the current connection alone, and
lists what it could not read under `unavailable_sources`. The controller's log
can start later than `--since`, so an empty timeline does not prove there were no
drops. For a client that is offline, pass its MAC to `diagnose` or `roams`;
`wifi` needs an IPv4 address or a connected client. `roams` returns 50 events by
default, and each row nests its details, for example
`.parameters.DEVICE_FROM.name`, with `timestamp` in epoch milliseconds.

`set-ip` picks the network whose subnet holds the address unless you name one.
`remove-ip` clears the reservation on every network unless you name one.
`reservations` includes clients that are offline.

`wifi neighbors` takes `--within` in seconds. `wifi channels` lists what the
country allows, not what each AP uses; for that, read `radios` in
`devices list`. `topology -o json` holds `gateway`, `devices` (each with its
`clients`), and `unlinked_clients`.

## Networks

Preview `networks update` and `wifi update` with `--dry-run`. Use `-o json`
for masked before and after records or `-o plain` for changed fields.
After a write, unifly checks requested fields except passphrases against a
fresh read. A failure can mean some changes took effect. Inspect the saved
record before you retry.

- `networks delete` and `wifi delete` tell the controller to force only when you
  pass `--force`. `--yes` does not imply it. Run `networks refs NAME` first.
- Creating a gateway or switch network needs an IPv4 host and prefix
  (`--ipv4-host`, or `subnet` in a file), even with DHCP off. A switch network
  also needs the owning switch's UUID (`--device-id`). Enabling DHCP needs both
  range bounds. Unmanaged VLANs take neither.
- Isolation applies to gateway and switch networks. Internet access, mDNS
  forwarding, and IPv6 apply only to gateway networks. unifly refuses a setting
  the network's kind lacks before it sends anything.
- On update, repeat `--dns IP` to replace all DHCP DNS servers or use
  `--clear-dns` to restore Auto. `--dhcp-lease` takes seconds. Set `--zone` by
  UUID on a gateway network. `--dhcp`, `--isolated` and `--internet` take true or false.
- Turning DHCP off discards its range, so turning it back on needs
  `dhcp_enabled: true` and both bounds. `dhcp.dns_servers` takes one to four
  IPv4 addresses, and an empty list restores the gateway's own.
- `--ipv6 true` sets up prefix delegation with SLAAC on a network that has no
  IPv6 settings. If several WANs could delegate, choose one from `wans list`
  with `--ipv6-wan UUID`. `--ipv6 false` deletes the whole IPv6 configuration.
  Change an existing one in the console.

## WiFi

`--network` takes a network UUID or `native`. `--frequencies` takes GHz values
such as `2.4,5,6`. Payloads have no field for a RADIUS profile or client
isolation, so set those in the console. An SSID with per-network keys
(`preshared_key_count` above 0) has no single passphrase to update.

To change to a personal security mode, supply a new passphrase. Changing
`--broadcast-type` to `iot-optimized` removes standard-only options, including
band selection.

Use Session HTTP for AP groups, radio settings and switch port profiles.
`wifi ap-groups update NAME --device-macs MAC1,MAC2` replaces the whole group.
An empty `device_macs` array in a file clears it. A rename keeps membership.
Read `devices radio get AP --band 5 -o json` before tuning one band. Check
`wifi channels` for allowed channels. A radio change can disconnect clients.
`devices port-profiles update` affects every port using that profile. Access
blocks tagged VLANs. Trunk allows them all unless you give a tagged list.

`wifi list` is a summary. Read `wifi get NAME` for `hidden`,
`client_isolation`, `band_steering`, `mlo_enabled`, and `fast_roaming`. A
missing key means unknown, not off.

## Firewall, NAT, and ACL

Policies are evaluated by ascending `index` within one source and destination
zone pair, and the first match wins. `firewall audit` prints them in that order
with zone names, which makes it the best read before any change. It reports
configuration and does not simulate traffic. When a pair lists no catch-all
policy, its default verdict is unknown: say so rather than assume one.

- Policies, `reorder`, and `firewall audit` take a zone by name or UUID, in flags
  and in files. `--src-network` and `--dst-network` take names too, but
  `firewall zones create` and `update` need network UUIDs.
- `--states ESTABLISHED` in a block also drops replies to connections the other
  side opened. Use `NEW` to stop only new connections.
- An omitted `ip_version` means IPv4 and IPv6, but an IPv4 address filter does
  nothing for a host's IPv6 addresses.
- A create without `protocol` matches every protocol, ports or not. An update
  without it keeps the one the policy has, and `any` removes it. `--protocol`
  takes `tcp`, `udp`, `tcp_udp`, another name, a number, or `any`. `icmp` needs
  `--ip-version IPV4` and `icmpv6` needs `IPV6`.
- An allow policy creates no mirrored return policy unless you pass
  `--allow-return-traffic true`.
- Output describes a filter by `kind`; file payloads use `type`. The two shapes
  are not interchangeable.
- `policies update` accepts `--name`, `--description` and `--action`. Preview
  the replacement with `--dry-run` before changing what a rule permits.
- On update, the address and port flags change only what you name. A full
  `source_filter` or `destination_filter` in a file replaces that side.
- `policies patch` changes logging and flow reporting. `patch --enabled` rewrites
  the whole policy instead, which system policies refuse. Read it back.
- Group flags such as `--dst-port-group` take group names, but groups live in the
  Session API, so they need Session access on top of Integration.
- `--after-system` on create moves the new policy in a second request. If that
  fails, or the answer did not name the new policy, the command exits 1 and the
  policy sits ahead of the system rules. Do not create it again: move it with `policies reorder`.

`firewall zones refs` and `traffic-lists refs` accept names and search firewall
policies only, disabled ones included.

Check both `nat port-forwards list --all` and `nat policies list --all`.
Classic forwards have their own IDs. Start with `unifly skill examples classic-port-forward.json`. Create one with `-F` using string ports
(`dst_port`, `fwd_port`), IPv4 `fwd`, `name`, `proto`, `pfwd_interface` and
boolean `enabled`. Omitting `src` allows any source. Check the IPv4 address or
CIDR in `src`, `src_limiting_enabled: true` and `src_limiting_type: "ip"` with
`get ID -o json` before `update ID --enable`.

NAT needs Session HTTP. `--name` and `--description` set the same label, so pass
one. `--interface-id` ties a rule to a network: the WAN a forward comes in on, or
the one masqueraded traffic leaves by. Without it the rule names no interface.
It takes the network's name (`Internet 1`) or the ID another rule on that WAN
shows. `wans list` prints a different kind of ID, meant for `--ipv6-wan`. This
lists every name and ID, and the WANs are those whose `purpose` is `wan`. Keep the
filter: the raw records hold VPN keys. A forward does not prove the traffic is
admitted: look for a firewall policy that allows it, and check the reverse zone
pair, where a block with empty `connection_states` also matches the replies.

```bash
unifly api api/s/SITE/rest/networkconf | jq '.data[] | {_id, name, purpose}'
```

In an `acl` rule, an endpoint you omit matches any address. Selectors take
network UUIDs or IPv4 addresses and CIDRs, never zone IDs, and ports are single
numbers. MAC rules need `--network`; `--device` limits a rule to switches by UUID.
ACL files use the controller's names (`sourceFilter`, `networkIdFilter`,
`protocolFilter`).

## WAN, routes and dynamic DNS

`wans get NAME -o json` shows WAN addresses and configuration. The `dns` field
uses gateway telemetry, then Integration DNS, then manually configured
resolvers. The last fallback cannot confirm which servers are active.
Session HTTP supplies configuration. A cloud profile has Integration fields
only. Supply both DNS addresses together or use `--auto-dns` to clear them.
Routes default to enabled. Pick one next hop, interface or blackhole.
Use environment variable names with `wans ddns`. Changing providers requires
both credentials. A saved record confirms configuration only. Check the
provider separately for publication.

## Traffic rules

Classic `traffic-rules` and `traffic-rules objects` are separate collections.
Network 11.0.99 rejects classic creates with HTTP 501. Use objects there.
Network 10.0.162 takes string targets in object files. Network 11 takes
typed targets. Use `traffic-rules groups` to manage member groups. Supplying
members replaces the full list. New rules and objects default to disabled.

Use `dpi apps --all` for application IDs. A classic speed limit needs an
allow action and both rates. For objects, `--block-app` replaces the selected
apps. To change a block on all internet traffic to an app list, use a file
with explicit `secure.internet.everything` set to false. See
`skill examples traffic-rule.json` and `skill examples network-object.json`.

## DNS and traffic lists

`dns content-filtering list --all` reads rules. `dns content-filtering categories`
reads the controller's category names. Use Session HTTP and a Session network
ID with `dns content-filtering create --network ID --name Ads --category ADVERTISEMENT`.
New filters default to disabled. Inspect the targets before enabling. Each
list replaces the previous list in full. See `skill examples content-filter.json`.

`dns update ID` takes `--enabled true|false`, `--value`, `--domain`, `--ttl`, and
`--priority`, and leaves the rest of the record alone. A field the record's type
does not have, such as a TTL on an MX record, is refused. `traffic-lists update`
takes a file only. An SRV record needs a file, with `service`, `protocol`,
`port`, `priority`, and `weight`. `--record-type` is lowercase (`a`, `cname`,
`forward`). A record can exist and be off: check `enabled` when a name does not
resolve.

## Hotspot and guests

`hotspot list` shows vouchers; `hotspot guests` manages guest authorizations and
needs Network 11.1.61. The two use different IDs. `hotspot create` prints working
codes at once. `--minutes` counts from the first guest's sign-in and later guests
share that end time; `--guest-limit 1` makes a code single-use, and without it
any number of guests can use one. `hotspot purge` and
`guests end-matching` send their filter to the controller, which has its own
filter language. Try the same filter on `hotspot guests list --filter` before an
`end-matching`. Issued guest passwords go to the OS keyring; do not fetch them
through `api` or put them in a report.

## Events, alarms, and stats

`events threats` reads the dedicated threat log with the same bounds as
`events list`. If the endpoint is missing, it fails.

`events list` hides firewall blocks unless you pass `--include-firewall`.
`--limit` counts visible events, newest first, so a long window with the default
of 100 loses its oldest events: raise both together. An empty list does not prove
that nothing happened.

`events watch` prints one JSON object per line until interrupted. `--types` takes
categories (`device`, `client`, `network`, `system`, `admin`, `firewall`, `vpn`,
`unknown`, in any case); anything else, such as an `EVT_*` name, exits 2.

Alarms are the console's alert groups, separate from event history. `alarms
archive` marks a whole group read and deletes nothing.

`stats device`, `client`, and `dpi` select targets with `--macs`; `stats site` and
`gateway` cover everything and do not take it. `--start` and `--end` take RFC 3339
or Unix seconds. `--interval` sets the bucket and the default window: `5m` covers
12 hours, `hourly` 7 days, `daily` 30 days in 8-hour buckets on Network 11, and
`monthly` a year.

`dpi apps` and `dpi categories` are Integration reference data. `dpi status`,
`enable`, and `disable` need Session; `dpi status -o json` prints
`{"enabled": true}` or `{"enabled": false}`.

## System, sites, and admins

`system health`, backups, `reboot`, and `poweroff` need Session HTTP.
`system info` works with either. `system backup create` and `sites create` print
no record: list afterward to confirm. `sites create` takes a display name and the
controller picks the internal one. `admin revoke` and `admin update` take the ID
from `admin list`.

## VPN

`vpn servers` and `vpn tunnels` are read-only Integration inventories that list
when run bare or with `list`. All other VPN commands need
Session HTTP and use Session IDs, so an ID from one group does not work in the
other. Magic site-to-site is read-only.

Output redacts keys to `***REDACTED***` and nests controller fields under
`fields`. A write that still holds the placeholder is refused and names the field.
Leave a secret out of an update and unifly sends the live one back, so it stays;
an empty string removes it. `enabled` stays as it is when left out too. A new
`vpn_type` drops the old secrets, and a peer's new `public_key` drops its old
`private_key` but keeps the `preshared_key`, so include what the new one needs
if the controller needs it. Peer `get` and writes need the server ID; `peers list`
can omit it. `remote-access download-config` writes credentials to disk.

## Site settings

Use `settings` with `dns-shield`, `ips`, `ips-suppression`, `geo`, `mdns`,
`syslog` or `netflow` and then `get` or `set`. Each typed write takes flags
or a JSONC patch via `-F`. Lists replace existing entries. Honeypots live
under `ips`. For `dns-shield set`, clearing stored custom resolvers requires
`--allow-secret-removal` with the file. For mDNS changes spanning services and scope,
the controller saves services first. Check both after a failure.

`settings set` checks the saved values, excluding hidden credentials. A failed
read or a mismatch exits nonzero even if part of the edit succeeded. Inspect
`settings get KEY` before retrying.

`settings set KEY FIELD VALUE` merges one field and leaves the rest. `--data`
takes a JSON object for several. Machine formats drop `x_` fields, `utm_token` and `sdns_stamp`
unless you pass `--with-secrets`, and an update restores the ones you left out.
Arrays are the exception: replacing an array that holds credentials is refused
unless you include them or pass `--allow-secret-removal`. The table view shows a
credential as `***`, which `settings set` refuses. `settings export` always prints
JSON.

## Cloud

`cloud` commands read Site Manager with its own API key, never a LAN profile's
key. `cloud whoami` reports what the key can see and when it expires. A cloud
profile can also run any Integration command against one console, set by
`--host-id` or found automatically when there is only one. `cloud switch` saves a
new default site to the profile; use `--site` for a single command. ISP metrics
can be partial, with a warning on stderr.

## Release checks

`unifly check-update -o json` asks GitHub and exits 0 whether or not an update
exists; read `update_available`. `unifly --version` stays offline.

## Demo fleet

`--demo-fleet` (or `UNIFI_DEMO_FLEET=true`) reads no configuration or
credentials and never opens a connection. It answers reads of devices, clients,
networks, WiFi, firewall, NAT, ACL, DNS records, vouchers, sites, events,
alarms, WANs, health, topology, and `stats site|gateway|dpi`, plus `--dry-run`
for `devices port-set` and `firewall policies create`. The refusal message lists
the rest. The fleet has faults to find: an offline AP, one waiting for firmware,
a dark camera port, and an unplugged second WAN.

`--demo-seed N` selects another fleet, and the same seed always gives the same
names and IDs. Times follow the launch time. `stats` rows ignore `--attrs`.
`unifly tui --demo-fleet` opens the dashboard on the same data.
