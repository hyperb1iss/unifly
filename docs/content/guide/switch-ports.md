+++
title = "Switch Ports"
description = "Preview, apply and verify switch port settings with flags or JSONC files"
weight = 7
+++

Try a change on the demo switch first. The preview shows the workstation on port 1 and how moving it to the IoT network would change its native VLAN.

```bash
unifly --demo-fleet devices port-set sw-core 1 --native-vlan IoT --dry-run
```

For your own switch, replace `<SWITCH>` with its name, ID, IP or MAC. Port numbers start at 1. Export the current overrides, edit `ports.jsonc` and check the preview before applying.

```bash
unifly devices ports-export <SWITCH> > ports.jsonc
# Edit ports.jsonc
unifly devices port-set <SWITCH> -F ports.jsonc --dry-run
unifly devices port-set <SWITCH> -F ports.jsonc
```

## Preview Changes

Add `--dry-run` to any `port-set` command, including `--reset`. The preview lists only ports that would change. Each row shows the current and proposed settings alongside clients and downstream devices the controller sees on that port. A reset removes the override. The controller supplies the defaults after the reset.

Check any port marked **UPLINK** before applying. A VLAN change there can cut off access to the switch. The controller may omit uplink or client information, so an empty connection list does not prove a port is unused.

Add `-o json` for an array of changes with `before`, `after`, `uplink` and `connections`. A reset has `"after": null`. An unchanged request returns `[]`.

File updates, resets and inline trunks that allow all VLANs show a preview and ask for confirmation unless you pass `-y`. After writing, unifly reads the switch configuration again to verify each changed port. If verification fails, check `unifly devices ports <SWITCH>` before retrying. The controller may already have saved the change.

## Reading Ports

```bash
unifly devices ports <SWITCH>                   # Table of ports and overrides
unifly devices ports <SWITCH> --with-clients    # Annotate with what's plugged in
unifly devices ports <SWITCH> -o json           # Full structured output
```

`--with-clients` adds a connections column counting the end-user clients and adopted devices (APs, downstream switches) observed on each port. JSON output carries a `connections` array with `kind`, `mac`, `name`, and, for clients, `ip` and `vlan_id`.

## Quick Single-Port Changes

For a single port, pass the port number and flags directly.

```bash
unifly devices port-set <SWITCH> 9 --mode access --native-vlan IoT
unifly devices port-set <SWITCH> 1 --mode trunk --tagged-vlans "Infra,IoT,Cameras"
unifly devices port-set <SWITCH> 5 --name "camera-ne" --poe auto
unifly devices port-set <SWITCH> 3 --speed 2500
unifly devices port-set <SWITCH> 7 --reset      # Back to controller defaults
```

- `--native-vlan` and `--tagged-vlans` accept network **names** or IDs. Names are resolved against the controller's network list, and an ambiguous name errors out rather than picking one.
- `--mode trunk` without `--tagged-vlans` trunks **all** VLANs. Pass an explicit list to restrict the trunk.
- `--poe` accepts `off`, `auto`, `pasv24`, and `passthrough`. Use `auto` to negotiate power.
- `--speed auto` re-enables auto-negotiation. The numeric values pin a link speed.
- `--reset` removes the port's override entirely, returning it to controller defaults. It prompts for confirmation unless `-y` is passed.

## The JSONC Payload

Each file describes ports on one switch. You can include comments and trailing commas.

```jsonc
{
  "ports": [
    // Trunk uplink carrying all VLANs
    {
      "index": 1,
      "name": "uplink",
      "mode": "trunk",
      "native_vlan": "Infra",
      "tagged_all": true,
      "poe": "off",
    },

    // Access port pinned to one VLAN
    {
      "index": 9,
      "name": "mac-mini",
      "mode": "access",
      "native_vlan": "Personal",
      "poe": "auto",
    },

    // Clear a stale override
    { "index": 7, "reset": true },
  ],
}
```

Unknown fields, duplicate indices and ports missing from the physical port table stop the entire batch before any write. A file that makes no changes also skips the write.

### How File Edits Work

Each entry changes only the fields you supply. Unlisted ports keep their overrides. Use a network name or session ID for `native_vlan` and each item in `tagged_vlans`. The longer names `native_network_id` and `tagged_network_ids` work too.

| JSONC entry                                       | Result                                                    |
| ------------------------------------------------- | --------------------------------------------------------- |
| `{"index": 1, "mode": "trunk", "name": "studio"}` | Rename an existing trunk and keep its tagged VLANs.       |
| `{"index": 1, "tagged_vlans": ["Studio", "IoT"]}` | Allow only these tagged networks.                         |
| `{"index": 1, "tagged_vlans": []}`                | Keep only the native network.                             |
| `{"index": 1, "tagged_all": true}`                | Allow all tagged VLANs.                                   |
| `{"index": 1, "reset": true}`                     | Remove the override and ignore other fields in the entry. |

When creating a trunk in a file, specify a list or set `"tagged_all": true`. On a restricted trunk, omitting the list preserves the restriction even with `"tagged_all": false`. To restrict a trunk that currently carries all VLANs, supply a list.

## Export and Drift Detection

`ports-export` emits the device's current configuration in exactly the shape `port-set -F` accepts:

```bash
unifly devices ports-export <SWITCH> > ports.jsonc         # Only ports with overrides
unifly devices ports-export <SWITCH> --all > ports.jsonc   # Every port
unifly devices ports-export <SWITCH> --with-clients > ports.jsonc
```

The round-trip is non-destructive: export, then re-apply the same file, and the device configuration is unchanged.

With `--with-clients`, the export prepends a comment line above each port recording what was observed on it:

```jsonc
// last-seen 2026-08-05T17:20Z: aa:bb:cc:dd:ee:01 (Living Room AP, device)
{
  "index": 3,
  "name": "ap-living-room",
  ...
}
```

Commit the export to git and re-export on a schedule to catch moved cables, swapped APs, or surprise devices. Every export stamps a fresh timestamp into each `// last-seen` marker, so strip the timestamps before diffing to see only real occupant changes:

```bash
mkdir -p ports
unifly devices ports-export <SWITCH> --all --with-clients \
  | sed -E 's|// last-seen [^ ]+ |// occupant: |' > ports/<SWITCH>.jsonc
git diff ports/<SWITCH>.jsonc
```

{% <tip> %}
If you script against the export, match on the `// last-seen ` prefix, which always ends in a single space.
{% </tip> %}

## Authentication

Port configuration lives on Session API routes. The Integration API does not expose port VLAN settings. On UniFi OS consoles an Integration API key satisfies these routes, so no username or password is needed. Classic standalone controllers require `auth_mode = "session"` or `"hybrid"`.

## Next Steps

- [CLI Commands](@/reference/cli.md): the condensed switch-port command list
- [Networks](@/reference/cli.md#networks): the VLANs your port profiles reference
- [Troubleshooting](@/troubleshooting.md): auth-mode errors and fixes
