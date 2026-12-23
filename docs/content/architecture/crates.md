+++
title = "Crate Structure"
description = "Two-crate workspace: unifly-api library and unifly binary"
weight = 1
+++

## unifly-api

The library: transport, business logic, and domain model. Published on [crates.io](https://crates.io/crates/unifly-api) for use in other tools; see the [library guide](@/reference/library.md).

### Transport Layer

- **Integration API client**: REST endpoints with API key authentication
- **Session API client**: cookie and CSRF token, or the API key on UniFi OS
- **Site Manager client**: Ubiquiti's cloud fleet API (`api.ui.com`) with a cloud API key
- **WebSocket client**: live events and device statistics

Design decisions:

- One `TransportConfig` sets the TLS mode (system CA, custom PEM, or accept-any) and the timeout for every client.
- CSRF tokens are captured at login and replaced whenever a response carries a new one.
- The WebSocket client reconnects on its own, with a backoff from 1 to 30 seconds.

### Domain Layer

- **Controller**: connects, authenticates, refreshes, and runs commands
- **DataStore**: 14 entity collections plus site health
- **Entity models**: one Rust type per UniFi resource, whichever API it came from
- **Data merging**: Integration and Session records combined per client, device, and network

`Controller::connect()` keeps a connection open with background refresh and live events. `Controller::connect_inventory()` and `Controller::connect_lightweight()` load less up front, and `Controller::oneshot()` runs one closure and disconnects. The [library guide](@/reference/library.md#which-type-to-use) compares them.

## unifly

The binary and everything that touches the user's machine. Three features select what is compiled in, all on by default:

| Feature        | Adds                                                                |
| -------------- | ------------------------------------------------------------------- |
| `cli`          | Commands, output formats, the setup wizards, and the demo fleet     |
| `tui`          | `unifly tui` (includes `cli`)                                       |
| `tui-graphics` | Pixel charts on terminals with a graphics protocol (includes `tui`) |

### CLI (`unifly`)

- **Command tree**: 31 top-level commands, derived with `clap`
- **Output formats**: table, JSON, compact JSON, YAML, and plain text
- **Shell completions**: Bash, Elvish, Fish, PowerShell, and Zsh via `clap_complete`
- **Setup wizards**: `config init` and `config cloud-setup`, with `dialoguer`

### TUI (`unifly tui`)

A dashboard built with `ratatui`:

- **11 screens**: Dashboard, Devices, Clients, Networks, Firewall, Topology, Events, Stats, and WiFi in the tab bar, plus Settings and the setup wizard
- **Data bridge**: turns `Controller` streams into TUI actions
- **Themes**: `opaline`, with SilkCircuit as the default palette
- **Charts**: pixels on terminals with a graphics protocol, otherwise octant or Braille characters, whichever the terminal can draw
- **Rendering**: a frame is drawn when something changed or an effect is running, not on a fixed rate

### Configuration

- **Profiles**: named settings for each controller, in one TOML file in the platform's config directory (`~/.config/unifly` on Linux and macOS, `%APPDATA%\unifly\config` on Windows)
- **Credentials**: the OS keyring, through the `keyring` crate, or plaintext in the file if you choose it
- **Environment variables**: the global flags also read `UNIFI_*` variables (`UNIFLY_THEME` for the theme), which override the profile for that run. Other config keys have no environment override

[Configuration](@/guide/configuration.md) covers all of it from the user's side.
