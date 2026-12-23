+++
title = "VPN"
description = "Site-to-site tunnels, remote access, WireGuard peers, and VPN settings from the CLI"
weight = 6
+++

Unifly manages the full UniFi VPN surface: site-to-site tunnels, remote-access servers, WireGuard peers, client VPN profiles, live connections, and the site-level VPN feature toggles. The read-only inventory rides the Integration API; everything else is Session-backed, so an API key on UniFi OS covers the whole surface.

{% <mermaid> %}
graph LR
subgraph "Integration API"
SRV["vpn servers"]
TUN["vpn tunnels"]
end

    subgraph "Session API"
        S2S["vpn site-to-site"]
        RA["vpn remote-access"]
        CL["vpn clients"]
        SET["vpn settings"]
    end

    subgraph "Session v2 API"
        CONN["vpn connections"]
        PEERS["vpn peers"]
        MAGIC["vpn magic-site-to-site"]
    end

    style SRV fill:#80ffea,color:#0a0a0f
    style TUN fill:#80ffea,color:#0a0a0f
    style S2S fill:#50fa7b,color:#0a0a0f
    style RA fill:#50fa7b,color:#0a0a0f

{% </mermaid> %}

## Inventory and Health

Start with the read-only views to see what exists:

```bash
unifly vpn servers list               # VPN servers (Integration API)
unifly vpn servers get <ID>
unifly vpn tunnels list               # Site-to-site tunnel inventory (Integration API)
unifly vpn tunnels get <ID>
unifly vpn status                     # Live IPsec tunnel status (security associations)
unifly vpn health                     # VPN subsystem health
```

## Site-to-Site Tunnels

Site-to-site records are payload-driven: `create` and `update` take a JSON file via `--from-file` / `-F` rather than a wall of flags. An update file always needs `name` and `vpn_type`, even when they do not change.

```bash
unifly vpn site-to-site list
unifly vpn site-to-site get <ID>
unifly vpn site-to-site create -F ipsec.json
unifly vpn site-to-site update <ID> -F ipsec.json
unifly vpn site-to-site delete <ID>
```

A minimal IPsec payload names the peer, the pre-shared key, and the remote subnets:

```json
{
  "name": "Branch Office Tunnel",
  "vpn_type": "ipsec-vpn",
  "enabled": true,
  "x_ipsec_pre_shared_key": "REPLACE_ME",
  "ipsec_peer_ip": "203.0.113.42",
  "ipsec_key_exchange": "ikev2",
  "remote_vpn_subnets": ["10.20.0.0/24"]
}
```

The [examples/](https://github.com/hyperb1iss/unifly/tree/main/crates/unifly/skill/examples) directory in the repository has complete templates with the full cipher configuration. You can also print one from the installed binary:

```bash
unifly skill examples vpn-site-to-site-ipsec.json > ipsec.json
```

{% <warning title="Check the ID First"> %}
Deletes and `connections restart` ask before they run. unifly refuses to update or delete an ID that belongs to a LAN or to another kind of VPN, but with `--yes` it goes ahead on any record of the right kind. Read the record with `get` first.
{% </warning> %}

## Remote Access

Remote-access servers, such as WireGuard and OpenVPN, are created and updated from JSON files too, and OpenVPN has two helpers. Teleport is a toggle, covered under [settings](#magic-site-to-site-and-settings).

```bash
unifly vpn remote-access list
unifly vpn remote-access get <ID>
unifly vpn remote-access create -F wireguard.json
unifly vpn remote-access update <ID> -F wireguard.json
unifly vpn remote-access delete <ID>

unifly vpn remote-access suggest-port              # Free ports for a new OpenVPN server
unifly vpn remote-access download-config <ID>      # Export an .ovpn client config
```

`download-config` writes `<ID>.ovpn` in the current directory by default; `--path` takes a file name or an existing directory.

## WireGuard Peers

Peers hang off a remote-access server, so every mutation takes the parent server ID first:

```bash
unifly vpn peers list                        # All peers, every server
unifly vpn peers list <SERVER_ID>            # Scoped to one server
unifly vpn peers get <SERVER_ID> <ID>
unifly vpn peers create <SERVER_ID> -F peer.json
unifly vpn peers update <SERVER_ID> <ID> -F peer.json
unifly vpn peers delete <SERVER_ID> <ID>
unifly vpn peers subnets                     # Subnets already consumed by peers
```

A peer payload is small: a name, the client's public key, and its tunnel address.

```json
{
  "name": "Bliss Laptop",
  "interface_ip": "10.255.0.2",
  "public_key": "REPLACE_WITH_CLIENT_PUBLIC_KEY",
  "allowed_ips": ["10.255.0.2/32"]
}
```

Run `peers subnets` before assigning addresses to avoid colliding with an existing peer.

An update file always needs `name`, `interface_ip`, and `public_key`, even when they do not change. Leave `preshared_key` out to keep the one in use, or set it to an empty string to remove it.

## Client VPNs and Connections

Client VPN profiles make the gateway dial out to another provider. Live connections are a separate, restartable inventory:

```bash
unifly vpn clients list                      # Configured client VPN profiles
unifly vpn clients get <ID>
unifly vpn clients create -F client.json
unifly vpn clients update <ID> -F client.json
unifly vpn clients delete <ID>

unifly vpn connections list                  # Active VPN client connections
unifly vpn connections get <ID>
unifly vpn connections restart <ID>          # Bounce one connection
```

## Magic Site-to-Site and Settings

Magic site-to-site (Ubiquiti's auto-configured mesh between consoles) is read-only; site-level VPN toggles are read-write:

```bash
unifly vpn magic-site-to-site list
unifly vpn magic-site-to-site get <ID>

unifly vpn settings list
unifly vpn settings get teleport
unifly vpn settings set teleport --enabled true
unifly vpn settings patch peer-to-peer -F payload.json
```

The setting keys are `teleport`, `magic-site-to-site-vpn`, `openvpn`, and `peer-to-peer`.

`settings patch` accepts a raw setting body or the shape `settings get -o json` prints (`{"key": ..., "enabled": ..., "fields": {...}}`), so you can edit that output and send it back. From the second shape it sends only what is inside `fields`, so change `enabled` there. Delete any field that reads `***REDACTED***` first, or the update is refused. The controller keeps the secret you left out.

{% <warning title="Secrets Are Redacted"> %}
WireGuard private keys, IPsec pre-shared keys, and similar sensitive material are redacted in both `get` and `create` output. When you build an update from a `get`, delete each field that reads `***REDACTED***` to keep the secret in use, or replace it with a new one. A payload that still holds a placeholder is refused, and the error names the field. `enabled` works the same way: leave it out and the VPN stays on or off as it was. A key does not carry over to a new `vpn_type`, nor a peer's private key to a new `public_key`.
{% </warning> %}

## Authentication

`vpn servers` and `vpn tunnels` need the Integration API (an API key). Every other subcommand is Session-backed: an API key works on UniFi OS consoles, while classic standalone controllers need `auth_mode = "session"` or `"hybrid"` with credentials. Cloud-connector profiles cannot reach the Session-backed VPN surface.

## Next Steps

- [CLI Commands](@/reference/cli.md): the condensed VPN command list with gotchas
- [Authentication](@/guide/authentication.md): which auth mode enables which commands
- [Site Settings](@/guide/settings.md): the general settings machinery behind `vpn settings`
