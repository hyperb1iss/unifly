+++
title = "Quick Start"
description = "Set up your first controller profile and run your first commands"
weight = 2
+++

## Try unifly Offline

Once you've [installed unifly](@/guide/installation.md), try the demo network. You don't need a controller, a profile, or credentials.

```bash
unifly --demo-fleet devices list
unifly --demo-fleet devices get ap-dock
```

Look for `ap-dock` in the first table. The second command shows details for that offline access point. To explore the same network in the dashboard, run `unifly tui --demo-fleet`. Press `q` to quit.

Keep `--demo-fleet` on every command you want to run offline. The shorter `--demo` is something else: it opens the dashboard on **your real network** and [hides private details](@/guide/configuration.md#redact-a-recording).

## Interactive Setup

Choose one setup path. A profile saves your connection settings under a name you choose, such as `home`.

### Direct Connection

On UniFi OS, open UniFi Network on the console and go to **Settings > Control Plane > Integrations**. Some versions put **Integrations** directly in the sidebar. Select **Create New API Key** and copy the key right away, because UniFi shows it only once. The key has the same permissions as the admin who creates it.

For guided setup, run `unifly tui` before creating a profile. The dashboard opens a wizard that asks for the auth method, address, and key, then tests the connection and lets you pick a site. UniFi consoles ship with a self-signed certificate, so if the test stops on the certificate, press `t` to turn verification off for this profile and retry. Press `F1` for help at any step. After saving, skip to [First Commands](#first-commands).

If you prefer to stay in the CLI, run the local wizard instead.

```bash
unifly config init
```

1. Name the profile. Enter the controller IP or hostname, or paste the local UniFi Network page URL. Both wizards add `https://` to a bare address.
2. Keep certificate verification on if the controller has a trusted certificate. Answering yes to the self-signed certificate prompt skips verification. For a private CA, see [TLS setup](@/troubleshooting.md#tls-certificates).
3. Choose **API Key** on UniFi OS and paste the key at the prompt. Keep the default OS keyring storage if available. If you don't have a key, use **Username/Password**. Choose **Hybrid** if you need both API key access and live events.
4. If you have one site, press Enter for `default`. For another site, enter its internal reference, which is the part after `/network/` in the UniFi Network page URL. Make this your default profile if you want to use it without specifying its name.

### Site Manager

Sign in to [unifi.ui.com](https://unifi.ui.com), open **Settings > API Keys**, and create a **Site Manager API key**. A local controller key won't work here.

```bash
unifly config cloud-setup
```

The wizard checks the key and lets you choose a console and site. Save the profile as your default or use its name with `-p`. See [Cloud & Site Manager](@/guide/cloud.md) for fleet queries and access limits.

## First Commands

Run a connection check, then look for a device you recognize. All three commands are read-only.

```bash
unifly doctor
unifly devices list
unifly clients list
```

A result of `partial` means the site answered through at least one API. Read the failed check to see what needs attention. A result of `failed` means unifly could not reach the selected site with this profile. See [Troubleshooting](@/troubleshooting.md).

For a profile you didn't make the default, use `unifly -p home devices list` with your profile name in place of `home`. If the devices look unfamiliar, run `unifly config show` and check the saved controller and site before making changes.

Device and client lists show up to 25 rows by default. Use `--all` for every row or `--limit 100` for a larger page.

| To see             | Run                    | Access                                               |
| ------------------ | ---------------------- | ---------------------------------------------------- |
| Networks and VLANs | `unifly networks list` | API Key, Hybrid, or Cloud                            |
| Recent events      | `unifly events list`   | API Key on UniFi OS, Username/Password, or Hybrid    |
| Live events        | `unifly events watch`  | Username/Password or Hybrid. Press `Ctrl+C` to stop. |

If a command fails, check [Troubleshooting](@/troubleshooting.md) and [Authentication](@/guide/authentication.md).

## Output Formats

Choose the output format you need for a device list.

```bash
unifly devices list                  # Default table (human-readable)
unifly devices list -o json          # Full JSON (for scripting)
unifly devices list -o json-compact  # Single-line JSON (pipe-friendly)
unifly devices list -o yaml          # YAML
unifly devices list -o plain         # IDs only, one per line (for xargs)
```

{% <tip> %}
Use `-o json` for automation and `-o plain | xargs` for batch operations:

```bash
unifly clients list --all -o plain | xargs -n1 unifly clients get
```

{% </tip> %}

For examples that create or change a network, see the [CLI reference](@/reference/cli.md#networks).

## Launch the TUI

To watch and manage the network in one place, launch the terminal dashboard:

```bash
unifly tui                   # Default profile
unifly tui -p office         # Specific profile
```

{% <mermaid> %}
graph LR
1["1 Dashboard<br/><i>What needs attention</i>"] --> 2["2 Devices<br/><i>Hardware status</i>"]
2 --> 3["3 Clients<br/><i>Connected users</i>"]
3 --> 4["4 Networks<br/><i>VLANs & DHCP</i>"]
4 --> 5["5 Firewall<br/><i>Policies & zones</i>"]
5 --> 6["6 Topology<br/><i>Network map</i>"]
6 --> 7["7 Events<br/><i>Live feed</i>"]
7 --> 8["8 Stats<br/><i>Historical data</i>"]
8 --> 9["9 WiFi<br/><i>RF health & roaming</i>"]
{% </mermaid> %}

Press a number from `1` to `9` or tap a tab to switch screens. Press `,` for Settings, `F1` for help, or `q` to quit when you're outside a form.

## Multiple Controllers

Add more profiles for different controllers:

```bash
unifly config init                    # Add another profile
unifly config profiles                # List all profiles
unifly config use office              # Switch default profile
unifly -p home devices list           # One-off override
```

## Next Steps

- [Configuration](@/guide/configuration.md): all config options, environment variables, and profiles
- [Authentication](@/guide/authentication.md): API key vs password vs hybrid
- [CLI Commands](@/reference/cli.md): full command reference
- [TUI Dashboard](@/reference/tui.md): screen-by-screen guide with all keybindings
- [AI Agent Skill](@/guide/agents.md): let your coding agent manage your network
