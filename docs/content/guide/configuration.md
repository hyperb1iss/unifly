+++
title = "Configuration"
description = "Profiles, TOML config, environment variables, and keyring storage"
weight = 3
+++

## Config File

Configuration lives in your platform-standard config directory:

| OS      | Path                                  |
| ------- | ------------------------------------- |
| Linux   | `~/.config/unifly/config.toml`        |
| macOS   | `~/.config/unifly/config.toml`        |
| Windows | `%APPDATA%\unifly\config\config.toml` |

On Linux and macOS, `$XDG_CONFIG_HOME/unifly/config.toml` takes over when `XDG_CONFIG_HOME` is set. On macOS, a config left in the old `~/Library/Application Support/unifly/` directory moves to the new location the first time unifly runs.

The easiest way to create your config is a wizard:

```bash
unifly config init           # Local controller
unifly config cloud-setup    # Site Manager
```

Running `unifly tui` with no config opens a setup wizard too. You can also edit the TOML file directly.

## Profile System

Profiles let you manage multiple controllers from a single config. Each profile stores a controller URL, site, auth mode, and associated settings.

{% <mermaid> %}
graph TD
CONFIG["config.toml"] --> DEFAULT["default_profile = 'home'"]
CONFIG --> P1["[profiles.home]<br/>UDM Pro, Hybrid"]
CONFIG --> P2["[profiles.office]<br/>Cloud Key, API Key"]
CONFIG --> P3["[profiles.warehouse]<br/>Self-hosted, Session"]

    style P1 fill:#50fa7b,color:#0a0a0f
    style P2 fill:#80ffea,color:#0a0a0f
    style P3 fill:#f1fa8c,color:#0a0a0f

{% </mermaid> %}

### Managing Profiles

```bash
unifly config init             # Create or update a profile interactively
unifly config profiles         # List all profiles (* marks the default)
unifly config use office       # Switch the default profile
unifly config show             # Show saved config with secrets masked
unifly -p home devices list    # Use a specific profile for one command
```

### Example: Multi-Controller Setup

```toml
default_profile = "home"

[defaults]
timeout = 30
insecure = false
theme = "silkcircuit-neon"

[profiles.home]
controller = "https://192.168.1.1"
site = "default"
auth_mode = "hybrid"
username = "admin"
# API key and password stored in the OS keyring via: unifly config set-password

[profiles.office]
controller = "https://10.0.0.1"
site = "default"
auth_mode = "integration"
api_key_env = "UNIFI_OFFICE_API_KEY"
insecure = true  # Self-signed cert on internal controller

[profiles.warehouse]
controller = "https://warehouse.example.com:8443"
site = "default"
auth_mode = "session"
username = "readonly-admin"
ca_cert = "/etc/ssl/certs/warehouse-ca.pem"
timeout = 45
```

### Profile Settings Reference

