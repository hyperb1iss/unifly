+++
title = "Authentication"
description = "API key, credentials, hybrid, and cloud auth modes explained"
weight = 4
+++

Start with how you reach your controller and whether you need live events. You can use the dashboard in all four modes.

## Which Mode Do I Need?

{% <mermaid> %}
flowchart TD
START["What do you need?"] --> Q0{"Direct connection<br/>to the controller?"}
Q0 -->|"No, via Ubiquiti cloud"| CLOUD["Cloud Mode"]
Q0 -->|"Yes"| Q1{"Live events via WebSocket?"}
Q1 -->|"No"| APIKEY["API Key Mode"]
Q1 -->|"Yes"| HYBRID["Hybrid Mode"]
Q1 -->|"No API key<br/>available"| SESSION["Username/Password Mode"]

    style APIKEY fill:#50fa7b,color:#0a0a0f
    style HYBRID fill:#80ffea,color:#0a0a0f
    style SESSION fill:#f1fa8c,color:#0a0a0f
    style CLOUD fill:#ff6ac1,color:#0a0a0f

{% </mermaid> %}

{% <tip title="Recommended"> %}
**API Key mode** is the right default on UniFi OS controllers. A single Integration API key reaches both the Integration API and the Session API HTTP endpoints, covering almost every CLI command without a username or password. The dashboard refreshes by polling. For live WebSocket events, use Hybrid or Username/Password.
{% </tip> %}

## API Key

In UniFi Network, go to **Settings > Control Plane > Integrations** and select **Create New API Key**. Some versions put **Integrations** directly in the sidebar. Copy the key when it appears, because UniFi shows it only once. The key can do whatever the admin who created it can do, so create it from an admin account with the access you want unifly to have.

On UniFi OS, the same key also authenticates the Session API HTTP endpoints (`/proxy/network/api/*` and `/proxy/network/v2/api/*`), so API key mode covers CRUD, device commands, stats, Wi-Fi observability, DHCP reservations, admin operations, and `events list`.

```bash
unifly config init     # Select "API Key" and paste the key at the prompt
unifly devices list
```

On classic standalone controllers, an API key may work for the Integration API only. If you need Session HTTP there, try Username/Password or Hybrid.

## Username / Password

Session-based auth with cookie and CSRF token handling. Use this when you lack an Integration API key, when you need live WebSocket events, or when your controller is a classic standalone that does not accept API keys on the Session HTTP surface.

```bash
unifly config init                     # Select "Username/Password" during setup
```

| Works                                         | Does not work                                                                                 |
| --------------------------------------------- | --------------------------------------------------------------------------------------------- |
| Live events in the CLI and TUI                | `networks`, `dns`, `acl`, `hotspot`, and `traffic-lists`                                      |
| Stats, device commands, NAT, and switch ports | Firewall policies and zones (groups work)                                                     |
| Admin management, backups, and site settings  | SSID management (`wifi neighbors` and `wifi channels` work), `vpn servers`, and `vpn tunnels` |

