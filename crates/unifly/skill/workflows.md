# Task recipes

Each recipe names the reads that settle a question and the conclusions they do
not support. Add `-p PROFILE` and `-s SITE` for the user's network. Most start
from the same files:

```bash
unifly devices list --all -o json > devices.json
unifly clients list --all -o json > clients.json
unifly networks list --all -o json > networks.json
unifly firewall zones list --all -o json > zones.json
unifly events list --within 48 --limit 2000 -o json > events.json
```

## Trace an outage

```bash
jq '.[] | select(.state != "Online") |
  {name, mac, state, last_seen, uplink_device_mac, uplink_port_idx}' devices.json
jq -r --arg mac DEVICE_MAC '.[] | select(.device_mac == $mac) |
  [.timestamp, .event_type, .message] | @tsv' events.json
jq --arg mac DEVICE_MAC '.[] | select(.uplink_device_mac == $mac) | .name' \
  devices.json
unifly devices ports UPLINK_SWITCH --with-clients -o json |
  jq '.[] | select(.index == PORT)'
```

The third query finds devices that lost their uplink with it. An offline AP lists
no clients, so look for client events near `last_seen` instead. Clients online now
show where they went, not who dropped. A switch port with `link_state` `Down` or
no PoE points at cable or power. Another fault at a different time is a separate
problem until something links them.

## Explain a client drop

```bash
unifly clients diagnose CLIENT --since 24h -o json
```

Use the MAC if the client is offline now. Read `timeline` for the drop, compare
`current` with it, and quote `conclusion`, `gaps`, and `unavailable_sources`. The
command says when the evidence does not establish a cause. Then check whether the
AP changed channel, upgraded, or lost contact at that minute (`events.json`), and
whether other clients on it dropped too. `clients wifi CLIENT -o json` gives signal,
noise, and nearby APs for a client that is connected.

## Count, rank, and compare clients

```bash
# Wireless clients per SSID
jq -r 'map(select(.client_type == "Wireless")) | group_by(.wireless.ssid)[] |
  "\(length)\t\(.[0].wireless.ssid)"' clients.json

# Wireless clients per AP, by name
jq -r --slurpfile d devices.json '($d[0] | map({(.mac): .name}) | add) as $ap |
  map(select(.client_type == "Wireless")) | group_by(.uplink_device_mac)[] |
  "\(length)\t\($ap[.[0].uplink_device_mac // ""] // "unknown")"' clients.json

# Weak clients on 2.4 GHz
jq -r '.[] | select(.wireless.frequency_ghz == 2.4) |
  select(.wireless.signal_dbm != null and .wireless.signal_dbm < -67) |
  [.name // .hostname // .mac, .wireless.ssid, .wireless.signal_dbm] | @tsv' \
  clients.json

# Top talkers, in Mbps
jq -r 'map(select(.bandwidth)) |
  sort_by(-(.bandwidth.tx_bytes_per_sec + .bandwidth.rx_bytes_per_sec))[:5][] |
  [.name // .hostname // .mac,
   (.bandwidth.tx_bytes_per_sec + .bandwidth.rx_bytes_per_sec) * 8 / 1e6] | @tsv' \
  clients.json
```

Client rates include local traffic, so compare them with
`stats gateway --interval 5m` before blaming a host for a slow WAN. Nothing reports which bands a client's
radio supports: a 2.4 GHz-only sensor looks the same as a laptop that chose badly.
Check `os_name`, `device_class`, and whether the SSID broadcasts 5 GHz.

## Prove isolation between networks

```bash
# Which zone each network is in
jq -r --slurpfile z zones.json '($z[0] | map({(.id): .name}) | add) as $zone |
  .[] | [.name, .vlan_id, .subnet, $zone[.firewall_zone_id // ""] // "none",
  .isolation_enabled] | @tsv' networks.json

# Both directions between the two zones, in evaluation order
unifly firewall audit --source-zone IoT --destination-zone Internal -o json
unifly firewall audit --source-zone Internal --destination-zone IoT -o json
unifly acl list --all -o json
```

Check four things. Every network the user calls "main" or "IoT" may sit in a
different zone, so cover each pair. The first enabled policy that matches wins, so
read filters, `connection_states`, and `ip_version`, not just names. Networks in one
zone are not separated by zone policies; look at `isolation_enabled` and ACL rules.
Allows in the other direction matter too. Then say what configuration cannot prove:
a device on the wrong VLAN, and whether packets are really dropped. If the policy
logs, look for blocked attempts with `events list --include-firewall`.

## Find what the internet can reach

```bash
unifly nat policies list --all -o json > nat.json
unifly firewall audit --source-zone External -o json
jq -r --slurpfile c clients.json '($c[0] | map(select(.ip) |
  {(.ip): (.name // .hostname // .mac)}) | add) as $host | .[] |
  select(.nat_type == "Destination") | [.enabled, .name, .protocol, .dst_port,
  .translated_address, .translated_port,
  $host[.translated_address // ""] // "not connected"] | @tsv' nat.json
```

