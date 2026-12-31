+++
title = "CLI Reference"
description = "CLI commands, flags, output formats, and gotchas"
weight = 1
+++

Every command supports `--help` for exhaustive flag listings. This page documents subcommands, key flags, and gotchas you won't find in `--help`.

**API legend:** **I** = Integration API (API key). **L** = Session API (API key on UniFi OS, or username/password). **H** = Works in any mode, enriched when session HTTP access exists.

## Commands

| Command         | Alias      | API   | Description                                                                                               |
| --------------- | ---------- | ----- | --------------------------------------------------------------------------------------------------------- |
| `devices`       | `dev`, `d` | H     | Manage adopted and pending devices                                                                        |
| `clients`       | `cl`       | H     | Manage connected clients and DHCP reservations                                                            |
| `networks`      | `net`, `n` | I     | Manage networks and VLANs                                                                                 |
| `wifi`          | `w`        | Mixed | Manage WiFi broadcasts (SSIDs) and scan the radio environment                                             |
| `firewall`      | `fw`       | Mixed | Manage firewall policies, zones, and groups                                                               |
| `nat`           |            | L     | Manage NAT policies and classic forwards                                                                  |
| `acl`           |            | I     | Manage ACL rules                                                                                          |
| `doctor`        |            | H     | Check the selected profile, site and API access                                                           |
| `dns`           |            | Mixed | Manage DNS records and content filters                                                                    |
| `traffic-lists` |            | I     | Manage traffic matching lists                                                                             |
| `traffic-rules` |            | L     | Manage classic traffic rules, network objects and member groups                                           |
| `hotspot`       |            | I     | Manage hotspot vouchers and active guest access                                                           |
| `vpn`           |            | Mixed | Manage VPN servers, site-to-site tunnels, WireGuard peers, client profiles, connections, and VPN settings |
| `events`        |            | L     | View and stream events                                                                                    |
| `alarms`        |            | L     | Manage alarms                                                                                             |
| `stats`         |            | L     | Query statistics and reports                                                                              |
| `sites`         |            | Mixed | Manage sites                                                                                              |
| `admin`         |            | L     | Administrator management                                                                                  |
| `system`        | `sys`      | Mixed | System operations and info                                                                                |
| `settings`      |            | L     | Read and write site-level settings sections                                                               |
| `topology`      | `topo`     | H     | Show network topology tree                                                                                |
| `dpi`           |            | Mixed | List DPI applications and categories, or turn DPI on and off                                              |
| `radius`        |            | I     | View RADIUS profiles                                                                                      |
| `wans`          |            | Mixed | Inspect WANs and manage DNS, IPv6, routes and dynamic DNS                                                 |
| `countries`     |            | I     | List available country codes                                                                              |
| `cloud`         |            | Cloud | Query the Site Manager fleet (consoles, sites, devices, ISP, SD-WAN)                                      |
| `check-update`  |            | -     | Check GitHub for a newer stable release of unifly                                                         |
| `config`        |            | Local | Manage CLI configuration                                                                                  |
| `completions`   |            | Local | Generate shell completions                                                                                |
| `skill`         |            | Local | Read the built-in agent guide and examples or install the discovery skill                                 |
| `api`           |            | Mixed | Raw API passthrough (GET/POST/PUT/PATCH/DELETE any endpoint)                                              |
| `tui`           |            | H     | Launch the real-time terminal dashboard                                                                   |

{% <tip> %}
Try `unifly --demo-fleet devices list` without a controller. Device and client lists default to 25 rows. Pass `--all` for complete results or `--limit 200` for a larger page.
{% </tip> %}

`ls` works wherever a command has a `list` subcommand. A few longer names have short forms too: `clients search` (`find`), `clients res` (`reservations`), `clients reserve` and `unreserve` (`set-ip` and `remove-ip`), `wifi rogueap` (`neighbors`), and `vpn s2s`, `ra`, `peer`, and `magic-s2s` (`site-to-site`, `remote-access`, `peers`, and `magic-site-to-site`).

## Update checks

