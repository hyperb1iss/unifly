+++
title = "Site Settings"
description = "Read and write every site-level settings section from the terminal"
weight = 8
+++

The `unifly settings` command reads and writes site-level settings: the same sections the controller web UI scatters across its Settings screens (management, DPI, IPS, guest access, radio AI, and the rest). Every subcommand talks to the Session API, so an API key on UniFi OS or session credentials is required.

```bash
unifly settings list                 # Summary of every settings section
unifly settings get <KEY>            # One section in full
unifly settings set <KEY> <FIELD> <VALUE>
unifly settings set <KEY> --data '{"field": "value"}'
unifly settings export               # JSON dump of every section, secrets left out
```

## Discovering Sections

`settings list` shows a summary table of all sections with their key, field count, enabled status, and notable values. Keys are the controller's internal section names: `mgmt`, `dpi`, `ips`, `usg`, `radio_ai`, `guest_access`, and so on.

```bash
unifly settings list
unifly settings get dpi
unifly settings get ips -o json
```

{% <tip> %}
The CLI treats `utm_token`, `sdns_stamp` and all fields prefixed with `x_` as credentials. The table from `settings get` shows them as `***`; `settings list`, JSON, and YAML leave them out. Add `--with-secrets` when you need the real values.
{% </tip> %}

## Security, mDNS and telemetry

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

## Writing a Field

`set` fetches the current section, changes the one field you named, and sends the full section back. It does not ask for confirmation, but it refuses the `***` that tables print in place of a secret. Values are parsed as `true`, `false`, or `null`, then as numbers, and anything else is a string.

```bash
unifly settings set dpi enabled true
unifly settings set mgmt advanced_feature_enabled false
```

For multiple fields at once, `--data` merges a JSON object into the section instead of a single field/value pair (the two forms are mutually exclusive):

```bash
unifly settings set usg --data '{"mss_clamp": "auto", "broadcast_ping": false}'
```

The merge covers top-level fields only. A nested object or an array in `--data` replaces the current one whole, so start from the `settings get <KEY> -o json` output when you edit one. `--data` also accepts that output as is: unifly drops the `_id`, `site_id`, and `key` fields before sending.

{% <warning> %}
Settings sections control site-wide behavior such as IPS modes, management access, and guest portals. A wrong value can lock you out of a surface or disrupt clients. Read the section with `get` first, and prefer patching single fields over replaying large `--data` blobs.
{% </warning> %}

## Exporting Everything

`settings export` dumps every section as JSON, regardless of the `--output` flag. The default export strips those credentials at every depth and reports how many it removed. Inspect the remaining fields before sharing an export.

```bash
# Snapshot for change tracking
unifly settings export > settings-$(date +%F).json

# One-off inspection
unifly settings export | jq '.[] | select(.key == "ips")'

# Full dump including credentials: treat as secret material
unifly settings export --with-secrets > settings-full.json
```

Leaving the fields out, rather than masking them, keeps edited exports safe to apply. When `set` writes a section back, it carries over any credential your JSON left out of an object, at any depth.

Arrays are all or nothing, because their entries have no identity to match on. If you send an array that holds credentials and your version includes any of them, unifly treats your array as authoritative, so rotating, clearing, reordering, and removing entries all work as written. If your version includes none, which is what a stripped export looks like, `set` refuses and names the credentials it would erase. Export that section with `--with-secrets` to edit such an array, or pass `--allow-secret-removal` when dropping them is the point.

## Relationship to Other Commands

Some commands are curated fronts over the same settings machinery: `dpi status`, `enable`, and `disable` read and toggle the `dpi` section, and [`vpn settings`](@/guide/vpn.md#magic-site-to-site-and-settings) manages the VPN-related sections with friendlier names. `settings` is the general-purpose surface for everything else.

## Next Steps

- [CLI Commands](@/reference/cli.md): the condensed settings command list
- [Authentication](@/guide/authentication.md): session gating explained
- [VPN](@/guide/vpn.md): the VPN-specific settings front-end