An enabled forward needs a firewall policy that admits it, so report both halves.
Add `vpn servers --all -o json` and `vpn remote-access list --all -o json`
for VPN endpoints, and check inbound IPv6 for clients with public addresses. State
what these reads do not cover: UPnP mappings, forwards the NAT list lacks, and
tunnels that a host opens itself.

## Plan a switch port change

```bash
unifly devices ports SWITCH --with-clients -o json | jq '.[] | select(.index == 12)'
unifly devices port-set SWITCH 12 --mode trunk --native-vlan Mgmt \
  --tagged-vlans Studio,IoT --poe auto --name ap-new --dry-run -o json
```

Show the user `before` and `after`, what is connected now, and whether `uplink` is
true. Keep `before`: it is the way back, since `--reset` restores controller
defaults rather than the earlier settings. Apply by dropping `--dry-run`, then read
the port again. For several ports, edit an export instead:

```bash
unifly devices ports-export SWITCH --all > ports.jsonc
unifly devices port-set SWITCH -F ports.jsonc --dry-run -o json
```

## Plan a firewall policy

1. Find the zones. Match a client to its network by `network_name`, because its
   `network_id` is a Session ID, then follow `firewall_zone_id` to the zone.
2. Look for a policy that already covers it:
   `firewall audit --source-zone A --destination-zone B`. Read the filters and the
   order.
3. Write the payload. Zones take a name or a UUID:

   ```json
   {
     "name": "Block guest TCP and UDP to the NAS",
     "action": "Block",
     "source_zone": "Hotspot",
     "dest_zone": "Internal",
     "logging_enabled": true,
     "ip_version": "IPV4",
     "protocol": "tcp_udp",
     "destination_filter": { "type": "ip_address", "addresses": ["10.0.20.5"] }
   }
   ```

4. Preview with `firewall policies create -F policy.json --dry-run -o json`. A
   create shows `before` as `null`. Then apply the same command without
   `--dry-run`, and read the policy back with `firewall policies get ID`. The
   audit table shows neither protocol nor schedule.

`tcp_udp` leaves ping and other protocols alone. Leave `protocol` out to block
those too. An address filter covers only that address. If the host also has IPv6
or could get a new lease, filter by network or reserve its IP first.

## Reorder firewall policies

```bash
unifly firewall policies reorder --source-zone A --dest-zone B \
  --get -o json > order-before.json
unifly firewall policies reorder --source-zone A --dest-zone B \
  --set 'ID1,ID2,ID3'
```

`order-before.json` holds `beforeSystemDefined` and `afterSystemDefined`. `--set`
replaces the whole before-system list, or the after-system list with
`--after-system`, so name every policy that belongs there. An ID taken from the
other list moves across the system rules. Keep the file: undoing the change means
one `--set` per list. An empty list cannot be written; move its policies into the
other list instead.

## Create a record from a template

```bash
unifly skill examples network-iot-vlan.json > network.json
jq empty network.json
unifly networks list --all -o json | jq -r '.[] | [.name, .vlan_id, .subnet] | @tsv'
NETWORK_ID=$(unifly networks create -F network.json -o json | jq -er .id)
unifly networks get "$NETWORK_ID" -o json
```

Replace every placeholder and check for a clash of name, VLAN, or subnet first. If
the capture fails after the controller accepted the create, list before retrying.
JSONC templates have comments that `jq` rejects.

## Write a monitor

A check that fails must never look healthy. Fail the pipeline when unifly fails,
reject an empty answer, and send mail only when the state changes:

```bash
#!/usr/bin/env bash
set -uo pipefail
state=${XDG_STATE_HOME:-$HOME/.local/state}/unifly-ap-watch
mkdir -p "$(dirname "$state")"
if down=$(unifly -p home devices list --all -o json | jq -rn '
    input | map(select(.device_type == "AccessPoint"))
    | if length == 0 then error("no access points returned") else . end
    | map(select(.state != "Online" and .state != "Updating"))
    | map("\(.name // .mac) is \(.state)") | sort | .[]'); then
  now=${down:-all access points online}
else
  now="CHECK FAILED: access point status is unknown"
fi
if [ "$now" != "$(cat "$state" 2>/dev/null)" ]; then
  printf '%s\n' "$now" | mail -s "UniFi access points" me@example.com &&
    printf '%s\n' "$now" > "$state"
fi
```

Under cron, give the full path to `unifly` and confirm that the profile's
credentials work without a desktop keyring: run it once from cron, not from your
shell. To react to events as they happen, use `events watch --types Device -o json`
with a password-based profile.

## Delete safely

Run `networks refs`, `firewall zones refs`, or `traffic-lists refs` first. A failed
reference check leaves the answer unknown. Record the full JSON of what you delete.
For backups, confirm the new one appears in `system backup list` and downloads before
removing old ones.
