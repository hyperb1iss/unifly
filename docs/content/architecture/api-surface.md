+++
title = "API Surface"
description = "Integration API, Session API, and Site Manager endpoints"
weight = 3
+++

unifly speaks three APIs: the Integration API and the Session API on the controller itself, and the Site Manager API in Ubiquiti's cloud. Each has its own authentication and covers different ground.

## Integration API

Ubiquiti's documented REST API for the Network application. The client follows the [Network 11.1.61 specification](https://developer.ui.com/network/v11.1.61/openapi.json).

| Aspect       | Details                                                                                            |
| ------------ | -------------------------------------------------------------------------------------------------- |
| **Auth**     | API key via `X-API-KEY` header                                                                     |
| **Base URL** | `https://<controller>/proxy/network/integration/v1/` (UniFi OS) or `/integration/v1/` (standalone) |
| **Format**   | JSON, paged with `offset` and `limit`                                                              |
| **IDs**      | UUIDs                                                                                              |

### Covered Resources

| Access              | Resources                                                                                                                                                                                                   |
| ------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Read and write**  | Networks, WiFi broadcasts, firewall policies and zones, ACL rules, DNS policies, traffic matching lists, hotspot vouchers and guests                                                                        |
| **Read and act on** | Devices (adopt, remove, restart, locate), switch ports (PoE power cycle), clients (guest authorization)                                                                                                     |
| **Read only**       | Sites, WANs, VPN servers and site-to-site tunnels, RADIUS profiles, LAGs, MC-LAG domains, switch stacks, pending devices, device tags, latest device statistics, countries, DPI categories and applications |

### Limitations

It has no event stream, event history, alarms, historical statistics, NAT rules, switch port configuration, site settings, or administrators. The Session API supplies those.

## Session API

The API the controller's own web interface uses. Ubiquiti does not document it, and routes change between releases.

| Aspect       | Details                                                                                                |
| ------------ | ------------------------------------------------------------------------------------------------------ |
| **Auth**     | Session cookie plus CSRF token, or `X-API-KEY` on UniFi OS. The WebSocket always needs the cookie      |
| **Base URL** | `https://<controller>/proxy/network/` (UniFi OS) or the root path (standalone)                         |
| **Format**   | `/api/` routes wrap results in `{ "meta": {...}, "data": [...] }`; `/v2/api/` routes return plain JSON |
| **CSRF**     | With a cookie, required on every write via the `X-CSRF-Token` header                                   |

### Classic Routes

Site routes live under `/api/s/{site}/`, where `{site}` is the internal reference (`default`), not the display name.

| Route                                  | Used for                                                    |
| -------------------------------------- | ----------------------------------------------------------- |
| `stat/sta`, `stat/device`, `rest/user` | Live client and device fields, known clients, fixed IPs     |
| `stat/health`, `stat/sysinfo`          | Site health, WAN and ISP details, controller info           |
| `stat/event`, `stat/alarm`             | Events and alarms on controllers without the system log     |
| `stat/report/{interval}.{type}`        | Historical statistics on controllers without the series API |
| `stat/rogueap`, `stat/current-channel` | Neighboring access points, regulatory channels              |
| `cmd/devmgr`                           | Firmware upgrade, provision, speed test                     |
| `cmd/stamgr`                           | Block, unblock, kick, and forget clients; authorize guests  |
| `cmd/sitemgr`, `cmd/backup`            | Sites and administrators, backups                           |
| `rest/device/{id}`                     | Switch port overrides                                       |
| `rest/firewallgroup`                   | Port and address groups                                     |
| `rest/setting`, `set/setting/{key}`    | Site settings sections                                      |
| `/api/stat/admin`                      | Administrators, for the whole controller                    |
| `wss/s/{site}/events` (WebSocket)      | Live events and device statistics                           |

### v2 Routes

Newer controllers add a second generation. These live under `/v2/api/site/{site}/`, except for `stats/`, which sits directly under `/v2/api/`.

| Route                                | Used for                                                      |
| ------------------------------------ | ------------------------------------------------------------- |
| `system-log/all`                     | Event history on Network 10 and later                         |
| `system-log/critical`                | Alarms, and acknowledging them                                |
| `system-log/client-connection/{mac}` | A client's connects, disconnects, and roams                   |
| `stats/source`, `stats/series`       | Historical statistics on Network 11                           |
| `traffic-flow-latest-statistics`     | DPI totals by application                                     |
| `nat`                                | NAT rules                                                     |
| `wifiman/{ip}/`                      | A client's WiFi experience                                    |
| `wireguard/`, `vpn/`                 | WireGuard peers, VPN connections, OpenVPN configuration files |

unifly picks the route by asking the controller. Event history and alarms try the system log first and use the classic route when the controller answers 404. Statistics read `stats/source` once per connection. DPI falls back from `traffic-flow-latest-statistics` to `stat/sitedpi`, then `stat/dpi`.

### CSRF Token Flow

{% <mermaid> %}
sequenceDiagram
participant Client
participant Controller

    Client->>Controller: POST /api/auth/login (credentials)
    Controller-->>Client: Set-Cookie + X-CSRF-Token header
    Client->>Controller: POST /proxy/network/api/s/default/cmd/devmgr<br/>with the X-CSRF-Token header
    Controller-->>Client: Response + X-Updated-CSRF-Token
    Note over Client: Use the new token from here on

{% </mermaid> %}

A standalone controller logs in at `/api/login`.

{% <warning> %}
With a cookie session on UniFi OS, reads work without a CSRF token, but writes under `/proxy/network/` fail with 403.
{% </warning> %}

## Hybrid Mode

With both an API key and a login, unifly uses each API for what it does best:

| Operation                                       | API                            |
| ----------------------------------------------- | ------------------------------ |
| Create, update, delete resources                | Integration (NAT uses Session) |
| Restart, locate, adopt, or remove a device      | Integration                    |
| Upgrade or provision a device, run a speed test | Session                        |
| Block, unblock, kick, or forget a client        | Session                        |
| Switch ports, firewall groups, site settings    | Session                        |
| Event history, statistics, health               | Session                        |
| Live events                                     | Session (WebSocket)            |

[Authentication](@/guide/authentication.md) covers which mode to choose.

## Site Manager API

Ubiquiti's cloud API for fleets of consoles, spoken by the `SiteManagerClient`.

| Aspect       | Details                                        |
| ------------ | ---------------------------------------------- |
| **Auth**     | Site Manager API key via `X-API-KEY` header    |
| **Base URL** | `https://api.ui.com/v1/`                       |
| **Format**   | JSON with a `data` field and `nextToken` pages |
| **Scope**    | Account-wide: every console the key can access |

Two surfaces run on the same key:

- **Fleet endpoints**: hosts (consoles), sites, devices across the fleet, ISP metrics, and SD-WAN configs. These back the `unifly cloud` command group and need no controller connection.
- **Cloud connector**: `https://api.ui.com/v1/connector/consoles/{host_id}` proxies the console's **Integration API**, so a cloud profile can run the regular Integration-backed commands against a console with no direct network path. The Session API is not proxied; commands that need it require direct controller access.

[Site Manager](@/guide/cloud.md) is the guide to using it.

## Error Handling

The two controller APIs report errors differently:

- **Integration API**: an HTTP status code with a JSON body
- **Session API**: sometimes HTTP 200 with an error inside, either `{"meta":{"rc":"error","msg":"..."}}` or `{"error":{"code":N,"message":"..."}}`

The clients turn both into one `Error` type. `Controller` maps that to `CoreError`, whose variants name what went wrong in terms of the operation (not found, validation failed, unsupported, disconnected).
