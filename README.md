<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/static/brand/logo-stacked.svg">
    <img src="docs/static/brand/logo-stacked-light.svg" alt="unifly" width="360">
  </picture>
</p>

<p align="center">
  Your UniFi network, at your fingertips.<br>
  <sub>CLI + TUI for humans and agents</sub>
</p>

<p align="center">
  <a href="https://www.rust-lang.org">
    <img src="https://img.shields.io/badge/Rust-1.94+-e135ff?style=for-the-badge&logo=rust&logoColor=white" alt="Rust 1.94+">
  </a>
  <a href="https://doc.rust-lang.org/edition-guide/rust-2024/index.html">
    <img src="https://img.shields.io/badge/Edition-2024-80ffea?style=for-the-badge&logo=rust&logoColor=0a0a0f" alt="Rust Edition 2024">
  </a>
  <a href="https://ratatui.rs">
    <img src="https://img.shields.io/badge/ratatui-TUI-ff6ac1?style=for-the-badge&logo=gnometerminal&logoColor=white" alt="Built with ratatui">
  </a>
  <a href="https://crates.io/crates/opaline">
    <img src="https://img.shields.io/badge/opaline-Theme-e135ff?style=for-the-badge&logo=rust&logoColor=white" alt="Themed with opaline">
  </a>
  <a href="https://tokio.rs">
    <img src="https://img.shields.io/badge/tokio-Async-f1fa8c?style=for-the-badge&logo=rust&logoColor=0a0a0f" alt="Powered by tokio">
  </a>
  <a href="LICENSE">
    <img src="https://img.shields.io/badge/License-Apache--2.0-50fa7b?style=for-the-badge&logo=apache&logoColor=0a0a0f" alt="License: Apache-2.0">
  </a>
  <a href="https://github.com/sponsors/hyperb1iss">
    <img src="https://img.shields.io/badge/Sponsor-ff6ac1?style=for-the-badge&logo=githubsponsors&logoColor=white" alt="Sponsor on GitHub">
  </a>
</p>

<p align="center">
  <a href="#-features">Features</a> •
  <a href="#-install">Install</a> •
  <a href="#-quick-start">Quick Start</a> •
  <a href="#-cli">CLI</a> •
  <a href="#-tui">TUI</a> •
  <a href="#-architecture">Architecture</a> •
  <a href="#-library">Library</a> •
  <a href="#-ai-agent-skill">AI Agent Skill</a> •
  <a href="#-development">Development</a>
</p>

https://github.com/user-attachments/assets/034434aa-b0be-4ca4-bd47-20014e554eda

---

## 💜 What is unifly?

Manage UniFi Network from your terminal. Use the dashboard to investigate a disconnect, preview a switch change from the CLI, or script fleet checks through Site Manager.

> _Manage devices, monitor clients, inspect VLANs, stream events, and watch bandwidth charts, all without leaving your terminal._

UniFi controllers expose multiple APIs with different capabilities. unifly unifies them all into a single, coherent interface so you never have to think about which endpoint to hit.

---