Run `unifly check-update` to query GitHub directly for the latest stable release. The command bypasses the [automatic check interval](@/guide/installation.md#update-checks) and needs no controller profile. Use `-o plain` for the latest version alone.

For scripts, use `unifly check-update -o json`. A nonzero exit code means the check failed. On success, read `update_available` to see whether a newer version exists. The result also includes `current`, `latest` and `url`.

## Connection checks

Run `unifly doctor` to test the active profile or `unifly -p home doctor -o json` to inspect a named profile. The report includes the site, TLS mode, timeout, and a result for each check. Credentials stay out of the report.

A status of `ok` or `partial` exits successfully. For automation, check the capability your task requires. A value of `null` means the probe did not run. A status of `failed` exits with an error and still prints the report.

## Devices

```bash
unifly devices list                             # Devices, including pending ones where available
unifly devices list --filter "state.eq('Online')"  # Filter by status
unifly devices get <DEVICE>                     # Device details
unifly devices pending                          # Devices awaiting adoption
unifly devices adopt <MAC>                      # Adopt a pending device
unifly devices remove <DEVICE>                  # Unadopt a device
unifly devices restart <DEVICE>                 # Restart
unifly devices locate <DEVICE> --on true        # Flash LED (--on false to stop)
unifly devices port-cycle <DEVICE> <PORT>       # Power-cycle a PoE port
unifly devices stats <DEVICE>                   # Real-time device stats
unifly devices upgrade <DEVICE>                 # Trigger firmware upgrade
unifly devices upgrade <DEVICE> --url <URL>     # Upgrade from a firmware file you host
unifly devices provision <DEVICE>               # Force re-provision config
unifly devices speedtest                        # WAN speed test (gateway only)
unifly devices tags                             # List device tags
```

`<DEVICE>` is the device name (case-insensitive), ID, IP, or MAC in any common spelling (`aa:bb:cc:dd:ee:ff`, `AA-BB-CC-DD-EE-FF`, `aabb.ccdd.eeff`). A name two devices share is an error that lists both; pass an ID then. `adopt` takes the MAC, since a pending device is not in the adopted inventory yet.

All profiles support `list`, `get`, `adopt`, and `restart`. The Integration API handles `port-cycle` and `remove`. The Session API handles `locate`, `upgrade`, `provision`, and `speedtest`, and adds details such as client counts and uplink MACs. On a cloud profile unifly still tries `locate`, but Network 11 documents no such action there, so expect it to be refused.

### Switch Ports (config-as-code)

```bash
unifly devices ports <DEVICE>                   # Current port config
unifly devices ports <DEVICE> --with-clients    # Annotate with connected clients
unifly devices ports-export <DEVICE>            # Export overrides as JSONC
unifly devices ports-export <DEVICE> --all      # Include every port
unifly devices port-set <DEVICE> 5 --mode access --native-vlan IoT --dry-run
unifly devices port-set <DEVICE> 5 --mode access --native-vlan IoT  # Applies at once
unifly devices port-set <DEVICE> -F ports.jsonc --dry-run
unifly devices port-set <DEVICE> -F ports.jsonc # Shows the changes, then asks
unifly devices port-set <DEVICE> 5 --reset      # Back to controller defaults; asks
```

Port indices are **1-based**, matching the controller's wire format. `port-set -F` accepts a JSONC payload (comments and trailing commas allowed) with splice semantics: ports not listed keep their existing override, and a per-port `"reset": true` removes that port's override entirely. `--with-clients` adds connection annotations, and on `ports-export` it prepends `// last-seen <timestamp>: <mac>` comment lines for git-diff drift detection. `ports-export` always writes JSONC, whatever `-o` says. See [Switch Ports](@/guide/switch-ports.md) for the full workflow and payload schema.

### Switching inventory

Network API 11 adds site-wide switching reads:

```bash
unifly devices lags list --all
unifly devices lags get <UUID>
unifly devices mc-lag-domains list --all
unifly devices mc-lag-domains get <UUID>
unifly devices switch-stacks list --all
unifly devices switch-stacks get <UUID>
```

These commands require Integration access and accept the standard output
formats. A controller without these endpoints returns its API error.

### AP groups

Run `unifly wifi ap-groups list --all` to find an AP group and `unifly wifi ap-groups get North -o json` to see its members. All three families below use Session HTTP. Names resolve case-insensitively, and an exact ID wins.

```bash
unifly wifi ap-groups create --name North --device-macs 02:00:00:00:00:01,02:00:00:00:00:02
unifly wifi ap-groups update North --name Upstairs
unifly wifi ap-groups update Upstairs --device-macs 02:00:00:00:00:01
unifly wifi ap-groups delete Upstairs
```

Membership changes replace the entire list. They can interrupt clients on removed APs. A rename keeps existing members. Create or update with `-F group.jsonc` using `{"name":"North","device_macs":["02:00:00:00:00:01"]}`. An empty `device_macs` array clears the group. A group affects the SSIDs already associated with it.

### AP radio settings

```bash
unifly devices radio get ap-lobby
unifly devices radio get ap-lobby --band 5 -o json
unifly devices radio set ap-lobby --band 5 --channel 36 --width 80 --power medium
unifly devices radio set ap-lobby --band 5 --channel auto --power auto
```

Select a device by name, ID, IP, or MAC. The JSON array contains configured Session radio rows. `ng`, `na` and `6e` correspond to 2.4, 5 and 6 GHz. `ht` is the configured width in MHz. Automatic channels may differ from the active channel. Use `unifly wifi channels` to check allowed channels. Power accepts auto, low, medium, high or an integer in dBm within the radio's supported range. For `set -F radio.jsonc`, use `{"band":"5","channel":36,"width":80,"power":16}`. Omitted settings and other radios keep their values. Tuning may disconnect clients.

### Switch port profiles

```bash
unifly devices port-profiles list --all
unifly devices port-profiles create --name Desks --mode access --native-vlan Office --poe auto
unifly devices port-profiles get Desks -o json
unifly devices port-profiles update Desks --mode trunk --tagged-vlans Voice,Guest
unifly devices port-profiles delete Desks
```

A profile update affects every port using the profile. Access blocks tagged VLANs. Trunk without a tagged list allows all VLANs. Supplying a list limits tagged traffic to the named networks. Network flags accept names or Session IDs. For `-F profile.jsonc`, use Session fields such as `{"name":"Desks","tagged_vlan_mgmt":"block_all","poe_mode":"auto"}`. Use `native_networkconf_id` for the native network, and pair `"tagged_vlan_mgmt":"custom"` with `tagged_networkconf_ids` containing Session IDs. Use `devices port-set` for individual port overrides.

## Clients

```bash
unifly clients list                             # Connected clients
unifly clients list --all --filter "client_type.eq('Wireless')"  # All wireless clients
unifly clients find "ring-doorbell"             # Search by name, IP, or MAC
unifly clients get <CLIENT>                     # Client details
unifly clients reservations --all               # DHCP reservations, offline clients included
unifly clients set-ip <MAC> --ip 10.0.10.50    # Create DHCP reservation
unifly clients set-ip <MAC> --ip 10.0.10.50 --network <ID|NAME>  # Scoped to network
unifly clients remove-ip <MAC> --network <ID|NAME>  # Remove it from one network
unifly clients remove-ip <MAC>                  # Remove it from every network
unifly clients block <MAC>                      # Block from connecting
unifly clients unblock <MAC>                    # Unblock
unifly clients kick <MAC>                       # Force reconnection
unifly clients authorize <ID> --minutes 60      # Authorize guest access
unifly clients unauthorize <ID>                 # Revoke guest access
unifly clients forget <MAC>                     # Remove from client history
unifly clients diagnose <CLIENT> --since 7d    # Events, roams and current connection
unifly clients roams <CLIENT>                   # Roaming history (last 50 events, or --limit N)
unifly clients wifi <CLIENT>                    # WiFi experience details for a client
```

`<CLIENT>` is a name, hostname, ID, IP (IPv4 or any of the client's IPv6 addresses), or MAC in any common spelling. Most other `get` commands take an ID or the record's name, compared case-insensitively (DNS policies by domain, vouchers by code). VPN records, LAGs, MC-LAG domains, and switch stacks take only the ID.

When Session HTTP is available, `list` adds traffic, hostname, wireless, and VLAN details. Guest authorization takes the client ID from `clients list -o plain`, and can cap usage with `--data-limit-mb`, `--rx-limit-kbps`, and `--tx-limit-kbps`. Guest authorization, `forget`, and DHCP reservations need Session HTTP. Without a session, `block`, `unblock`, and `kick` try the Integration API, which documents no such action on Network 11.

Client diagnosis defaults to 24 hours. Pass a duration such as `12h` or `7d`. Use a MAC for an offline device. In JSON, check `unavailable_sources` and `gaps` before drawing conclusions from the timeline. A current AP or signal reading cannot explain a past disconnect on its own.

## Networks

```bash
unifly networks list                            # All networks/VLANs
unifly networks get <ID|NAME>                   # Full network details
unifly networks create --name "IoT" --management gateway --vlan 20 --ipv4-host "10.0.20.1/24"
unifly networks create -F network.json          # Create from JSON file
unifly networks update <ID|NAME> --enabled false
unifly networks update Guest --dns 192.0.2.10 --dns 192.0.2.11 --dhcp-lease 7200
unifly networks update Guest --clear-dns --dry-run
unifly networks update Guest --dhcp true --dhcp-start 10.0.20.100 --dhcp-stop 10.0.20.200
unifly networks update Guest --isolated true --internet false --zone <UUID>
unifly networks update <ID|NAME> --ipv6 true      # Prefix delegation from the WAN, by SLAAC
unifly networks update <ID|NAME> --ipv6 true --ipv6-wan <UUID>
unifly networks delete <ID|NAME>
unifly networks refs <ID|NAME>                   # What depends on this network?
```

Run `networks refs` before you delete a network. It prints the controller's list of records that still use the network, as JSON.

Add `--dry-run` to `networks update` or `wifi update` to see the resolved changes without saving. Use `-o json` for masked `before` and `after` records or `-o plain` for changed field names. After a write the CLI checks requested settings against a fresh read. If the check fails, inspect the record before retrying. A change may have applied. The check skips passphrases.

For updates, use flags or `--from-file changes.json`. A file needs at least one change, for example `{"vlan_id": 20}`. Unknown fields and empty DHCP objects fail validation.

The network list shows each IPv6 prefix. Use `networks get` to see the mode, aliases, SLAAC, DHCPv6, router advertisement priority and IPv6 DNS servers. A delegated prefix reads `-` until the WAN has one.

To enable IPv6 on a network without IPv6 settings, use `--ipv6 true`. The gateway advertises a delegated prefix for SLAAC. The CLI uses the WAN shared by the site's other delegated networks, or the only WAN on the site. If several WANs qualify, run `unifly wans list` and pass `--ipv6-wan <UUID>` with `--ipv6 true`. In JSON, use `ipv6_wan_id` with `ipv6_enabled`. To remove all IPv6 settings, use `--ipv6 false`.

Gateway- and switch-managed creation require `--ipv4-host <ADDRESS/PREFIX>`,
even with DHCP disabled. Switch-managed creation also requires
`--device-id <UUID>` for its L3 switch. Gateway and switch DHCP creation require
both `--dhcp-start` and `--dhcp-stop`; ranges must contain IPv4 addresses
in ascending order. Unmanaged VLANs do not accept DHCP or IPv4 settings.

Repeat `--dns` for up to four IPv4 addresses. The list replaces the previous servers.
Use `--clear-dns` for automatic DNS. Set the lease in seconds with `--dhcp-lease`.
Only gateway networks take a zone or internet access setting.

You can also pass a file to `networks update`. Omitted fields keep the
fresh controller value, including an omitted range bound:

```json
{
  "dhcp_enabled": true,
  "dhcp": { "range_start": "10.0.20.100", "range_stop": "10.0.20.200" }
}
```

Turning DHCP off clears the server configuration. To turn it back on,
provide both range bounds; the controller does not return the old range
while DHCP is disabled. A range-only edit requires an active DHCP server.

### WAN, static routes and dynamic DNS

`wans list` and `wans get "Internet 1"` combine Integration identity
with Session configuration and current gateway addresses. Cloud profiles
return the Integration fields only. `id` is the Integration UUID when
available. `session_id` is the WAN network record. A PPPoE link can have
an active IP without a configured static address. The `dns` field uses gateway
telemetry first, then Integration DNS. If neither supplies addresses and
`wan_dns_preference` is manual, it falls back to `wan_dns1` and `wan_dns2`.
Matching configured values alone cannot prove which resolvers are active.
Secrets stay out of the output.

WAN changes require confirmation. Changing DNS or IPv6 can interrupt
connectivity. Replace a DNS pair together. One address clears the other slot.
Use `--auto-dns` or `--auto-dns-v6` to return to automatic DNS.
`--pd-size 0` requests automatic prefix delegation sizing.

```sh
unifly wans update "Internet 1" --dns 192.0.2.53,192.0.2.54
unifly wans update "Internet 1" --ipv6 dhcpv6 --pd-size 56
unifly wans update "Internet 1" --ipv6 static --ipv6-address 2001:db8::2 \
  --ipv6-prefix 64 --ipv6-gateway 2001:db8::1
unifly wans routes create --name branch --destination 192.0.2.0/24 \
  --next-hop 198.51.100.1 --enabled false
unifly wans ddns create --hostname edge.example.org --interface wan \
  --service noip --login-env DDNS_LOGIN --password-env DDNS_PASSWORD
```

Static routes accept one of `--next-hop`, `--interface` (a Session network
ID), or `--blackhole`. Routes default to enabled with distance 1.
`wans routes get` also accepts a name and `wans ddns get` a hostname.
Use the record ID for updates and deletes. For DDNS pass environment
variable names only. Omit credential flags on update to keep the existing
values. Changing provider requires both credentials. Readback verifies public fields. A saved DDNS record does not
prove a provider accepted its credentials or published an address.

## WiFi

```bash
unifly wifi list                                # All SSIDs
unifly wifi get <ID|NAME>                       # SSID details
unifly wifi create --name "Guest" --network <ID> --security wpa2-personal --passphrase "..."
unifly wifi create -F wifi.json                 # Create from JSON file
unifly wifi create --name "Sensors" --network <ID> --broadcast-type iot-optimized \
  --passphrase "..." --frequencies 2.4
unifly wifi ap-groups list --all
unifly wifi ap-groups get <ID|NAME>
unifly wifi update <ID> --enabled false
unifly wifi update <ID> --network <UUID> --frequencies 2.4,5
unifly wifi update <ID> --broadcast-type standard --network native
unifly wifi update <ID> --broadcast-type iot-optimized --dry-run
unifly wifi update <ID> --security wpa3-personal --passphrase "..."
unifly wifi update <ID> --name "Studio" --passphrase "..."
unifly wifi update <ID> --channel-2g-locked-to-6 true --dtim-period-2g-locked-to-3 true
unifly wifi delete <ID>                         # Asks first
unifly wifi delete <ID> --force                 # Delete even if in use; still asks
unifly wifi neighbors                           # Scan nearby APs (RF environment)
unifly wifi channels                            # Channels your country allows, by band
```

Changing to a personal security mode needs a new passphrase. Use the console
for RADIUS and per-network key changes. Moving to IoT-optimized WiFi drops
standard-only options such as band selection and steering. `wifi ap-groups`
manages group membership via Session HTTP.

A `--from-file` payload spells security modes in PascalCase (`"Wpa2Personal"`), while the `--security` flag takes kebab-case (`wpa2-personal`, the default). `neighbors` and `channels` read the Session API, so they need Session HTTP even though SSID management does not. `neighbors` shows 25 results unless you pass `--all` or `--limit`.

## Firewall

### Audit

```bash
unifly firewall audit
unifly firewall audit --source-zone Hotspot --destination-zone Internal -o json
```

The audit groups policies by zone pair and orders them by index. It flags disabled rules, missing order or zone information, filters it cannot interpret, and cross-zone allows with no endpoint filters. Review the policy details before changing a rule. Protocols, schedules and connection state can narrow a match. The audit cannot establish reachability or prove that a policy is unused.

### Policies

```bash
unifly firewall policies list
unifly firewall policies get <ID|NAME>
unifly firewall policies create --name "Block IoT" --action block \
  --source-zone <ID> --dest-zone <ID>
unifly firewall policies create --name "Studio to NAS" --action allow \
  --source-zone Internal --dest-zone Servers \
  --protocol tcp --dst-port 22,445
unifly firewall policies create -F policy.json --dry-run
unifly firewall policies update <ID> --action block --name "Guest DNS" --description "Direct DNS" --dry-run
unifly firewall policies update <ID> --report-flow true --dry-run -o json
unifly firewall policies update <ID> -F policy.json
unifly firewall policies patch <ID> --enabled false    # Turn a policy off
unifly firewall policies patch <ID> --logging true     # Toggle logging
unifly firewall policies patch <ID> --report-flow true # Flow reporting
unifly firewall policies delete <ID>
unifly firewall policies reorder --source-zone <ID> --dest-zone <ID> --get
unifly firewall policies reorder --source-zone <ID> --dest-zone <ID> --set <ID1,ID2,...>
unifly firewall policies reorder --source-zone <ID> --dest-zone <ID> --set <ID1,ID2,...> --after-system
```

Use `--dry-run` on `create` or `update` with either flags or a JSON file. The
table shows changed fields. JSON and YAML include the full proposed request
in `after`. The `before` field holds the current settings for updates and
`null` for creates. Plain output lists changed field names. A preview can
read the controller to resolve names or load the current policy. It sends
no changes and cannot predict whether the controller will accept them.
With `--after-system`, placement happens separately after creation. If it
fails, the command exits 1 and names the policy: it exists, ahead of the
system rules, so move it with `reorder` rather than create it again.

`patch` changes only `--enabled`, `--logging` and `--report-flow`. The controller accepts patches for logging and flow reporting, so `--enabled` reads and rewrites the whole policy. Use `update` for `--name`, `--description`, `--action`, traffic filters, connection states, IP version and protocol.

Order matters because the first match wins. `reorder --get` shows the current order for a zone pair. `--set` replaces the policies that run before the system-defined rules, or the ones after them with `--after-system`. `policies` commands and `firewall audit` take zones by name or ID. `firewall zones create` and `update` need network IDs.

The `--report-flow true|false` flag also works on create and update.

Without `--protocol`, a new policy matches every protocol and an update keeps
the one it has. `any` removes the limit. `icmp` needs `--ip-version IPV4`, and
`icmpv6` needs `IPV6`. `policies get` shows a policy's protocol and schedule;
the list and audit tables do not.

On update, a port flag keeps the existing address restrictions. An address
flag keeps the ports. File shorthands such as `dst_port` work the same way.
To replace an entire filter or change a negated condition, specify
`source_filter` or `destination_filter` in a file and preview it first.
New allow policies leave mirrored return traffic disabled unless
`--allow-return-traffic true` is explicit. External and gateway destination
zones reject mirrored return policies on Network 11.

### Zones

```bash
unifly firewall zones list
unifly firewall zones get <ID|NAME>
unifly firewall zones refs Hotspot
unifly firewall zones create --name "IoT Zone" --networks <ID1,ID2>
unifly firewall zones create -F zone.json
unifly firewall zones update <ID> --networks <ID1,ID2>
unifly firewall zones delete <ID>
```

The `refs` command lists firewall policies that use the zone as a source,
a destination or both. Disabled policies count too. Use `-o plain` for one
policy ID per line. An empty result says nothing about other dependencies,
such as networks assigned to the zone.

### Groups

```bash
unifly firewall groups list
unifly firewall groups list --type port-group
unifly firewall groups get <ID|NAME>
unifly firewall groups create --name "Web Ports" --type port-group --members "80,443,8000-8002"
unifly firewall groups create --name "IoT Nets" --type address-group --members "10.0.30.0/24"
unifly firewall groups update <ID> --members "80,443"
unifly firewall groups delete <ID>
```

Gotchas: groups use the **Session API** (`rest/firewallgroup`), not Integration; an API key on UniFi OS is sufficient. Types: `port-group` (default), `address-group`, `ipv6-address-group`. The `external_id` UUID in group responses is what firewall policies reference. Policy `create`/`update` resolve group **names** for you via `--src-port-group` / `--dst-port-group` / `--src-address-group` / `--dst-address-group` flags (or `dst_port_group` / `dst_address_group` shorthand fields in `--from-file` JSON).

## NAT

Check both lists when auditing inbound access. Classic port forwards and
v2 NAT policies are separate collections. Both need Session HTTP.

```bash
unifly nat port-forwards list --all -o json
unifly nat port-forwards get <ID|NAME>
unifly nat port-forwards create -F forward.json
unifly nat port-forwards update <ID> --disable
unifly nat port-forwards update <ID> -F changes.json
unifly nat port-forwards delete <ID>
```

This example creates a disabled IPv4 forward. Ports are strings. Use `tcp`,
`udp` or `tcp_udp` and select `wan` or `wan2`. Omitting `src` allows any source.
Use an IPv4 address or CIDR for `src`. Check `get <ID> -o json` for the expected
`src`, `src_limiting_enabled: true` and `src_limiting_type: "ip"` before enabling.
Change source groups in the UniFi console. To enable the rule, use `update <ID> --enable`. A file update takes only
the fields you want to change.

```json
{
  "name": "Lab HTTPS",
  "enabled": false,
  "proto": "tcp",
  "pfwd_interface": "wan",
  "src": "198.51.100.0/24",
  "dst_port": "8443",
  "fwd": "192.0.2.22",
  "fwd_port": "443"
}
```

### NAT policies

```bash
unifly nat policies list
unifly nat policies get <ID|NAME>
unifly nat policies create --name "Masquerade" --type masquerade --interface-id "Internet 1"
unifly nat policies create -F nat.json
unifly nat policies update <ID> --name "New Name" --enabled true
unifly nat policies delete <ID>
```

Use `nat policies update <ID>` to modify an existing rule. Pass any
combination of `--name`, `--type`, `--enabled`, address/port flags, or
`--from-file`. Only the specified fields are changed. A rule has one label,
which `--name` and `--description` both set, so pass one of them.

`--interface-id` ties a rule to a network: the one traffic arrives on for
`destination`, the one it leaves by for the others. It takes the network's name
or its ID. The ID `wans list` prints is a different one. To see the names, list
the networks and look for a `purpose` of `wan`. The filter matters, because the
raw records hold VPN keys:

```bash
unifly api api/s/<SITE>/rest/networkconf | jq '.data[] | {_id, name, purpose}'
```

NAT types: `masquerade` (outgoing interface address), `source` (explicit rewrite), `destination` (DNAT). NAT routes through the Session v2 API: an API key on UniFi OS is sufficient, and session-only profiles work too (`nat policies list` populates from the session refresh snapshot). Only pure-Integration setups without session HTTP access cannot manage NAT.

## ACL

Use `--dry-run` to preview a create or update. With `-o json`, `before`
contains the current writable fields (null on create) and `after` is the
request body. Remove `--dry-run` to apply the change.

```bash
unifly acl list
unifly acl get <ID|NAME>
unifly acl create --name "Block DNS" --rule-type ipv4 --action block \
  --source-ip 192.0.2.0/24 --destination-port 53 --protocol TCP,UDP --dry-run
unifly acl create --name "Allow printer" --rule-type mac --action allow \
  --network <NETWORK_UUID> --source-mac aa:bb:cc:00:11:22 --dry-run
unifly acl update <ID> --destination-port 80,443 --protocol TCP --dry-run
unifly acl create -F acl.json --dry-run
unifly acl update <ID> -F changes.json --dry-run
unifly acl delete <ID>
unifly acl reorder --get                        # Current order
unifly acl reorder --set <ID1,ID2,...>          # Apply new order
```

For IPv4, choose network UUIDs (`--source-network`, `--destination-network`)
or addresses and CIDRs (`--source-ip`, `--destination-ip`) on each side.
Both support port lists. A port alone matches any address on create. On
update, a port flag keeps the current address selector. MAC rules require
a network UUID and accept `--source-mac` and `--destination-mac`. Changing
a MAC address matches the full address unless the replacement filter sets
`prefixLength` in a file. Use
`--device` to restrict enforcement to specific switch UUIDs. Separate
multiple values with commas. Omitted filters on create leave that part
of the rule unrestricted.

Files use Network ACL field names. For example, `acl.json` can contain
the following IPv4 rule.

```json
{
  "name": "Block DNS",
  "type": "IPV4",
  "action": "BLOCK",
  "enabled": true,
  "sourceFilter": {
    "type": "IP_ADDRESSES_OR_SUBNETS",
    "ipAddressesOrSubnets": ["192.0.2.0/24"]
  },
  "destinationFilter": { "type": "PORTS", "portFilter": [53] },
  "protocolFilter": ["TCP", "UDP"]
}
```

Update files contain only the fields to change. An explicit `PORTS`
endpoint replaces any address selector. Omit unchanged filters instead
of passing null. When migrating from 0.16, replace firewall zone flags
with the relevant network or address selectors. Zone IDs and network
IDs refer to different objects.

## DNS

Use Session HTTP for content filtering. The controller supplies its own category names. To block ads for a network, create a disabled rule with its Session network ID and the `ADVERTISEMENT` category. Inspect the targets before enabling it.

```bash
unifly dns content-filtering list --all -o json
unifly dns content-filtering categories
unifly dns content-filtering create --name "Guest ads" --network <NETWORK_ID> --category ADVERTISEMENT
unifly dns content-filtering get <ID> -o json
unifly dns content-filtering update <ID> --enabled true
unifly dns content-filtering delete <ID>
```

For specific clients use `--client` with comma-separated MACs. Each supplied list replaces that whole list. To keep existing categories when adding ad blocking, include them alongside `ADVERTISEMENT`. Use `-F` for JSON or JSONC including `safe_search`, `allow_list`, `block_list` and `schedule`. Start with `unifly skill examples content-filter.json`. The CLI checks the saved fields after every write. A successful readback confirms the controller configuration. Test DNS resolution from a client on the selected network to check enforcement.

### DNS records

```bash
unifly dns list
unifly dns get <ID|NAME>
unifly dns create --record-type a --domain "nas.home" --value "10.0.10.5"
unifly dns create -F record.json
unifly dns update <ID> --enabled false
unifly dns update <ID> --value "10.0.10.6" --ttl 300
unifly dns update <ID> -F change.json
unifly dns delete <ID>
```

`--ttl` goes up to 86400 seconds, or 604800 for a CNAME record.

Use lowercase record types (`a`, `aaaa`, `cname`, `mx`, `txt`, `srv`, `forward`). The table displays uppercase names. To create an SRV record, use `--from-file`. The file must specify the domain, server domain, service, protocol, port, priority, and weight. An update changes only what you name, with flags or in a file such as `{"value": "10.0.10.6"}`, and a field that the record's type does not have is refused. Traffic list updates require a file. The kind of a record is fixed when it is created: an update file that names `policy_type` (or `list_type` for a traffic list) is refused.

## Traffic Lists

```bash
unifly traffic-lists list
unifly traffic-lists get <ID|NAME>
unifly traffic-lists refs "Admin ports" -o json
unifly traffic-lists create --name "Ad servers" --list-type ipv4 --items "1.2.3.4,5.6.7.8"
unifly traffic-lists create -F list.json
unifly traffic-lists update <ID> -F change.json
unifly traffic-lists delete <ID>
```

Choose `ports`, `ipv4` or `ipv6` for the list type. Before deleting a list,
use `refs` to find source and destination IP or port filters in firewall
policies. The scan includes negated matches and disabled policies. Check
the exit status before reading an empty result. The scan does not cover
other products or policy types.

## Traffic rules and network objects

Classic traffic rules and network objects are separate inventories. On Network 10.0.162, the classic API accepted app blocks and bandwidth limits. Network 11.0.99 still listed classic rules but returned HTTP 501 on creation. Use network objects on that version. The CLI never retries a write against a different collection.

Use `dpi apps --all` to look up application IDs. These examples leave the new rules disabled.

```bash
unifly traffic-rules list --all
unifly traffic-rules create --name "Lab block" --client 02:00:00:00:00:21 --action block --app 3
unifly traffic-rules create --name "Lab limit" --client 02:00:00:00:00:21 --action allow --internet --download-kbps 10000 --upload-kbps 2000
unifly traffic-rules groups create --name Tablets --client 02:00:00:00:00:21,02:00:00:00:00:22
unifly traffic-rules groups list --all
unifly traffic-rules objects create --name "Tablet policy" --group <GROUP_ID> --block-app 3 --download-kbps 10000
unifly traffic-rules objects get <ID> -o json
unifly traffic-rules objects update <ID> --enabled true
unifly traffic-rules objects delete <ID>
```

All three groups support `list`, `get`, `create`, `update` and `delete`. Get, update and delete take the record ID. For network targets, supply Session IDs with `--network`. A group membership update replaces the entire list. For a classic bandwidth limit, choose the allow action and supply both rates. App blocks need neither rate. An object's `--block-app` selects the applications to block. On a new object the speed limit applies to all traffic for the selected clients or networks.

Use `-F` instead of flags for a JSON or JSONC patch. Omit IDs and fields you want to keep. Nested settings merge, arrays replace the previous list. See `unifly skill examples traffic-rule.json` and `unifly skill examples network-object.json`. Network 10.0.162 uses a string array for object targets. For that controller use a file with `"target_type":"CLIENTS","targets":["02:00:00:00:00:21"]`. Network 11 accepts typed target objects as shown in the template.

## Events

```bash
unifly events threats --within 24 --all         # Dedicated threat feed
unifly events list                              # Recent events (last 24h)
unifly events list --within 4                   # Events from last 4 hours
unifly events list --within 168 --limit 500      # Up to 500 events from the last week
unifly events list --include-firewall           # Include firewall-block events
unifly events watch                             # Live event feed (WebSocket)
unifly events watch --types Device              # Filter by category
unifly events watch --types Device,Client       # Multiple categories
```

`events threats` uses the same time and result filters as `events list`.
If the controller lacks the threat feed, the command reports an error.

Event history uses the system log on modern controllers and the legacy event
endpoint on older controllers. Firewall-block events are hidden by default;
intrusion-prevention events remain visible. The limit counts visible results,
including when the controller returns several pages of firewall blocks first.
The TUI uses the same history source and default filtering.

The `--types` flag accepts `EventCategory` values (case-insensitive): `Device`, `Client`, `Network`, `System`, `Admin`, `Firewall`, `Vpn`, `Unknown`.

{% <warning> %}
`--types` takes category names, not `EVT_*` glob patterns. Use `Device` not `EVT_SW_*`.
{% </warning> %}

## Statistics

```bash
unifly stats site                               # Site-level stats
unifly stats device                             # Per-device bandwidth
unifly stats client                             # Per-client stats
unifly stats gateway                            # Gateway stats (WAN, uptime)
unifly stats dpi                                # DPI application breakdown
unifly stats dpi --group-by by-cat              # Group by category
unifly stats gateway --interval 5m              # High-resolution data
unifly stats site --interval daily              # Long-term trends
```

Supported intervals: `5m` (high resolution), `hourly` (default), `daily`, `monthly`.

Every report but `stats dpi` accepts `--start` and `--end` as RFC 3339 or
Unix-second timestamps. The client selects the controller's legacy or modern engine.
Network 11 returns native 5-minute, hourly, 8-hour (`daily`), or monthly
buckets. Modern JSON rows include the actual bucket `duration` in
milliseconds; byte rates must divide by that duration. Missing metrics
remain absent, and fractional measurements retain their precision.

Without explicit bounds, modern requests cover 12 hours, 7 days, 30 days,
or 365 days respectively. Monthly requests retain monthly history rather
than substituting the shorter-lived 8-hour series.

## Hotspot

```bash
unifly hotspot list
unifly hotspot get <ID|NAME>
unifly hotspot create --name "Day Pass" --count 10 --minutes 1440
unifly hotspot create --name "Cafe" --count 50 --minutes 120 \
  --guest-limit 1 --data-limit-mb 500 --rx-limit-kbps 10000
unifly hotspot delete <ID>
unifly hotspot purge --filter "status.eq('EXPIRED')"  # Bulk delete
```

`hotspot create` prints the working codes. `--minutes` counts from when the first guest uses a voucher, and later guests share that end time. `--guest-limit 1` makes a voucher single-use. Without a limit, any number of guests can use it.

`hotspot list` returns 100 vouchers at a time. Page with `--limit` and `--offset`.

### Guest authorizations

On controllers with the [Network 11.1.61 API](https://developer.ui.com/network/v11.1.61/openapi.json), list guests to find an authorization UUID. The voucher ID identifies the pass used to sign in. One voucher can cover multiple devices.

```bash
unifly hotspot guests list -o json
unifly hotspot guests get <AUTHORIZATION_UUID>
unifly hotspot guests end <AUTHORIZATION_UUID>
unifly hotspot guests end-matching --filter <FILTER>
unifly hotspot guests issue-password <AUTHORIZATION_UUID>
unifly hotspot guests revoke-password <AUTHORIZATION_UUID>
```

Guest reads omit portal contact details and passwords. To end several sessions, first run `guests list --filter` with the same controller filter and review the matches. UniFi ends access for up to 500 devices per request. The command repeats the same filter until zero devices match, including new arrivals. End access by voucher ID before deleting the voucher. Writes ask for confirmation unless you pass `--yes`.

Issuing a password replaces any previous password and can trigger the configured guest data webhook. The command stores the new password in the OS keyring under service `unifly`, account `guest/<AUTHORIZATION_UUID>`. Use your keyring app to retrieve it. If the controller withholds the password or storage fails, check the guest in UniFi before retrying. Revocation invalidates the password on the controller. Remove the saved copy from your keyring.

## Admin

```bash
unifly admin list                               # List site administrators
unifly admin invite --name "Alex" --email "alex@example.com" --role admin
unifly admin revoke <ADMIN_ID>                  # Positional, not --email
unifly admin update <ADMIN_ID> --role readonly
```

Gotcha: `revoke` takes a positional admin ID, not an email flag.

## Alarms

```bash
unifly alarms list                              # Dashboard alert groups
unifly alarms list --unarchived                 # Active alarms only
unifly alarms archive <ID>                      # Acknowledge an alert group
unifly alarms archive-all                       # Acknowledge all alert groups
```

On modern controllers, alarms are the dashboard's critical alert groups.
An archive command marks the selected group as read; it does not delete event
history. A group can represent multiple occurrences of the same alert.
Older controllers retain their legacy alarm archive behavior.

## DPI

```bash
unifly dpi apps                                 # List known applications (Integration)
unifly dpi categories                           # List known categories (Integration)
unifly dpi status                               # Current DPI state (Session)
unifly dpi enable                               # Turn on DPI (Session)
unifly dpi disable                              # Turn off DPI (Session)
```

## System

```bash
unifly system info                              # Application version
unifly system health                            # Site health summary (Session)
unifly system sysinfo                           # Controller system info (Session)
unifly system backup create                     # Create backup
unifly system backup list                       # List backups
unifly system backup download <FILENAME>        # Download to the current directory
unifly system backup download <FILENAME> --path /srv/backups
unifly system backup delete <FILENAME>          # Delete backup
unifly system reboot                            # Reboot hardware (UDM only)
unifly system poweroff                          # Power off hardware (UDM only)
```

{% <warning> %}
`reboot` and `poweroff` are destructive and require confirmation (`-y` to skip).
{% </warning> %}

## VPN

```bash
unifly vpn servers                              # List VPN servers (Integration)
unifly vpn servers get <ID>                     # Inspect one VPN server
unifly vpn tunnels                              # List site-to-site tunnels (Integration)
unifly vpn tunnels get <ID>                     # Inspect one tunnel
unifly vpn status                               # Live IPsec tunnel status
unifly vpn health                               # VPN subsystem health
unifly vpn site-to-site list                    # List site-to-site VPN records
unifly vpn site-to-site get <ID>                # Inspect one site-to-site VPN record
unifly vpn site-to-site create -F vpn.json      # Create a site-to-site VPN
unifly vpn site-to-site update <ID> -F vpn.json # Update a site-to-site VPN
unifly vpn site-to-site delete <ID>             # Delete a site-to-site VPN
unifly vpn remote-access list                   # List remote-access VPN servers
unifly vpn remote-access get <ID>               # Inspect one remote-access VPN server
unifly vpn remote-access create -F vpn.json     # Create a remote-access VPN server
unifly vpn remote-access update <ID> -F vpn.json # Update a remote-access VPN server
unifly vpn remote-access suggest-port           # Suggest available OpenVPN ports
unifly vpn remote-access download-config <ID>   # Download an OpenVPN client config
unifly vpn remote-access delete <ID>            # Delete a remote-access VPN server
unifly vpn clients list                         # List configured VPN clients
unifly vpn clients get <ID>                     # Inspect one configured VPN client
unifly vpn clients create -F vpn.json           # Create a configured VPN client
unifly vpn clients update <ID> -F vpn.json      # Update a configured VPN client
unifly vpn clients delete <ID>                  # Delete a configured VPN client
unifly vpn connections list                     # List VPN client connections
unifly vpn connections get <ID>                 # Inspect one VPN client connection
unifly vpn connections restart <ID>             # Restart one VPN client connection
unifly vpn peers list [SERVER_ID]               # List WireGuard peers, optionally by server
unifly vpn peers get <SERVER_ID> <ID>           # Inspect one WireGuard peer
unifly vpn peers create <SERVER_ID> -F peer.json # Create a WireGuard peer
unifly vpn peers update <SERVER_ID> <ID> -F peer.json # Update a WireGuard peer
unifly vpn peers delete <SERVER_ID> <ID>        # Delete a WireGuard peer
unifly vpn peers subnets                        # List subnets already used by peers
unifly vpn magic-site-to-site list              # List magic site-to-site VPN configs
unifly vpn magic-site-to-site get <ID>          # Inspect one magic site-to-site VPN config
unifly vpn settings list                        # List VPN-related site settings
unifly vpn settings get teleport                # Inspect one VPN setting
unifly vpn settings set teleport --enabled true # Toggle a VPN setting
unifly vpn settings patch peer-to-peer -F peer.json   # Apply a JSON payload
```

Gotchas: `servers` and `tunnels` are read-only Integration API inventory; everything else is Session-backed and works with an API key on UniFi OS. Create and update for `site-to-site`, `remote-access`, `clients`, and `peers` are payload-driven: build the JSON with `--from-file` (see the [examples/](https://github.com/hyperb1iss/unifly/tree/main/crates/unifly/skill/examples) templates). Sensitive material such as WireGuard private keys and IPsec pre-shared keys is **redacted** in both `get` and `create` output. An update file needs `name` and `vpn_type`, or `name`, `interface_ip`, and `public_key` for a peer, even when they do not change. One that leaves a secret or `enabled` out keeps the current value, except that a new `vpn_type` drops the old secrets and a peer's new `public_key` drops its old private key. An ID that belongs to a LAN or to another kind of VPN is refused by `update` and `delete`, and so is a create file whose `purpose` belongs to another kind. VPN deletes and `connections restart` ask for confirmation. The full walkthrough lives on the [VPN page](@/guide/vpn.md).

## Settings

```bash
unifly settings list                            # All site setting sections
unifly settings get dpi                         # One section
unifly settings set dpi enabled true            # Patch one field
unifly settings set usg --data '{"mss_clamp": "auto"}'  # Merge a JSON object
unifly settings export                          # JSON dump of every section, secrets left out
unifly settings export --with-secrets           # Include credential fields
```

After a write, `settings set` reads back the requested fields. A mismatch or a
failed read exits nonzero. Some changes may already have applied, so check
`settings get` before retrying. Hidden credentials cannot be verified.

Site-level settings live in Session API setting sections. `set` performs a read-modify-write of the whole section. Credential fields (`x_`, `utm_token` and `sdns_stamp`) show as `***` in table mode and are left out of JSON/YAML output and `export` unless you pass `--with-secrets`. `set` never erases a credential the update left out. Session-gated: needs an API key on UniFi OS or session credentials. Details on the [Site Settings page](@/guide/settings.md).

### Security, mDNS and telemetry

Each section below supports `get` and `set`. Read the current values with `-o json` before changing them. For a network ID, use the Session `_id` from `unifly api api/s/default/rest/networkconf` on the default site. Substitute your site's short name in the URL.

```bash
unifly settings dns-shield get -o json
unifly settings dns-shield set --state manual --server cloudflare,google
unifly settings ips set --mode ids --network "$LAN" --category emerging-dns,emerging-malware
unifly settings ips set --honeypot "$LAN=192.168.1.3"
unifly settings ips-suppression set --allow src:subnet:192.0.2.0/24
unifly settings ips-suppression set -F suppressions.jsonc
unifly settings geo set --enabled true --action block --direction ingress --countries AQ
unifly settings mdns set --enabled-for some --network "$LAN,$IOT" --mode custom --service apple_airPlay
unifly settings syslog set --enabled true --this-controller false --ip 192.0.2.5 --port 514
unifly settings netflow set --enabled true --network "$LAN" --server 192.0.2.6 --port 2055 --flow-version 10
```

Each `set` accepts either flags or `-F` with a JSON or JSONC patch. Omitted fields keep their values. A supplied array **replaces the whole list**. To clear one, pass `[]` in a file. A readback mismatch exits 1, even when the controller saved other changes.

- DNS Shield (`doh`) supports `off`, `auto`, `manual` and `custom`. Available resolvers and custom DNS support depend on the gateway. For custom mode, use a private file with `"state":"custom"`, `"server_names":[]` and a `custom_servers` array. Each entry needs `server_name`, an `sdns_stamp` starting with `sdns://`, and an `enabled` boolean. To remove stored custom resolvers, pass `--allow-secret-removal` alongside `-F` with `{"state":"off","custom_servers":[]}`. Default settings output hides DNS stamps and the IPS `utm_token` alongside `x_` credentials.
- IPS `ids` detects threats and `ips` blocks them. Use `disabled` to stop inspection. Select networks and categories when first enabling inspection. A honeypot needs an unused address on its network outside the DHCP pool. Supplying honeypots enables them unless you add `--honeypot-enabled false`.
- IPS exclusions take `src`, `dest` or `both`, then `ip`, `subnet` or `network`, then the address, CIDR or Session ID. Files use `whitelist` for exclusions and `alerts` for signature suppressions. This example suppresses one signature for one source only.

```json
{
  "alerts": [
    {
      "id": 123,
      "gid": 1,
      "signature": "Example signature",
      "type": "track",
      "tracking": [{ "direction": "src", "mode": "ip", "value": "192.0.2.10" }]
    }
  ]
}
```

- Country restrictions (`usg_geo`) use `ip_filtering` with `enabled`, `action`, `traffic_direction` and comma-separated `countries`. An allow list blocks traffic from unlisted countries in the selected direction.
- mDNS uses `enabled_for`, `enabled_for_network_ids`, `mode` and `predefined_services` entries such as `{"code":"apple_airPlay"}`. Custom services take `name` and `address`. For a change to both services and network scope, unifly saves and checks services first. If the scope write fails, the saved services remain. Run `unifly settings mdns get` before retrying.
- Syslog (`rsyslogd`) stores `port` as a string. NetFlow uses numeric `port` and `version`, a collector `server` and an array of `network_ids`. Version 10 selects IPFIX.

## Cloud (Site Manager)

```bash
unifly cloud whoami                             # Key expiry and granted access
unifly cloud hosts                              # Consoles visible to the API key
unifly cloud hosts get <ID>                     # One console in full
unifly cloud sites                              # Sites across the fleet
unifly cloud devices                            # Devices across all consoles
unifly cloud devices --host <ID>                # Scope to one console
unifly cloud isp                                # ISP metrics, 5-minute interval
unifly cloud isp --type 1h                      # ISP metrics, 1-hour interval
unifly cloud isp query --sites <ID1,ID2>        # Only these Site Manager site IDs
unifly cloud sdwan                              # SD-WAN configs
unifly cloud sdwan get <ID>                     # One SD-WAN config
unifly cloud sdwan status <ID>                  # Deployment status and error count
unifly cloud switch <SITE>                      # Point the cloud profile at a site
```

`cloud` talks directly to the Site Manager fleet API at `api.ui.com` with a Site Manager API key; no controller connection is involved. The exception is `cloud switch`, which asks the console for its sites through the connector. With `auth_mode = "cloud"`, regular Integration-backed commands (`networks list`, `firewall policies list`, ...) tunnel through the cloud connector to one console. Set up with `unifly config cloud-setup`; the full story is on the [Cloud & Site Manager page](@/guide/cloud.md).

## Other Commands

```bash
unifly topology                                 # Network tree visualization
unifly topology -o json                         # The same tree as data
unifly radius profiles                          # List RADIUS profiles
unifly wans list                                # List WAN interfaces
unifly sites list                               # List sites
unifly sites create --name "Branch Office"      # Create site
unifly sites delete <NAME>                      # Delete site
unifly countries                                # Country codes for WiFi regulatory
```

## Raw API

Escape hatch for controller endpoints. Paths beginning with `integration/` use
API-key authentication and preserve cloud connector routing. Other paths use
the Session client with automatic CSRF handling.

Unlike the other commands, `unifly api` prints what the controller sends without
masking anything. Network, WiFi and settings records can hold VPN keys and
passphrases, so pick the fields you need with `jq` before sharing the output.

```bash
unifly api api/s/default/stat/sitedpi                    # GET a session endpoint
unifly api v2/api/site/default/nat                       # GET a v2 endpoint
unifly api api/s/default/stat/stadpi -m post -d '{"type":"by_app"}'  # POST
unifly api api/s/default/set/setting/teleport -m put -d '{"enabled":true}'      # PUT
unifly api integration/v1/sites/<site-id>/hotspot/vouchers/<id> -m delete       # DELETE
```

## Configuration

```bash
unifly config init                              # Interactive setup wizard
unifly config cloud-setup                       # Guided Site Manager (cloud) profile
unifly config show -o table                     # Show saved config with secrets masked
unifly config set auth_mode hybrid              # Set a config value
unifly config set profiles.office.site branch   # Set a value on another profile
unifly config set-password                      # Store the profile's secrets in the keyring
unifly config set-password office               # For a specific profile
unifly config profiles                          # List profiles (* = default)
unifly config use <PROFILE>                     # Switch default profile
unifly config theme                             # List themes; add a name to save one
```

Valid `config set` keys: `controller`, `site`, `auth_mode`, `api_key`, `api_key_env`, `host_id`, `host_id_env`, `username`, `insecure`, `timeout`, `ca_cert`. `auth_mode` accepts `integration`, `session`, `hybrid`, or `cloud` (`legacy` is normalized to `session`). A key without a `profiles.<NAME>.` prefix applies to the active profile, and setting a value on a profile that does not exist creates it, so check the name. Anything else, such as `totp_command` or the `[defaults]` table, goes in `config.toml`; see [Configuration](@/guide/configuration.md).

## `--from-file` / `-F`

Most create/update commands accept `-F <file.json>` to read the request body from a JSON file. Use it for anything the flags cannot express. Put every field in the file: a request flag next to `-F` exits 2, and so does a key the command does not know. VPN files are the exception, and send extra keys on to the controller.

Accepted by: `dns content-filtering`, `traffic-rules` and its groups and objects, typed `settings` commands, `devices radio set`, `devices port-profiles`, `wifi ap-groups`, `networks`, `wifi`, `firewall policies`, `firewall zones`, `firewall groups`, `nat policies`, `nat port-forwards`, `acl`, `dns`, `traffic-lists`, `vpn site-to-site`, `vpn remote-access`, `vpn clients`, `vpn peers`, `vpn settings patch`, and `devices port-set` (JSONC for switch port config-as-code).

JSONC is accepted everywhere: comments and trailing commas are stripped before parsing.

```bash
unifly networks create -F network.json
unifly firewall policies create -F policy.json
```

See [examples/](https://github.com/hyperb1iss/unifly/tree/main/crates/unifly/skill/examples) for payload templates.

## List Filtering (`--filter`)

`--filter` on list commands is evaluated **client-side** and supports exactly one expression, with three operators:

```bash
unifly devices list --filter "state.eq('Online')"
unifly clients list --filter "name.contains('cam')"
unifly networks list --filter "vlan_id.in('20','30','40')"
```

Field paths address the JSON output shape (dot notation for nesting), so run the command with `-o json` to see the names. Values compare case-insensitively. An unparseable expression fails with exit code 2 before the command fetches anything. A well-formed expression that names a field the output lacks still matches nothing and exits 0, so a silent empty result usually means a misspelled field, not an empty collection. An empty expression applies no filter.

The controller evaluates filters for `hotspot purge`, `hotspot guests list` and `hotspot guests end-matching`. Available fields differ by endpoint. For example, use `unifly hotspot guests list --filter "guestDetails.roomNumber.eq('101')"` to check which devices match a room number.

## Capturing Created IDs

Create commands print the created entity on stdout in the requested output format, with the human confirmation line on stderr. That makes ID capture a one-liner:

```bash
NET_ID=$(unifly networks create --name "IoT" --vlan 30 \
  --management gateway --ipv4-host "10.0.30.1/24" -o json | jq -r '.id')

# -o plain emits just the new ID
ZONE_ID=$(unifly firewall zones create --name "IoT Zone" -o plain)
```

`sites create` and `system backup create` have no record to print. VPN records name the ID `_id`, and `hotspot create` prints an array. If the controller accepts a create but unifly cannot read its answer, the command warns on stderr, prints no record, and exits 0, so look for the record before you create it again. VPN create output has sensitive fields (private keys, PSKs) redacted, same as `get`.

## Offline Agent Guide

The installed binary serves its matching agent guidance without connecting
to a controller or reading credentials:

```bash
unifly skill
unifly skill commands
unifly skill concepts
unifly skill workflows
unifly skill examples
unifly skill examples network-iot-vlan.json > network.json
```

The command inventory is generated from the CLI parser. Guide topics print
plain Markdown; named examples print the raw file, regardless of `--output`.
The installable agent skill is a small stub that loads this guide. Binaries
that predate the command need an update.

```bash
unifly skill --install                 # ~/.agents/skills/unifly/SKILL.md
unifly skill --install --claude        # Claude Code's skills directory
unifly skill --install --dir <DIR>     # DIR/unifly/SKILL.md
```

`--install` prints the installed path on stdout. It leaves an identical skill
alone, upgrades one from `npx skills add` or an earlier release, and refuses
(exit code 6) to replace any other `SKILL.md` without `--force`. It never
writes through a symlinked skill directory or file.

## Global Flags

```text
-p, --profile <NAME>     Controller profile to use
-c, --controller <URL>   Controller URL (overrides profile)
-s, --site <SITE>        Site name or UUID
-o, --output <FORMAT>    Output: table, json, json-compact, yaml, plain
-k, --insecure           Accept self-signed TLS certs (--insecure=false forces verification)
-v, --verbose            Increase verbosity (-v, -vv, -vvv)
-q, --quiet              Suppress non-error output
-y, --yes                Skip confirmation prompts
    --timeout <SECS>     Request timeout (default 30, profiles may override)
    --color <MODE>       Color: auto, always, never
    --theme <NAME>       Color theme for this run (env UNIFLY_THEME)
    --no-cache           Force fresh login (bypass session cache)
    --no-effects         Turn off TUI animations (also NO_EFFECTS=1)
    --api-key <KEY>      Local or Site Manager API key (one-shot override)
    --host-id <ID>       Site Manager console to reach (env UNIFI_HOST_ID)
    --totp <CODE>        One-time MFA code for this login (env UNIFI_TOTP)
    --demo               Hide SSIDs, MACs, public IPs, and listed names in the TUI (env UNIFI_DEMO)
    --demo-fleet         Use the synthetic offline demo fleet (env UNIFI_DEMO_FLEET)
    --demo-seed <SEED>   Demo fleet seed (env UNIFI_DEMO_SEED)
```

The [environment variable table](@/guide/configuration.md#environment-variables) lists the variable behind each flag.

`--demo` hides private details only in the TUI, as [`[demo]` in the config file](@/guide/configuration.md#redact-a-recording) sets. Controller and cloud commands cannot sanitize their output, so in demo mode (`--demo`, `UNIFI_DEMO=1`, or `enabled = true` under `[demo]` in the config file) without `--demo-fleet` they exit with code 5 before they connect or read credentials, rather than print real data. The error names the switch that is on; no `config set` key covers the file switch, so set `enabled = false` under `[demo]` in the file to turn it off. `config`, `skill`, and `completions` still run with `--demo`. With `--demo-fleet` added, the synthetic fleet answers as usual and `config` is refused.

`--insecure` is tri-state: absent defers to the profile and `[defaults]`, `-k` / `--insecure` accepts self-signed certificates, and `--insecure=false` forces verification no matter what the config says. The explicit value requires the equals form (`--insecure false` does not parse). `--timeout` has no baked-in flag default; when the flag and `UNIFI_TIMEOUT` are absent, the profile's `timeout` wins, then `[defaults]`, then the built-in 30 seconds.

## Demo Fleet

`--demo-fleet` (or `UNIFI_DEMO_FLEET=1`) answers a curated set of read-only commands from the synthetic, offline fleet the [TUI demo mode](@/reference/tui.md#demo-mode) uses, so CLI screenshots need no controller, credentials, or config file. Every output format works, except that `devices ports-export` always writes JSONC as it does against a real controller, and `--demo-seed <N>` picks a different fleet that is just as reproducible.

| Area          | Commands                                                                                                                                                      |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Diagnosis     | `system health`, `system info`, `alarms list`, `wans list`                                                                                                    |
| Devices       | `devices list`, `devices get`, `devices stats`, `devices ports`, `devices ports-export`, `devices port-set --dry-run`                                         |
| Clients       | `clients list`, `clients get`, `clients find`, `clients diagnose`, `clients roams`, `clients wifi`                                                            |
| Networks      | `networks list`, `networks get`                                                                                                                               |
| WiFi          | `wifi list`, `wifi get`, `wifi neighbors`, `wifi channels`                                                                                                    |
| Firewall      | `firewall audit`, `firewall policies list/get`, `firewall policies create --dry-run`, `firewall zones list/get/refs`, `nat policies list/get`, `acl list/get` |
| DNS, hotspot  | `dns list/get`, `hotspot list/get`                                                                                                                            |
| Events, stats | `events list`, `stats site`, `stats gateway`, `stats dpi`                                                                                                     |
| Other         | `topology`, `sites list`                                                                                                                                      |

`tui`, `skill`, and `completions` run as usual. Any other command exits with code 5 and a "not available in demo mode" error before it reads config or touches the network. Each run generates the fleet fresh from the seed, so names, MACs, IPs, and IDs match from one run to the next. When `UNIFI_DEMO_FLEET` turns it on rather than the flag, a note on stderr says the data is synthetic. Timestamps follow the launch time, except the `// last-seen` markers of `devices ports-export --with-clients`, which carry a fixed `2026-03-18T15:30Z` so a seed exports the same bytes on every run.

The fleet comes with problems to diagnose: an offline access point, one with a firmware update waiting, a camera whose switch port went dark, and an unplugged second WAN. Alarms, the WAN list, events, device details, and switch ports all tell the same story, and site health flags the offline access point as a `wlan` warning. `devices ports` and `devices ports-export` (with or without `--with-clients`) show each port's VLANs, PoE, and link state in the same shape a real controller produces, and `devices port-set --dry-run` previews changes. The demo refuses writes.

```bash
unifly --demo-fleet devices list
unifly --demo-fleet alarms list
unifly --demo-fleet devices get ap-roof -o json
unifly --demo-fleet devices ports sw-core --with-clients
unifly --demo-fleet clients list --all -o json | jq length
unifly --demo-fleet --demo-seed 7 stats gateway -o json-compact
```

## Output Formats

| Format       | Flag              | Best For                     |
| ------------ | ----------------- | ---------------------------- |
| Table        | `-o table`        | Human reading (default)      |
| JSON         | `-o json`         | Scripting, agent use         |
| Compact JSON | `-o json-compact` | Compact single-line payloads |
| YAML         | `-o yaml`         | Config-style output          |
| Plain        | `-o plain`        | IDs for `xargs` pipelines    |

Compact JSON puts a whole list on one line; pipe it through `jq -c '.[]'` for one record per line. `events watch -o json-compact` prints one event per line on its own. `stats` and `api` have no table layout and print indented JSON for `-o table` and `-o plain`.

Exporters write a fixed format and ignore `-o`: `devices ports-export` writes JSONC for `port-set -F`, and `settings export` writes JSON.

```bash
# Pipe plain IDs into another command
unifly clients list -o plain | xargs -n1 unifly clients get
```

## Exit Codes

| Code | Meaning                                                                                                                                                                                                                                                                                                       |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0    | Success. `doctor` also exits 0 with a `partial` status.                                                                                                                                                                                                                                                       |
| 1    | Everything else, such as a request the controller refused (HTTP 403 included), a file that cannot be read or lacks a required field, or an undefined profile. A read whose output cannot be written also exits 1. After a create or another write that went through, that is a warning and the exit code is 0 |
| 2    | Usage: a bad flag or value, an ambiguous name, a config file or request file that does not parse, an unknown key in a request file, or a confirmation with no terminal to ask                                                                                                                                 |
| 3    | Authentication: credentials are missing or were rejected                                                                                                                                                                                                                                                      |
| 4    | Not found: no such record or site                                                                                                                                                                                                                                                                             |
| 5    | Unsupported: the profile's auth mode cannot run this command, or demo mode refuses it                                                                                                                                                                                                                         |
| 6    | Conflict: `skill --install` will not replace a file it does not recognize                                                                                                                                                                                                                                     |
| 7    | Connection failed, TLS certificate errors included                                                                                                                                                                                                                                                            |
| 8    | Timeout                                                                                                                                                                                                                                                                                                       |

Errors go to stderr, so check the exit code before you trust an empty stdout. `doctor` still prints its report on stdout when it fails.

## Confirmation Prompts

These ask first. In a script or a pipe there is no terminal to ask, so they exit 2 without `--yes` (`-y`):

- every `delete`, plus `devices remove`, `clients forget`, `admin revoke`, `hotspot purge`, `alarms archive-all`, and the `hotspot guests` writes
- `devices restart`, `upgrade`, `provision`, and `port-cycle`, and `vpn connections restart`
- `devices port-set` when it applies a file, resets a port, or makes a trunk that allows every VLAN
- `wans update`, `devices radio set`, `devices port-profiles update`, and replacing `wifi ap-groups` membership
- `system reboot` and `system poweroff`

Everything else acts at once, even where it cuts a device or a client off: a plain `devices port-set` that changes a VLAN or turns PoE off, `clients block`, `kick`, and `remove-ip`, `networks update`, `wifi update`, `settings set`, every `reorder`, and any `api` request, `DELETE` included. Use `--dry-run` where the command has it.

## Next Steps

- [TUI Dashboard](@/reference/tui.md): real-time monitoring with keybindings
- [Authentication](@/guide/authentication.md): which auth mode enables which commands
- [Configuration](@/guide/configuration.md): profiles, environment variables, precedence
- [VPN](@/guide/vpn.md), [Switch Ports](@/guide/switch-ports.md), [Site Settings](@/guide/settings.md), [Cloud & Site Manager](@/guide/cloud.md): feature deep-dives
- [Troubleshooting](@/troubleshooting.md): common errors and fixes