The commands on the right need the Integration API, and unifly stops with an error that says so. If your controller can create an API key, use Hybrid to get both columns. Sessions expire, and unifly logs in again when one does. Accounts with two-factor authentication need [a command that supplies the code](#mfa-totp).

## Hybrid Mode

Use Hybrid to manage networks and watch live events from the same profile. Have your local API key, username, and password ready.

```bash
unifly config init                     # Select "Hybrid" during setup
```

| Capability                                        | How it's reached                               |
| ------------------------------------------------- | ---------------------------------------------- |
| Integration CRUD (networks, WiFi, firewall, etc.) | Integration API via `X-API-KEY`                |
| Session HTTP (stats, device commands, admin)      | Session API via login cookie                   |
| Live event streaming (`events watch`, TUI)        | Session WebSocket via cookie session           |
| Client/device field enrichment                    | Session HTTP (merged into Integration records) |

The Integration API can still return a device list if the session login fails. Check `unifly events list` for recent history, then run `unifly events watch` for new events. Press `Ctrl+C` to stop.

## Cloud Mode

Cloud mode reaches your controllers through Ubiquiti's [Site Manager](https://unifi.ui.com) instead of a direct network connection. It needs two things: a **Site Manager API key** (created at unifi.ui.com under **Settings > API Keys**, not on the controller) and a **console ID** (`host_id`) naming which console to talk to.

```bash
unifly config cloud-setup              # Guided setup: validates the key,
                                       # picks a console and site, writes the profile
```

Two distinct surfaces run on this key:

- **Fleet queries** (`unifly cloud hosts|sites|devices|isp|sdwan`) talk to the Site Manager fleet API directly and need no `host_id` at all.
- **Connector-routed commands**: with `auth_mode = "cloud"`, regular Integration-backed commands (`networks list`, `wifi create`, `firewall policies list`, ...) tunnel through the cloud connector to the console named by `host_id`. When the API key sees exactly one console (or exactly one you own), unifly resolves `host_id` automatically; otherwise set it in the profile or pass `--host-id`.

Commands that need the Session API (`events`, `stats`, `devices upgrade`, `admin`) do not go through the connector and need direct controller access. The full walkthrough lives on the [Cloud & Site Manager page](@/guide/cloud.md).

## Credential Storage

Credentials go in your OS keyring by default:

| OS      | Backend                                 |
| ------- | --------------------------------------- |
| macOS   | Keychain                                |
| Linux   | Secret Service (GNOME Keyring, KWallet) |
| Windows | Windows Credential Manager              |

The `config.toml` file stores non-sensitive settings like controller URLs and site names. The setup wizard offers keyring storage by default, but also provides a plaintext config fallback for environments where the keyring isn't available (headless servers, WSL, CI).

unifly uses the first value it finds:

| Order | API key                          | Password                    |
| ----- | -------------------------------- | --------------------------- |
| 1     | `--api-key` or `UNIFI_API_KEY`   | `UNIFI_PASSWORD`            |
| 2     | The variable `api_key_env` names | `password` in `config.toml` |
| 3     | `api_key` in `config.toml`       | OS keyring                  |
| 4     | OS keyring                       |                             |

**Explicit config beats the keyring**, so editing a plaintext value in `config.toml` is never silently overridden by a stale keyring entry from an earlier `config init`.

The TUI tests the password you type in the setup or Settings form even if `UNIFI_PASSWORD` is set. A credential held by the keyring shows as "stored in keyring" and needs no retyping, and saving leaves the entry alone. A newly typed credential goes to the keyring, falling back to plaintext in `config.toml` (with a notice) only when no keyring is usable. A keyring that is there but refuses the secret stops the save instead, with a message naming the field: `config.toml` is left unchanged, and any keyring entry the same save had already written is put back as it was. A credential already kept in plaintext in `config.toml` stays there.

To update keyring entries, run one of the commands below. Hybrid profiles prompt for both an API key and a password.

```bash
unifly config set-password              # Updates the default profile
unifly config set-password --profile office  # Updates a specific profile
```

## Environment Variables

For CI/CD and scripting, pass credentials via environment:

```bash
export UNIFI_API_KEY="your-api-key-here"
export UNIFI_URL="https://192.168.1.1"
export UNIFI_INSECURE=true      # Only if the controller has a self-signed certificate
unifly devices list
```

Those variables work with no config file. `UNIFI_USERNAME` and `UNIFI_PASSWORD` do not: they fill in a saved Username/Password or Hybrid profile. When you pass both an API key and a controller address, unifly connects in API Key mode and ignores any saved login.

{% <mermaid> %}
graph LR
A["CLI Flags"] -->|highest| RESULT["Final Value"]
B["Environment Variables"] -->|medium| RESULT
C["Config File"] -->|lowest| RESULT

    style A fill:#ff6ac1,color:#0a0a0f
    style B fill:#f1fa8c,color:#0a0a0f
    style C fill:#80ffea,color:#0a0a0f

{% </mermaid> %}

CLI flags override environment variables, which generally override profile values. For session logins, the saved username takes precedence over `UNIFI_USERNAME`, while `UNIFI_PASSWORD` overrides the saved password.

## MFA / TOTP

If your controller requires two-factor authentication, give unifly a command that prints the current code. unifly runs it again every time it has to log in, so a long-running TUI renews its session when the cookie expires (about an hour in):

```toml
[profiles.home]
totp_command = ["op", "item", "get", "UniFi", "--otp"]
```

The command is an argv array: the program, then its arguments. It runs directly, without a shell, with no stdin and 10 seconds to finish, and its trimmed output is the code. A non-zero exit, a timeout, or empty output counts as no code and is logged without the output. On Unix the command runs in its own process group. If it times out, or exits while something it started still holds its output open, everything left in that group is stopped too. A background process whose output is redirected away, as a password manager's cache daemon does, is left running. On Windows only the command itself is stopped, and a helper that leaves a background process holding its output open can leave one idle thread in unifly until that process exits; the login itself is never held up.

If the password manager is locked when a re-login runs, the command may raise an unlock prompt (Touch ID or a system password dialog). An attempt that gets no code is retried after 30 seconds, so while the session stays expired, expect a prompt about every 30 seconds until you unlock it.

A one-off code works too, for a single command:

```bash
UNIFI_TOTP=$(op read "op://Personal/UniFi/one-time password?attribute=otp") \
  unifly devices list

# Or name the variable in your profile:
# [profiles.home]
# totp_env = "UNIFI_TOTP"
```

A one-off code (`--totp`, `UNIFI_TOTP`, or `totp_env`) serves a single login. When a profile has both, the one-off code is used for the first login and `totp_command` for every later one. A session with only a one-off code cannot renew itself, so the TUI loses session-backed features (events, health, client details) once its cookie expires.

{% <tip> %}
`totp_env` and `totp_command` must be edited directly in `config.toml`. Neither is supported by `unifly config set` yet.
{% </tip> %}

## Next Steps

- [Configuration](@/guide/configuration.md): full profile reference, environment variables, and precedence rules
- [CLI Commands](@/reference/cli.md): what you can do with each auth mode
- [Troubleshooting](@/troubleshooting.md): common auth errors and fixes