| Setting        | Values                                      | Description                                                                                                                                         |
| -------------- | ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `controller`   | URL                                         | Controller address (include port if non-standard)                                                                                                   |
| `site`         | string                                      | Site name or UUID. Default: `default`                                                                                                               |
| `auth_mode`    | `integration`, `session`, `hybrid`, `cloud` | Which APIs to authenticate against. `"legacy"` is accepted as a backwards-compatible alias for `"session"`                                          |
| `username`     | string                                      | Session/Hybrid login username                                                                                                                       |
| `password`     | string                                      | Session/Hybrid password in plaintext (prefer the keyring via `config set-password`)                                                                 |
| `api_key`      | string                                      | Integration API key (prefer `api_key_env`)                                                                                                          |
| `api_key_env`  | string                                      | Env var name containing the API key                                                                                                                 |
| `host_id`      | string                                      | Site Manager console ID for cloud mode                                                                                                              |
| `host_id_env`  | string                                      | Env var name containing the console ID                                                                                                              |
| `totp_env`     | string                                      | Env var name for MFA one-time password                                                                                                              |
| `totp_command` | array of strings                            | Command that prints the current MFA code, run without a shell for every login that needs one (see [MFA / TOTP](@/guide/authentication.md#mfa-totp)) |
| `insecure`     | bool                                        | Accept self-signed TLS certificates                                                                                                                 |
| `ca_cert`      | path                                        | Custom CA certificate PEM file                                                                                                                      |
| `timeout`      | seconds                                     | Request timeout (default: 30)                                                                                                                       |

{% <tip> %}
Use `api_key_env` instead of `api_key` to avoid putting secrets in the config file. The API key is read from the named environment variable at runtime.
{% </tip> %}

### Defaults Reference

The `[defaults]` section applies to every profile. Edit it in `config.toml`, because `config set` changes profiles only.

| Setting         | Values                       | Description                                                                            |
| --------------- | ---------------------------- | -------------------------------------------------------------------------------------- |
| `timeout`       | seconds                      | Request timeout for profiles that do not set one (default: 30)                         |
| `insecure`      | bool                         | Accept self-signed certificates for profiles that set neither `insecure` nor `ca_cert` |
| `output`        | an `-o` value                | Output format when neither `-o` nor `UNIFI_OUTPUT` is set (default: `table`)           |
| `color`         | `auto`, `always`, `never`    | When to color CLI output, below `--color` (default: `auto`)                            |
| `theme`         | theme name                   | Colors for the CLI and TUI. `unifly config theme` lists the names and saves your pick  |
| `effects`       | bool                         | TUI animations                                                                         |
| `chart_quality` | `block`, `braille`, `octant` | TUI chart glyphs. Leave it out to match your terminal                                  |
| `show_donate`   | bool                         | The sponsor button in the TUI status bar                                               |

### Setting Values via CLI

`unifly config set <key> <value>` supports these keys:

`controller`, `site`, `auth_mode`, `api_key`, `api_key_env`, `host_id`, `host_id_env`, `username`, `insecure`, `timeout`, `ca_cert`

```bash
unifly config set auth_mode hybrid
unifly config set insecure true
unifly config set timeout 60
```

{% <tip> %}
`password` must be set directly in `config.toml` or via the setup wizard, and `totp_env` and `totp_command` directly in `config.toml`. None of them is supported by `config set` yet.
{% </tip> %}

## Environment Variables

These variables stand in for the matching global flags and session credentials, which makes them handy for CI/CD, scripting, and ephemeral environments. `UNIFI_URL` with `UNIFI_API_KEY` works without a config file. `UNIFI_USERNAME` and `UNIFI_PASSWORD` need a saved profile to fill in.

| Variable                 | Description                                                                   |
| ------------------------ | ----------------------------------------------------------------------------- |
| `UNIFI_API_KEY`          | Integration API key                                                           |
| `UNIFI_URL`              | Controller URL                                                                |
| `UNIFI_USERNAME`         | Session API username                                                          |
| `UNIFI_PASSWORD`         | Session API password                                                          |
| `UNIFI_PROFILE`          | Active profile name                                                           |
| `UNIFI_SITE`             | Target site name or UUID                                                      |
| `UNIFI_OUTPUT`           | Default output format                                                         |
| `UNIFI_INSECURE`         | `true` to accept self-signed certs, `false` to force verification             |
| `UNIFI_TIMEOUT`          | Request timeout in seconds                                                    |
| `UNIFI_TOTP`             | One-time password for MFA controllers                                         |
| `UNIFI_HOST_ID`          | Site Manager console ID (cloud mode)                                          |
| `UNIFI_DEMO`             | `1` to sanitize the TUI (CLI refuses)                                         |
| `UNIFI_DEMO_FLEET`       | `1` to use the synthetic demo fleet                                           |
| `UNIFI_DEMO_SEED`        | Seed for the demo fleet                                                       |
| `UNIFLY_THEME`           | Color theme for the CLI and TUI                                               |
| `UNIFLY_NO_UPDATE_CHECK` | `1` to skip [automatic release checks](@/guide/installation.md#update-checks) |
| `NO_COLOR`               | Disable colored output (standard)                                             |
| `NO_EFFECTS`             | `1` to turn off TUI animations                                                |

The TUI has a few more for chart and graphics rendering. See the [TUI reference](@/reference/tui.md#charts).

### Example: CI/CD Pipeline

```bash
# GitHub Actions, GitLab CI, etc.
export UNIFI_URL="https://controller.internal"
export UNIFI_API_KEY="${UNIFI_API_KEY_SECRET}"
export UNIFI_INSECURE=true   # Only if the controller has a self-signed certificate

# Devices that need attention
unifly devices list --all -o json | jq '.[] | select(.state != "Online")'
```

## Precedence

Settings are resolved in this order (highest priority first):

{% <mermaid> %}
graph LR
A["1. CLI Flags"] --> B["2. Environment Vars"] --> C["3. Profile Config"] --> D["4. [defaults] Section"]

    style A fill:#ff6ac1,color:#0a0a0f
    style B fill:#f1fa8c,color:#0a0a0f
    style C fill:#80ffea,color:#0a0a0f
    style D fill:#50fa7b,color:#0a0a0f

{% </mermaid> %}

1. **CLI flags** (`--controller`, `--site`, `-o json`, etc.)
2. **Environment variables** (`UNIFI_URL`, `UNIFI_API_KEY`, etc.)
3. **Profile config** (`[profiles.home]` section in config.toml)
4. **Default values** (`[defaults]` section, then built-in defaults)

Two settings deserve a closer look:

- **Timeout** resolves flag/env, then the profile's `timeout`, then `[defaults].timeout`, then the built-in 30 seconds.
- **TLS** follows a ladder: an explicit `insecure = true` (flag, env, or profile) skips verification; otherwise a profile `ca_cert` wins, **including over `[defaults].insecure = true`** (a configured CA is still verification); otherwise `[defaults].insecure` decides. Passing `--insecure=false` forces verification no matter what the config says (the explicit value requires the equals form).

## Global Flags

These flags work with every command:

```text
-p, --profile <NAME>     Controller profile to use
-c, --controller <URL>   Controller URL (overrides profile)
-s, --site <SITE>        Site name or UUID
-o, --output <FORMAT>    Output: table, json, json-compact, yaml, plain
-k, --insecure[=BOOL]    Accept self-signed TLS certs (--insecure=false forces verification)
-v, --verbose            Increase verbosity (-v, -vv, -vvv)
-q, --quiet              Suppress non-error output
-y, --yes                Skip confirmation prompts
    --timeout <SECS>     Request timeout (default 30, profiles may override)
    --color <MODE>       Color: auto, always, never
    --no-cache           Force fresh login (bypass session cache)
    --api-key <KEY>      Integration API key (one-shot override)
    --host-id <ID>       Site Manager console ID (cloud mode)
    --totp <CODE>        One-time MFA code
    --theme <NAME>       Color theme for this run
    --no-effects         Turn off TUI animations
    --demo               Hide SSIDs, MACs, public IPs, and listed names in the TUI
    --demo-fleet         Use the offline demo network instead of a controller
    --demo-seed <SEED>   Pick a different demo network
```

## TLS Certificates

UniFi controllers use self-signed certificates by default. To keep verification on, give the profile the CA certificate that signed the controller's:

```bash
unifly config set ca_cert /path/to/your-ca.pem
```

To skip verification instead, for one command, one shell, or one profile:

```bash
unifly -k devices list
export UNIFI_INSECURE=true
unifly config set insecure true
```

{% <warning> %}
Only use `--insecure` with controllers you trust. It disables TLS certificate verification entirely. For production, prefer a custom CA certificate.
{% </warning> %}

## Redact a Recording

`unifly tui --demo` shows your real network with the private parts swapped for stand-ins. Public IPs, SSIDs, MACs, and the ISP's name are hidden from the start. Other names are not, because unifly cannot tell which ones say something about you: devices, clients, networks, firewall rules and zones, DNS records, VPNs and their users, and the people events mention. List words from them:

```toml
[demo]
redact_names = ["alice", "smith"]  # hide every name that holds one of these words
keep_names = ["printer"]           # but keep a name that holds one of these
```

A network or an access point with the same name as one of your SSIDs is hidden along with it. One that adds to it, such as `Home WiFi IoT`, is a name like any other, so list a word from it. A profile without an API key knows an SSID only once a client is on it, so list a word from any other.

In event and alarm text, a name that holds a listed word shows as it does in the lists. When no list has the name, as with a client that left long ago, only the word itself is replaced: with `alice` listed, `Alice Johnson's iPad` still shows `Johnson`. List every word you want gone.

While `redact_names` is empty, the TUI says at launch that names still show. To show something that is hidden, name it in `show`, for example `show = ["isp", "macs"]`. It takes `ssids`, `macs`, `isp`, and `wan_ips`.

The `redact_ssids`, `redact_macs`, `redact_isp`, and `redact_wan_ips` switches from 0.17 and earlier are no longer read. Those releases wrote most of them into new config files as `false`, so you may have them without having chosen it. You can delete the lines.

`enabled = true` redacts every session without the flag, and CLI commands that would print real data then refuse to run.

To record without a real network at all, use `--demo-fleet`.

## Session Cache

Unifly caches Session API sessions across commands for speed. If you rotate a password or encounter stale sessions:

```bash
unifly --no-cache devices list    # Force a fresh login
```

## Next Steps

- [Authentication](@/guide/authentication.md): understand API key vs password vs hybrid
- [CLI Commands](@/reference/cli.md): full command reference
- [TUI Dashboard](@/reference/tui.md): screen-by-screen guide
- [Troubleshooting](@/troubleshooting.md): common config and auth issues
