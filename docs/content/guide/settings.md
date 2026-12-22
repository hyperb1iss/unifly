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
Fields prefixed with `x_` hold credentials and internal secrets. The table from `settings get` shows them as `***`; `settings list`, JSON, and YAML leave them out. Add `--with-secrets` when you need the real values.
{% </tip> %}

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

`settings export` dumps every section as JSON, regardless of the `--output` flag. Credential fields (`x_`-prefixed, at any depth) are left out by default, and a note on stderr says how many were removed. The filter goes by that prefix, so read an export through once before you commit it anywhere shared: a sensitive value in a field without the prefix stays in.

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