> ### 🤖 AI Agent? 👤 Human? Both Welcome.
>
> unifly speaks fluent silicon _and_ carbon.
>
> **Coding agents** get a small [discovery skill](skills/unifly/SKILL.md) that loads version-matched guidance from `unifly skill`. The binary ships command discovery, automation workflows, and payload examples, all available offline. The [install scripts](#-install) add the skill to `~/.agents/skills` for you; after any other install method, one command does it:
>
> ```bash
> unifly skill --install           # --claude targets Claude Code's skills directory
> ```
>
> **Humans** get a gorgeous 11-screen TUI, shell completions, pipe-friendly output, and the quiet satisfaction of never opening the UniFi web UI again. Keep scrolling to [Install](#-install).

<p align="center">
  <img src="docs/images/agent-claude-code.png" alt="Claude Code diagnosing the Neon Harbor demo studio network with unifly and answering with a numbered list of five fixes" width="900">
</p>

<p align="center">
  <sub>Claude Code loads the unifly skill, works the <code>--demo-fleet</code> studio network with read-only commands and <code>jq</code>, and comes back with a punch list.</sub>
</p>

---

## ✦ Features

| Capability                    | What You Get                                                                                                                                                                                                        |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 🔮 **Triple-Path API Engine** | Integration API + Session API via a single API key on UniFi OS, plus Site Manager cloud fleet and connector support. Hybrid mode adds WebSocket for live event streaming                                            |
| ⚡ **Real-Time TUI**          | 11-screen dashboard and network client: live traffic charts in real pixels (Kitty/Sixel/iTerm2), zoomable topology, 39 themes, plus device, client, network, firewall, and SSID management                          |
| 🦋 **CLI Commands**           | Devices and switch port config-as-code, clients, networks, WiFi, firewall policies/zones/groups, ACLs, NAT, DNS, full VPN surface, DPI, RADIUS, site settings, topology, cloud fleet, raw API passthrough, `tui`... |
| 📡 **Wi-Fi Observability**    | Neighboring APs, regulatory channels, per-client Wi-Fi experience scores, roam timelines                                                                                                                            |
| 💎 **Flexible Output**        | Table, JSON, compact JSON, YAML, and plain text. Pipe-friendly for scripting                                                                                                                                        |
| 🔒 **Secure Credentials**     | OS keyring storage for API keys and passwords by default. Explicit `api_key` / `password` in TOML config wins when set, useful for headless or shared machines.                                                     |
| 🌐 **Multi-Profile**          | Named profiles for multiple controllers. Switch with a single flag                                                                                                                                                  |
| 🧠 **Smart Config**           | Interactive wizard, environment variables, TOML config, CLI overrides                                                                                                                                               |
| 📡 **WebSocket Events**       | Live event streaming with 10K rolling buffer, category filtering and search, pause/scroll-back, older history, and alarms                                                                                           |
| 📊 **Historical Stats**       | WAN bandwidth area fills, client counts, DPI app/category breakdown (1h to 30d)                                                                                                                                     |
| 🎨 **SilkCircuit Theme**      | Neon-on-dark color palette powered by [opaline](https://crates.io/crates/opaline). Token-based theming across CLI and TUI, and charts that step down to 256 or 16 colors                                            |

---

## ⚡ Install

### Linux / macOS

```bash
curl -fsSL https://raw.githubusercontent.com/hyperb1iss/unifly/main/install.sh | sh
```

### Windows (PowerShell)

```powershell
irm https://raw.githubusercontent.com/hyperb1iss/unifly/main/install.ps1 | iex
```

### Other Methods

| Method       | Command                                                                               |
| ------------ | ------------------------------------------------------------------------------------- |
| **Homebrew** | `brew install hyperb1iss/tap/unifly`                                                  |
| **AUR**      | `yay -S unifly-bin`                                                                   |
| **Cargo**    | `cargo install unifly`                                                                |
| **Binary**   | Download from [GitHub Releases](https://github.com/hyperb1iss/unifly/releases/latest) |

Prebuilt binaries cover Linux (x86_64, arm64), macOS (Apple Silicon), and Windows (x86_64). The Linux builds need glibc 2.28 or newer (Ubuntu 20.04, Debian 10, RHEL 8); releases up to 0.17.0 need a much newer one. On musl systems or an Intel Mac, use `cargo install unifly` (Rust 1.94+). [Platform details](https://hyperb1iss.github.io/unifly/guide/installation/#supported-platforms)

The install scripts also add the [agent skill](#-ai-agent-skill) to `~/.agents/skills` for your user (set `UNIFLY_NO_SKILL=1` to skip). Homebrew and AUR install unifly for every user and cannot write into your home directory, so after those, Cargo, or a manual download, run `unifly skill --install` yourself.

Run `unifly check-update` to compare your version with the latest stable release on GitHub. The dashboard and interactive CLI also check in the background. Set `UNIFLY_NO_UPDATE_CHECK=1` to turn off automatic checks. Updates are never installed automatically.

---

## 🔮 Quick Start

**Try the demo network first.** No controller or credentials needed.

```bash
unifly --demo-fleet devices list
unifly --demo-fleet devices get ap-dock
unifly --demo-fleet --demo-seed 42 clients diagnose handheld-02 --since 7d
```

Look for the offline access point. Open the same network with `unifly tui --demo-fleet` and press `q` to quit. Keep `--demo-fleet` on every offline command. The shorter `--demo` connects to your **real** network and hides its SSIDs, MACs, and public IPs, plus the names you list.

### Connect your network

- For a **local controller**, create a key in UniFi Network under **Settings > Control Plane > Integrations** and copy it, because it is shown only once. Then run `unifly tui`. Choose **API Key** on UniFi OS, enter your controller address, and paste the key. The wizard tests the connection and lets you pick a site when there are several. UniFi consoles ship with a self-signed certificate, so if the test stops there, press `t` to turn verification off for this profile and retry. Prefer the CLI? Run `unifly config init` instead.
- For **Site Manager**, create a key at [unifi.ui.com](https://unifi.ui.com) under **Settings > API Keys**, then run `unifly config cloud-setup`. Pick your console and site from the list.

Each wizard saves a profile the CLI and dashboard share. Check the device names against your site before making changes. If the profile is not your default, add `-p` and its name to each command.

```bash
unifly doctor
unifly devices list
unifly clients list
```

If the connection check says `partial`, read the failed check before choosing a command. A local API key can read most data on UniFi OS. Live events need a session cookie.

See the [quick start](https://hyperb1iss.github.io/unifly/guide/quick-start/) for a step-by-step walkthrough, certificates, and multiple profiles.

---

## 🔐 Authentication

| Mode                  | Use it when                                            | What it reaches                                                                                      |
| --------------------- | ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- |
| **API Key**           | You have a UniFi OS console. Start here                | Nearly every command: config changes, device commands, stats, Wi-Fi observability, and `events list` |
| **Hybrid**            | You also want live events                              | Everything above plus `events watch` and the TUI's live stream                                       |
| **Username/Password** | Your controller has no API keys                        | Session data and live events, but not networks, WiFi, DNS, ACL, or firewall policies                 |
| **Cloud**             | You can only reach the controller through Site Manager | Fleet queries, plus Integration API commands on one console                                          |

`unifly config init` sets up the first three and `unifly config cloud-setup` handles the last. Credentials go to your OS keyring unless you choose plaintext.

A Site Manager key and a local controller key are different keys. Fleet commands never send a saved local key to the cloud:

```bash
# Replace cloud-home with the profile name printed by setup.
unifly -p cloud-home cloud hosts        # Every console the key can see
unifly -p cloud-home networks list      # Through the connector, to one console
```

The [Authentication guide](https://hyperb1iss.github.io/unifly/guide/authentication/) covers MFA, credential storage, and which commands each mode reaches. The [Cloud guide](https://hyperb1iss.github.io/unifly/guide/cloud/) covers picking a console and switching sites.

---

## 💻 CLI

Tables for people, JSON and plain IDs for scripts, and names that resolve in place of most IDs:

<p align="center">
  <img src="docs/images/cli-pipeline.png" alt="unifly CLI in a terminal: a devices table, clients per SSID from JSON piped through jq, enabled firewall policies, and a recent events table" width="900">
</p>

### Preview a change

Check which firewall policies use a zone or traffic list, including disabled
policies. A preview shows what the controller would receive.

```bash
unifly firewall zones refs Hotspot
unifly traffic-lists refs "Admin ports"
unifly firewall policies update "$POLICY_ID" --report-flow true --dry-run
unifly acl update "$RULE_ID" --destination-port 443 --dry-run -o json
unifly networks update Guest --clear-dns --dry-run
unifly wifi update "$SSID_ID" --broadcast-type iot-optimized --dry-run
```

Review the changes before running the same command without `--dry-run`.
Network and WiFi updates check the saved fields after writing. Passphrases stay hidden.
A reference scan covers firewall policies only. Other features may still
depend on the zone or list.

### Commands

| Command         | Alias      | Description                                                                                                                                                                  |
| --------------- | ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `acl`           |            | Manage ACL rules                                                                                                                                                             |
| `admin`         |            | Administrator management                                                                                                                                                     |
| `alarms`        |            | Manage alarms                                                                                                                                                                |
| `check-update`  |            | Check GitHub for a newer stable release of unifly                                                                                                                            |
| `clients`       | `cl`       | Manage clients and DHCP reservations                                                                                                                                         |
| `cloud`         |            | Query Site Manager hosts, sites, devices, ISP metrics, SD-WAN, and switch the active cloud site                                                                              |
| `completions`   |            | Generate shell completions                                                                                                                                                   |
| `config`        |            | Manage CLI configuration                                                                                                                                                     |
| `countries`     |            | List available country codes                                                                                                                                                 |
| `devices`       | `dev`, `d` | Manage adopted and pending devices, plus radios, port profiles, switch ports, LAGs, MC-LAG domains, and switch stacks                                                        |
| `doctor`        |            | Check the active profile, site and available APIs                                                                                                                            |
| `dns`           |            | Manage DNS records and content filtering                                                                                                                                     |
| `dpi`           |            | DPI reference data and control                                                                                                                                               |
| `events`        |            | View and stream events                                                                                                                                                       |
| `firewall`      | `fw`       | Manage firewall policies, zones, and groups (port / address / ipv6-address)                                                                                                  |
| `nat`           |            | Manage NAT policies (masquerade, SNAT, DNAT)                                                                                                                                 |
| `hotspot`       |            | Manage hotspot vouchers and active guest access                                                                                                                              |
| `networks`      | `net`, `n` | Manage networks and VLANs                                                                                                                                                    |
| `radius`        |            | View RADIUS profiles                                                                                                                                                         |
| `settings`      |            | View and modify site-level settings (Session API)                                                                                                                            |
| `sites`         |            | Manage sites                                                                                                                                                                 |
| `skill`         |            | Read the offline agent guide or install the discovery skill                                                                                                                  |
| `stats`         |            | Query statistics and reports                                                                                                                                                 |
| `system`        | `sys`      | System operations and info                                                                                                                                                   |
| `topology`      | `topo`     | Show network topology tree                                                                                                                                                   |
| `traffic-lists` |            | Manage traffic matching lists                                                                                                                                                |
| `traffic-rules` |            | Manage app blocks, bandwidth limits, member groups and network objects                                                                                                       |
| `vpn`           |            | View VPN inventory, session site-to-site, remote-access, and client records, OpenVPN helpers, VPN connections, WireGuard peers, magic site-to-site configs, and VPN settings |
| `wans`          |            | Inspect WANs, update DNS and IPv6, and manage static routes and dynamic DNS                                                                                                  |
| `wifi`          | `w`        | Manage WiFi broadcasts (SSIDs) and AP groups                                                                                                                                 |
| `api`           |            | Raw API passthrough (GET/POST/PUT/PATCH/DELETE to any endpoint)                                                                                                              |
| `tui`           |            | Launch the real-time terminal dashboard                                                                                                                                      |

Most resource groups support `list` and `get`; some also expose `create`, `update`, `delete`, `patch`, or specialized actions. Run `unifly <command> --help` for details.

Cloud note: `unifly cloud ...` talks directly to Site Manager and does not
require a controller connection, except `cloud switch`, which looks the site up
on the console. Session-only commands such as `events watch`
still need direct Session API access.

### Everyday Flags

```bash
unifly devices list -o json             # table, json, json-compact, yaml, or plain
unifly devices list -p office           # Use another profile
unifly devices list -s branch           # Use another site
unifly devices list --all               # Lists stop at 25 rows unless you ask for more
unifly networks delete lab --yes        # Skip the confirmation prompt
```

Deletes, restarts, and firmware upgrades ask first. `--yes` (`-y`) skips the question, and scripts need it. Other writes apply at once, a port or VLAN change included, so preview with `--dry-run` where a command has it. The [full list](https://hyperb1iss.github.io/unifly/reference/cli/#confirmation-prompts) says which is which.

Every command takes `--help`. The [Configuration guide](https://hyperb1iss.github.io/unifly/guide/configuration/) lists all global flags and environment variables, and the [Installation guide](https://hyperb1iss.github.io/unifly/guide/installation/#shell-completions) sets up completions for Bash, Zsh, Fish, and PowerShell.

---

## 🖥️ TUI

`unifly tui` launches an 11-screen terminal client for monitoring and managing your network. The status bar on the last row shows the actions that work for the selected row right now, `Ctrl+k` jumps to any screen or record by name, and `?` lists every key.

```bash
unifly tui                   # Launch with default profile
unifly tui -p office         # Use a specific profile
unifly tui -k                # Accept self-signed TLS certs
unifly tui --demo-fleet      # Explore a synthetic studio network, no controller needed
```

`--demo-fleet` (or `UNIFI_DEMO_FLEET=1`) runs the CLI and TUI against Neon Harbor Studios, an offline simulated network with 13 devices, about 140 clients, six VLANs, and live traffic, events, and a few problems to find. It never reads your config or keyring, which makes it a safe sandbox for trying the TUI or pointing an agent at unifly.

Cloud profiles can launch the TUI for a single connector-backed console. Fleet
aggregation, Site Manager host switching, and the screens that need a
controller session (Events, Stats, WiFi observability, VPN, NAT) are still outside
the TUI surface there, and each of those screens says so.

<p align="center">
  <img src="docs/images/tui-dashboard.png" alt="unifly TUI Dashboard: a WAN traffic chart, a Needs attention list led by an offline access point, gateway and health status, access points, networks, top clients, and recent events" width="900">
</p>

| Screen         | Highlights                                                                                                                                                                                   |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Dashboard**  | Needs attention lists every problem on the site, worst first, and opens it. Around it: WAN traffic, gateway, health, access points, networks, top clients, and events. WAN speed test        |
| **Devices**    | Model, firmware with update markers, clients, CPU/MEM. Filter and sort. Restart, locate, upgrade, adopt, provision, remove. Detail tabs with a switch port map, PoE control, and port rename |
| **Clients**    | Network, uplink AP or switch port, link quality, traffic. Filter and sort. Diagnose why a client drops. Block, kick, fixed IP, guest authorization, forget                                   |
| **Networks**   | VLANs with clients and address pool use. Create, edit, and delete, with a dependency check before a delete. Tabs for local DNS, VPN status, and guest vouchers                               |
| **Firewall**   | Policies grouped by zone pair in evaluation order, plus zones, ACL, and NAT. Detail panels, enable/disable, logging, delete, and pick-up-and-move reordering                                 |
| **Topology**   | The site as a tree of connections, with mesh links, trouble marked in place, search, zoom, and a panel for the selected device                                                               |
| **Events**     | Live stream with an events-by-hour heatmap, 10K buffer, pause, category filter, search, event detail, older history, and an alarms view with archive                                         |
| **Stats**      | WAN bandwidth, client counts, DPI breakdown (1h/24h/7d/30d)                                                                                                                                  |
| **WiFi**       | AP health across 2.4/5/6 GHz, per-client experience, SSID management, channel map, neighboring APs, and roaming history                                                                      |
| **Settings**   | Profile editing and switching with a tested connection, theme selector                                                                                                                       |
| **Onboarding** | Setup wizard that tests the connection before it saves anything                                                                                                                              |

Tabs, list rows, key hints, dialogs, and dashboard panels also take a click or a tap, so the TUI runs on a touchscreen kiosk without a keyboard: tap a switch twice to open it, tap Ports, then tap the next switch to see its ports. The wheel scrolls lists and zooms the topology, and a drag pans the map.

Anything disruptive asks first and says what it costs. Every command shows a progress toast that becomes its result, and `n` opens the history of what happened.

### ✦ Gallery

Every capture below is the built-in `--demo-fleet` network at 185x52 in Ghostty.

**Devices**: model, firmware with update markers, client counts, and live CPU/MEM, plus the switch port map in the detail panel

<p align="center">
  <img src="docs/images/tui-devices.png" alt="unifly TUI Devices screen: a table with model, IP, firmware, clients, CPU, memory, traffic, uptime, uplink, and MAC columns" width="440">
  <img src="docs/images/tui-devices-ports.png" alt="unifly TUI device detail for sw-core on the Ports tab, showing a colored port map and per-port link speed" width="440">
</p>

**Clients and Diagnose**: every client with its network, uplink, and link quality, and the evidence for why one keeps dropping

<p align="center">
  <img src="docs/images/tui-clients.png" alt="unifly TUI Clients screen: a table with type, IP, link quality, traffic, network, uplink, and MAC columns" width="440">
  <img src="docs/images/tui-diagnose.png" alt="unifly TUI client diagnosis: a verdict, the evidence for it, and a timeline of connects and disconnects" width="440">
</p>

**Networks**: each VLAN with its clients and address pool, and tabs for local DNS records, VPNs, and guest vouchers

<p align="center">
  <img src="docs/images/tui-networks.png" alt="unifly TUI Networks screen listing six VLANs with client counts, subnet, DHCP pool use, and IPv6 mode" width="440">
  <img src="docs/images/tui-vpn.png" alt="unifly TUI VPN tab: a WireGuard server with its remote users, a site-to-site tunnel, and two VPN clients, with a detail panel for the tunnel" width="440">
</p>

**Wi-Fi observability**: AP health across every band, per-client experience, and the neighbors your APs can hear

<p align="center">
  <img src="docs/images/tui-wifi.png" alt="unifly TUI Wi-Fi overview with AP health, client counts, and channel and width for the 2.4, 5, and 6 GHz radios" width="290">
  <img src="docs/images/tui-wifi-clients.png" alt="unifly TUI Wi-Fi Clients tab with AP, radio, signal, health, and link rates" width="290">
  <img src="docs/images/tui-wifi-neighbors.png" alt="unifly TUI Wi-Fi Neighbors tab listing nearby networks with channel, signal, band, and security" width="290">
</p>

**Firewall and Topology**: policies grouped by zone pair in the order they apply, and the site as a tree of connections with trouble marked in place

<p align="center">
  <img src="docs/images/tui-firewall.png" alt="unifly TUI Firewall policies grouped by source and destination zone in evaluation order" width="440">
  <img src="docs/images/tui-topology.png" alt="unifly TUI Topology screen: the gateway, core switch, edge switches, and access points with uplink ports and a mesh link" width="440">
</p>

**Events**: the live stream with an events-by-hour heatmap

<p align="center">
  <img src="docs/images/tui-events.png" alt="unifly TUI Events screen with an events-by-hour heatmap above a live event list" width="900">
</p>

**Stats**: WAN bandwidth, client counts, and DPI over 1 hour, 24 hours, 7 days, and 30 days

<p align="center">
  <img src="docs/images/tui-stats-1h.png" alt="unifly TUI Stats screen, 1 hour window" width="440">
  <img src="docs/images/tui-stats-24h.png" alt="unifly TUI Stats screen, 24 hour window" width="440">
  <img src="docs/images/tui-stats-7d.png" alt="unifly TUI Stats screen, 7 day window" width="440">
  <img src="docs/images/tui-stats-30d.png" alt="unifly TUI Stats screen, 30 day window" width="440">
</p>

**Jump and help**: `Ctrl+k` finds anything on the site by name, IP, or MAC, and `?` lists the keys that work where you are

<p align="center">
  <img src="docs/images/tui-jump.png" alt="unifly TUI jump palette over the dashboard with matches for a typed name" width="440">
  <img src="docs/images/tui-help.png" alt="unifly TUI help overlay listing navigation and global keybindings over the dashboard" width="440">
</p>

Full keybinding reference and screen details in the [TUI documentation](https://hyperb1iss.github.io/unifly/reference/tui).

---

## 🏗️ Architecture

Two crates, clean dependency chain:

| Crate          | Purpose                                                                                                                                                                          |
| -------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **unifly-api** | Async HTTP/WebSocket client, Controller lifecycle, reactive DataStore (`DashMap` + `tokio::watch`), entity models. Published on [crates.io](https://crates.io/crates/unifly-api) |
| **unifly**     | Single binary: CLI commands + `unifly tui` via feature flags, profile/keyring config, 11-screen ratatui dashboard and network client with SilkCircuit theme                      |

Deep dive: [Architecture documentation](https://hyperb1iss.github.io/unifly/architecture/)

---

## ⚙️ Configuration

```bash
unifly config init             # Local controller setup wizard
unifly config cloud-setup      # Site Manager cloud setup wizard
unifly config profiles         # List profiles (* marks the default)
unifly config use office       # Switch default profile
unifly -p home devices list    # One-off override
```

Profiles live in `~/.config/unifly/config.toml` (`%APPDATA%\unifly\config\config.toml` on Windows). For scripts and CI, skip the file and set two variables:

```bash
export UNIFI_URL="https://192.168.1.1"
export UNIFI_API_KEY="your-api-key"
unifly devices list -o json    # Add -k if the controller has a self-signed certificate
```

Flags and environment variables win over the profile, and the profile wins over the `[defaults]` section. The saved username is the exception: it wins over `UNIFI_USERNAME`. Every setting and variable is in the [Configuration guide](https://hyperb1iss.github.io/unifly/guide/configuration/).

---

## 📦 Library

[![unifly-api](https://img.shields.io/crates/v/unifly-api.svg)](https://crates.io/crates/unifly-api) · Async HTTP/WebSocket transport, high-level Controller, reactive DataStore, domain models

```rust
use unifly_api::{Controller, ControllerConfig, AuthCredentials, TlsVerification};
use secrecy::SecretString;

let config = ControllerConfig {
    url: "https://192.168.1.1".parse()?,
    auth: AuthCredentials::ApiKey(SecretString::from("your-api-key")),
    tls: TlsVerification::DangerAcceptInvalid,
    ..Default::default()
};
let controller = Controller::new(config);
controller.connect().await?;

let devices = controller.devices_snapshot();
println!("Found {} devices", devices.len());
```

Full API docs on [docs.rs/unifly-api](https://docs.rs/unifly-api). Usage guide with more examples: [Library documentation](https://hyperb1iss.github.io/unifly/reference/library)

---

## 🤖 AI Agent Skill

### Install Options

```bash
unifly skill --install                              # ~/.agents/skills, from the installed binary
unifly skill --install --claude                     # Claude Code's skills directory
npx skills add hyperb1iss/unifly                    # Claude Code, Cursor, Copilot, Codex, Gemini, ...
npx skills add hyperb1iss/unifly -a claude-code     # Target a specific agent
```

`unifly skill --install` works offline, prints the installed path, and is safe to rerun. It upgrades a skill from `npx skills add` or an earlier release in place, and leaves any other `SKILL.md` alone unless you pass `--force`. Use `--dir <path>` for any other skills directory. `npx skills add` installs the same skill without the binary, but an agent still needs the binary to load the guide.

The skill loads the guide from your installed binary. Try `unifly skill workflows` offline. For the Network Manager agent and the status, diagnose, and audit commands, install the full plugin inside Claude Code.

```text
/plugin marketplace add hyperb1iss/unifly
/plugin install unifly@hyperb1iss
```

---

## 💜 Sponsor unifly

unifly is indy open source. No VC, no telemetry, no upsells. Built by [@hyperb1iss](https://github.com/hyperb1iss) on real UniFi hardware, with help from a [growing list of contributors](https://github.com/hyperb1iss/unifly/graphs/contributors). Polished until the TUI sings.

If it saved you a trip to the web UI today, **sponsorship is what keeps the polish coming**: new screens, deeper API coverage, faster releases.

<p align="center">
  <a href="https://github.com/sponsors/hyperb1iss">
    <img src="https://img.shields.io/badge/Sponsor%20unifly%20on%20GitHub-e135ff?style=for-the-badge&logo=githubsponsors&logoColor=white" alt="Sponsor hyperb1iss on GitHub">
  </a>
</p>

---

## 🦋 Development

You need [rustup](https://rustup.rs/), [just](https://github.com/casey/just), Node.js for Prettier, and `lld` on Linux. You don't need a controller: the tests use mocks, and `--demo-fleet` runs the TUI and most read-only commands offline.

```bash
git clone https://github.com/hyperb1iss/unifly.git
cd unifly
just check                     # Format, clippy, and tests: the gate CI runs
just tui --demo-fleet          # Run the dashboard from source
just cli --demo-fleet devices list
```

Pedantic clippy with `unsafe_code = "forbid"`. It's opinionated and we like it that way. See [CONTRIBUTING.md](CONTRIBUTING.md) for the workflow and code style.

---

## ⚖️ License

Apache-2.0. See [LICENSE](LICENSE)

---

<p align="center">
  <a href="https://github.com/sponsors/hyperb1iss">
    <img src="https://img.shields.io/badge/Sponsor-hyperb1iss-e135ff?style=for-the-badge&logo=githubsponsors&logoColor=white" alt="Sponsor on GitHub">
  </a>
  &nbsp;
  <a href="https://github.com/hyperb1iss/unifly">
    <img src="https://img.shields.io/github/stars/hyperb1iss/unifly?style=for-the-badge&logo=github&logoColor=white&color=80ffea" alt="Star on GitHub">
  </a>
</p>

<p align="center">
  <sub>
    If unifly keeps your network running smooth, <a href="https://github.com/sponsors/hyperb1iss"><strong>sponsor the project</strong></a> or give it a ⭐
    <br><br>
    ✦ Built with obsession by <a href="https://hyperbliss.tech"><strong>Hyperbliss Technologies</strong></a> ✦
  </sub>
</p>
