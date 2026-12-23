+++
title = "Cloud & Site Manager"
description = "Fleet queries and connector-routed control through Ubiquiti's cloud"
weight = 5
+++

Use [Site Manager](https://unifi.ui.com) to reach UniFi consoles from outside their local networks. **Fleet queries** show the consoles your key can see. The **cloud connector** sends Integration API commands to one console and site.

{% <mermaid> %}
graph LR
UNIFLY["unifly"] --> FLEET["Fleet API<br/><i>api.ui.com/v1</i>"]
UNIFLY --> CONN["Cloud Connector<br/><i>/v1/connector/consoles/{host_id}</i>"]
FLEET --> ALL["All consoles:<br/>hosts, sites, devices, ISP, SD-WAN"]
CONN --> ONE["One console:<br/>Integration API commands"]

    style FLEET fill:#80ffea,color:#0a0a0f
    style CONN fill:#ff6ac1,color:#0a0a0f

{% </mermaid> %}

## Setup

You need a console running firmware 5.0.3 or newer and a Site Manager API key. To create the key, sign in to [unifi.ui.com](https://unifi.ui.com), open **Settings > API Keys**, and select **Create New API Key**. Copy it right away, because it is shown only once. A key from a personal account reaches the consoles you own. An organization key reaches every console in the organization.

If you normally set `UNIFI_URL` or `UNIFI_API_KEY` for a local controller, open a shell without those overrides first. Then run the wizard.

```bash
unifly config cloud-setup
```

1. Paste the Site Manager key at the hidden prompt and choose the OS keyring. The wizard also offers plaintext storage. If `UNIFI_API_KEY` is already set, you can use it without storing the key itself.
2. Pick a console and site. The wizard selects a single result automatically. If the connector returns no sites, check that the console is online and your key has Network access. The wizard leaves your profiles unchanged.
3. Choose a profile name and decide whether to make it the default. The examples below use `cloud`. Substitute your profile name if you chose another.

A saved profile with the key in the OS keyring looks like this.

```toml
[profiles.cloud]
auth_mode = "cloud"
host_id = "ABC123..."       # The chosen console
site = "default"
```

The default endpoint is `https://api.ui.com`. Cloud profiles use system TLS verification even if you set `insecure` or `ca_cert` for local consoles.

## Verify the connection

Use these read-only checks before changing anything.

1. Run `unifly -p cloud cloud whoami`. Check the key expiry and look for `network` under `connector`. Review account identifiers before sharing JSON output.
2. Run `unifly -p cloud cloud hosts`. Find your console and verify its ID and status. A working fleet key alone does not prove the console is reachable.
3. Run `unifly -p cloud doctor`. Confirm the site and look for a successful **Cloud connector** check. See [Troubleshooting](@/troubleshooting.md) if the check fails.
4. Run `unifly -p cloud devices list`, then `unifly -p cloud tui` and press `2` for Devices. Check that you recognize the same devices in both views. The dashboard polls the connector. Live events require a direct session.

## Fleet Queries

Fleet queries need only a Site Manager key. Select a cloud profile or supply the key through `UNIFI_API_KEY`. Fleet commands leave saved local controller keys on your machine.

```bash
unifly -p cloud cloud hosts                      # Consoles the key can see
unifly -p cloud cloud hosts get <ID>             # One console in detail
unifly -p cloud cloud sites                      # Sites across the whole fleet
unifly -p cloud cloud devices                    # Devices across every console
unifly -p cloud cloud devices --host <ID>        # Scope to one console (repeatable)
unifly -p cloud cloud isp                        # ISP metrics
unifly -p cloud cloud isp --type 1h              # Hourly metrics
unifly -p cloud cloud isp query --sites site-a,site-b
unifly -p cloud cloud sdwan                      # SD-WAN configs
unifly -p cloud cloud sdwan get <ID>
unifly -p cloud cloud sdwan status <ID>
```

## Connector-Routed Commands

With `auth_mode = "cloud"`, regular Integration commands use the console identified by `host_id`.

```bash
unifly -p cloud networks list
unifly -p cloud firewall policies list
unifly -p cloud wifi list
```

### How `host_id` Resolves

Unifly checks `--host-id` or `UNIFI_HOST_ID` first, then the variable named by `host_id_env`, then the saved `host_id`. If none is set, unifly asks the fleet API.

- If the key sees **one console**, unifly uses it.
- If the key sees several consoles and you **own exactly one**, unifly uses the one you own.
- Otherwise, select a console with `--host-id` or save it with `unifly -p cloud config set host_id <ID>`.

### Switching Sites

The `cloud switch` command changes the saved site in the selected profile. Use a site name, internal reference or UUID. If two sites have the same display name, use the internal reference or UUID.

```bash
unifly -p cloud cloud switch "Branch Office"
```

## What Stays Session-Only

unifly sends only Integration API requests through the connector. Use a direct profile for these features.

- `events list` / `events watch` and the TUI's live event stream
- `stats` (historical reports), alarms, and DPI status/control
- Wi-Fi observability: `wifi neighbors`, `wifi channels`, `clients roams`, and `clients wifi`
- DHCP reservations, guest authorization by client, and forgetting a client
- Device firmware upgrades, provisioning, and speed tests (`restart`, `adopt`, `remove`, and `port-cycle` go through the connector)
- Flashing a device's LED, and blocking or kicking a client: unifly tries them through the connector, but Network 11 documents neither there
- Switch port configuration, firewall groups, NAT, site settings, and the Session-backed VPN surface
- Admin management and backups

For those, use a direct profile (`integration`, `session`, or `hybrid`) when you're on a network that can reach the controller. Profiles switch per-command with `-p`, so a cloud profile and a direct profile for the same console coexist cleanly.

## Next Steps

- [Authentication](@/guide/authentication.md): how cloud mode fits next to the other three modes
- [CLI Commands](@/reference/cli.md): the condensed cloud command list
- [Troubleshooting](@/troubleshooting.md): host_id ambiguity and permission-scoped keys
