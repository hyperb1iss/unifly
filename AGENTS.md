# AGENTS.md

Instructions for AI agents working on the **unifly** codebase. This file is the
single source of truth for repository conventions. `CLAUDE.md` is a symlink to
this file. Cursor, Codex, Aider, Cline, and Claude Code all read from here.

For end-user documentation see `README.md`. For contributor workflow see
`CONTRIBUTING.md`. For how agents should _use_ the unifly CLI at runtime see
`skills/unifly/SKILL.md` (a separate audience from this file).

---

## What This Repository Is

unifly is a Rust CLI and TUI for managing Ubiquiti UniFi network
infrastructure. A single `unifly` binary ships three user-facing surfaces:

- **CLI commands** (`unifly devices list`, etc.). `unifly skill commands` prints the full
  inventory, generated from Clap.
- **TUI dashboard** (`unifly tui`): an 11-screen Ratatui interface for
  real-time monitoring and interactive management. Nine screens have a tab;
  Setup and Settings do not.
- **Agent skill** at `skills/unifly/SKILL.md`: a discovery stub that loads
  version-matched guidance through `unifly skill`.

The binary is powered by the `unifly-api` library crate, which is also
published independently on crates.io for Rust developers building custom
integrations.

The moat is **triple-path coverage**: unifly speaks the modern Integration API
(REST, API key), the Session API (cookie + CSRF, or the API key on UniFi OS),
and the Site Manager cloud fleet and connector APIs. Most competing tools are
one path or two; unifly can mix local and cloud workflows in one binary.

---

## Quick Command Reference

The project uses **just** for task orchestration. All recipes live in the
`justfile` at the repo root.

```bash
# The canonical "before commit" gate
just check              # fmt-check + maintainability + clippy + test

# Individual gates
just fmt-check          # rustfmt + prettier, read-only
just maintainability    # scripts/check-maintainability.sh line-count gate
just clippy             # cargo clippy --workspace --all-targets
just test               # cargo test --workspace

# Fix-it automation
just fix                # clippy --fix + cargo fmt + prettier --write
just fmt                # cargo fmt --all + prettier --write

# Running (reads the real config unless --demo-fleet is set)
just cli <args>         # cargo run -p unifly, with <args>
just tui <args>         # the same, for the tui command
just tui --demo-fleet   # the dashboard on a synthetic fleet, offline

# Targeted tests
just test-crate unifly-api
just test-verbose       # the whole suite, with test output shown

# End-to-end (dockerized controller, feature-gated)
just e2e                # full lifecycle: up, wait, test, tear down
just e2e-up             # start the controller container
just e2e-wait           # poll until the controller is ready
just e2e-build          # compile the gated e2e binary without running it
just e2e-test           # run the suite against a running controller
just e2e-down           # stop and remove the container

# Build
just build              # debug build (workspace)
just build-release      # release build (workspace)

# Install
just install            # cargo install --path crates/unifly (CLI + TUI)
just install-cli        # CLI without TUI dependencies

# Docs and cleanup
just doc                # cargo doc --workspace --no-deps --open
just docs-build         # Zola docs site build + llms.txt generation
just docs-serve         # Zola docs site with live reload
just clean              # cargo clean
```

**Always run `just check` before committing.** CI is stricter in a few
places: it runs clippy with `-D warnings`, so the lints that only warn
locally fail there, and it adds `cargo deny`, doc tests, a Windows build
with the config resolution tests, and the e2e suite.

**Develop against the demo fleet, not a real network.** `--demo-fleet` (or
`UNIFI_DEMO_FLEET=true`) serves a synthetic controller with no network,
config, or keyring access. The TUI takes simulated writes; the CLI answers
the read-only commands in `SUPPORTED` (`cli/demo_fleet.rs`) and refuses the
rest. `--demo` is a different thing: it redacts what the TUI draws from a
real controller.

---

## Workspace Layout

This is a **2-crate Cargo workspace**:

```
crates/
  unifly-api/         # Library: HTTP/WS transport, Controller, DataStore, model
  unifly/             # Single binary: CLI commands + TUI dashboard (feature-gated)
```

Dependency chain: `unifly` depends on `unifly-api`.

**Edition 2024. MSRV 1.94. Resolver 3.** `rust-toolchain.toml` pins the
toolchain used for development. The workspace version is set in
`[workspace.package]` in `Cargo.toml`. All member crates inherit the
version via `version.workspace = true`.

Published to crates.io: `unifly-api`, `unifly`. Private/internal artifacts
live under `aur/`, `homebrew-tap` (separate repo), and `skills/unifly/` (for
ClawHub and Claude Code plugin).

---

## Architecture Essentials

### Dual-API Transport

`crates/unifly-api/src/` splits transport into two clients:

- **`integration/`**: `IntegrationClient`, `X-API-KEY` auth, modern REST
  endpoints at `/proxy/network/integration/v1/`. Returns clean JSON with
  UUIDs. Covers configuration CRUD (networks, wifi, firewall policies and
  zones, dns, acl, hotspot, traffic-lists), device and client actions, and
  read-only inventory such as WANs. It has no NAT.
- **`session/`**: `SessionClient`, session cookie + CSRF for session auth,
  plus `X-API-KEY` on UniFi OS session HTTP endpoints. `/proxy/network/api/`
  responses are envelope-wrapped; `/proxy/network/v2/api/` returns raw JSON.
  Covers events, stats, NAT, firewall groups, switch ports, Wi-Fi/client
  observability, device commands, admin, backups, DPI control. The session
  WebSocket requires a session cookie.

`site_manager/` holds the third client, `SiteManagerClient`, for the cloud
fleet API.

The clients share a common `TransportConfig` and `TlsMode`. TLS modes:
`System`, `CustomCa(path)`, `DangerAcceptInvalid`. The library default is
`DangerAcceptInvalid`; the CLI and TUI resolve to `System` unless told
otherwise. Credentials are wrapped in
`secrecy::SecretString` throughout. **Never log or display them.**

### Controller Facade

`crates/unifly-api/src/controller/` wraps everything behind a single
`Controller` type:

```rust
pub struct Controller {
    inner: Arc<ControllerInner>,
}
```

The `Arc` makes `Controller` cheaply cloneable across async tasks. Key
operations live in submodules:

- `lifecycle.rs`: connect, disconnect, reconnect
- `runtime.rs`: command processor (one command at a time), live device sync
- `query.rs` / `query/`: read-side operations
- `commands/`: write-side operations (`execute(CoreCommand)`)
- `payloads.rs` / `payloads/`: request body construction
- `refresh.rs` / `refresh/`: `full_refresh()`, the periodic refresh
  (`periodic.rs`), the stats poll (`poll.rs`), and the Integration and
  Session merge (`merge.rs`)
- `ports.rs`, `port_writes.rs`: switch port reads, planning, and writes
- `event_history.rs`, `alarms.rs`: modern routes with a legacy fallback
- `subscriptions.rs`: WebSocket event fan-out
- `session_queries.rs` / `session_queries/`: Session-specific read paths,
  including `raw_get`/`raw_post` behind the `unifly api` command
- `demo.rs`: hooks for the synthetic fleet in `src/demo/`

### Reactive DataStore

`crates/unifly-api/src/store/` implements reactive storage:

- `EntityCollection<T>`: `DashMap` for lookup, plus a `tokio::watch` channel
  that broadcasts `Arc<Vec<Arc<T>>>` snapshots
- `DataStore`: an aggregate of 14 `EntityCollection`s (devices, clients,
  networks, wifi_broadcasts, firewall_policies, firewall_zones, firewall_groups,
  nat_policies, acl_rules, dns_policies, traffic_matching_lists, vouchers,
  sites, events)
  plus `watch::Sender` fields for site_health, last_full_refresh, and
  last_ws_event
- `EntityStream<T>`: subscriber handle wrapping `watch::Receiver`; provides
  `current()`, `latest()`, `changed().await`

**Serde `rc` feature is required** because `Arc<T>` is serialized for JSON
output. That is set via `serde = { features = ["derive", "rc"] }` in the
workspace dependencies.

### Entity Identifiers

```rust
pub enum EntityId {
    Uuid(Uuid),      // Integration API records
    Legacy(String),  // Session API records (string _id fields)
}
```

Synthetic keys used for non-MAC entities: `net:{id}`, `wifi:{id}`,
`fwp:{id}`, `fwz:{id}`, `acl:{id}`, etc. Some domain types (`Client`,
`Device`) use MAC as the natural key.

### Auth Modes

```rust
pub enum AuthCredentials {
    ApiKey(SecretString),
    Credentials { username: String, password: SecretString },
    Hybrid { api_key: SecretString, username: String, password: SecretString },
    Cloud { api_key: SecretString, host_id: String },
}
```

**ApiKey mode is enough for most HTTP work on UniFi OS controllers.**
`connect()` builds a `SessionClient` with `X-API-KEY`, so `clients list`,
`devices list`, `topology`, device commands, stats, Wi-Fi observability
commands (`wifi neighbors`, `wifi channels`, `clients roams`, `clients wifi`),
admin operations, DHCP reservations, and `events list` can all use session
HTTP without a password. Use **Hybrid** when you need session WebSocket
features such as `events watch`, or when you want maximum compatibility
across controller variants.

**Cloud mode covers both fleet and connector paths.** `unifly cloud ...`
talks directly to the Site Manager fleet API at `api.ui.com/v1/`, while
regular Integration-backed commands can tunnel through the cloud connector
when `auth_mode = "cloud"` or `--host-id` is set. Session-only commands still
require direct controller/session access.

---

## CLI Architecture

### Module Layout

```
crates/unifly/src/cli/
  args.rs                    # Top-level Cli struct, Command enum, GlobalOpts
  args/
    common.rs                # GlobalOpts, ListArgs, OutputFormat
    filter.rs                # the shared list filter
    <entity>.rs              # one file per command family
  commands/
    mod.rs                   # dispatch() router
    util/
      access.rs              # ensure_integration_access / ensure_session_access
      preview.rs             # --dry-run rendering
    <entity>.rs              # handler per entity
    <entity>/                # for entities with multiple subhandlers
  error.rs                   # CliError (thiserror + miette)
  output.rs                  # Table/JSON/YAML/plain format dispatch
  demo_fleet.rs              # what --demo-fleet answers and --demo refuses
  skill.rs / skill/          # embedded agent guide and its installer
```

The pattern for every entity: `args/<entity>.rs` defines the clap structs,
`commands/<entity>.rs` (or `<entity>/handler.rs`) implements `async fn
handle(controller, args, global) -> Result<(), CliError>`. Dispatch happens
in `commands/mod.rs::route()` via an exhaustive match on `Command`.
[Adding a New Command](#adding-a-new-command) lists the steps.

### Access Gate Gotcha

`crates/unifly/src/cli/commands/util/access.rs` defines
**`ensure_integration_access`** and **`ensure_session_access`**. A command
that needs one API calls its gate before doing anything, which gives a clean
error when the auth mode is insufficient.

- **Integration**: `acl`, `dns` (records), `hotspot`, `networks`, `traffic-lists`,
  `wifi` (SSID commands), `vpn servers / tunnels`, `firewall policies /
zones / audit`, and the `devices` LAG, MC-LAG, and stack reads.
- **Session**: `events list`, `nat`, `firewall groups`, group references
  inside `firewall policies`, `devices ports / ports-export / port-set`,
  `traffic-rules`, `dns content-filtering`, `wifi ap-groups`, radio and profile
  commands, WAN writes, routes, DDNS, `settings` and every other `vpn` subcommand.
- **Live events**: `events watch` has its own check, because an API key
  gives Session HTTP but not the WebSocket.

`firewall`, `vpn`, `devices`, `wifi`, and `events` gate per subcommand, not
at the top level. Add the appropriate gate for new commands.

### Output Formats

`cli/output.rs` dispatches on `OutputFormat` (`Table`, `Json`, `JsonCompact`,
`Yaml`, `Plain`). List handlers call `output::render_list(format, data,
to_row, id_fn)`, where `to_row` builds a local `tabled::Tabled` row struct
that borrows from the domain model. Single records call
`output::render_single(format, data, detail_fn, id_fn)`. `Plain` prints
`id_fn` per line for xargs pipelines. Print the result with
`output::print_output`, which honors `--quiet`.

### Global Flags and Environment

`cli/args/common.rs` defines `GlobalOpts` with clap `env` attributes. The
connection variables use the `UNIFI_` prefix. Use `UNIFLY_THEME` for the
TUI theme and `UNIFLY_NO_UPDATE_CHECK=1` to disable automatic release checks.

`--totp` (with `UNIFI_TOTP` env) is used for MFA controllers and 1Password CLI integration via
`totp_env` in config. `totp_env` names an env var read once at startup, so
both give a single-use code that serves only the first login. The
profile's `totp_command` (argv array, no shell, 10 s timeout, see
`config/totp_command.rs`) becomes a `TotpProvider` that runs for every
re-login, which is what lets an MFA session renew when its cookie expires.
CLI and TUI launch and `profile_to_controller_config` resolve TOTP through
the shared controller configuration builder and `resolve_totp_provider`.
Never wrap a value captured once as a provider; the session client refuses
to resend a spent code anyway.

`--no-cache` forces a fresh Session login, bypassing the session cookie
cache stored under the platform cache directory.

Value resolution follows CLI flag/env > profile > `[defaults]` >
builtin (30-second timeout, system TLS verification). A profile's
explicit `ca_cert` beats an inherited `defaults.insecure = true`,
since a configured CA still means verification. `--insecure` /
`UNIFI_INSECURE` is tri-state (`Option<bool>` with `require_equals`):
bare `-k` means true, `--insecure=false` forces verification over any
profile or defaults value. `--timeout` has no clap default; the
30-second fallback is applied during resolution so profile and
`[defaults]` timeouts take effect.

---

## TUI Architecture

```
crates/unifly/src/tui/
  mod.rs                     # launch() entry point
  terminal.rs                # alternate screen, raw mode, cleanup guard
  theme.rs                   # semantic opaline adapter
  event.rs                   # crossterm -> Action translation
  action.rs                  # Action enum
  component.rs / screen.rs   # traits
  data_bridge.rs             # Controller streams -> Actions
  app.rs / app/              # top-level App state + run loop
    navigation.rs            #  key, paste, and mouse routing
    focus.rs                 #  what is open over the screen, and what was
                             #  on the terminal when input came in
    render.rs                #  chrome: tab bar and status bar
    overlays.rs              #  help, notifications, dialogs, GLOBAL_KEYS /
                             #  FORM_KEYS
    palette.rs, palette/     #  the Ctrl+k palette and its index
    clipboard.rs             #  y / Y copies
    notify.rs                #  toasts and the notification history
    commands.rs              #  run_command, spawn_op
    dispatch.rs              #  App-level action handling
    <area>.rs                #  per-area command and fetch handling
  render_caps.rs, graphics.rs # terminal image protocol detection and charts
  effects.rs, render_scheduler.rs # animations, and when a frame is drawn
  table.rs, table/           # list tables, and where a detail opens
  screens/                   # 11 screens (Dashboard, Devices, Clients,
                             #  Networks, Firewall, Topology, Events, Stats,
                             #  Wifi, Onboarding, Settings)
  widgets/                   # shared widgets: click (hit map, key hints),
                             #  line_input, wrap, detail_grid, sub_tabs,
                             #  toolbar
  forms/                     # profile draft, connection test, and field
                             #  widgets shared by Onboarding and Settings
```

`mod.rs::launch()` sets up file-based tracing (stderr is unavailable in alt
screen mode), installs panic hooks, initializes the opaline theme, builds a
Controller, and runs `App::run().await`.

Theme access is a global singleton: `opaline::current()` returns
`Arc<Theme>`, cheap to clone per-frame. `theme.rs` is a semantic adapter
that maps opaline tokens to unifly-specific color accessors (e.g.
`unifly.tx_fill`, `unifly.wifi.neighbor`).

`data_bridge.rs` subscribes to `EntityStream<T>` channels from the
Controller's DataStore and sends each update as an `Action`. Screens keep
what they need in `update()` and draw from it. No direct Controller access
from screens.

**Key routing** lives in `app/navigation.rs::route_key`, in this order:
`Ctrl+c` (quit) and `Ctrl+l` (repaint) from every state; the client diagnosis
panel, which takes every key while nothing is open over it; `F1` help (not
over a confirm, a prompt, the palette, or the theme picker); the open overlay;
Setup and Settings, which take every remaining key; the search bar; `Ctrl+r`
and `Ctrl+k` (not while the screen captures input, since a refresh could swap
the record a form is editing); the active screen; and last the global keys
(`handle_global_key_event`). A screen sees a key before the globals do, so a
key it returns `None` for falls through to them.

**One overlay at a time.** `App.overlay` in `app/focus.rs` holds the one thing
open over the screen. A confirm takes `y` only once every row of it has been on
screen, and never from a key held down since before.

**Input acts on the frame it was aimed at.** Two rules make that so:

- What comes without the user (`Action::is_arrival`: answers from a
  controller, setup results, ticks) is held and taken in by `take_arrivals`,
  right before a frame is drawn. Between two frames the state is the drawn
  one plus the user's own input. Work in the background has to report with
  such an action, or it changes the state under the user's hands.
- `event.rs` stamps input with when it was received, and `Shown` keeps since
  when each part of the screen has been on the terminal. Input that waited
  behind a frame was aimed at the one before: `y` counts from the frame that
  completed the question, and a key or a click is dropped when an arrival
  moved the keyboard or the selected record. A click also needs its row
  unchanged. What is typed into a field does not care about the record behind
  it. The user's own moves never cost a key, so typing can run ahead of the
  frame.

Each screen implements `Component` (`component.rs`):

- `help()` returns `(keys, description)` for the mode on screen and
  feeds the help overlay, beside `GLOBAL_KEYS` (or `FORM_KEYS` while a
  form has the keyboard: Setup, Settings, a form on Networks). The `/`
  row is dropped where `search_query()` is `None`. List screens start
  from `LIST_HELP`.
- `captures_input()` is true while a field has the keyboard. Keys then
  reach the screen raw and never go on to the global shortcuts, and
  `handle_paste()` receives pasted text.
- `stage()` is a name that changes when background work gives the keys
  another meaning without opening or closing anything, as when a connection
  test in Setup fails. A key pressed before that was drawn is then dropped.
- `search_query()` returns `Some` where `/` filters something; search
  only opens there.
- `hints()` returns ranked `click::Hint`s, `(rank, hint)`, for what the
  selected row or the screen can do right now. Rank 0 matters most, and
  the highest ranks are dropped first on a narrow terminal.

**One footer.** A screen does not draw a hint row. The status bar
(`render_status_bar` in `app/render.rs`) draws the active screen's
`hints()` after the connection state, as many as fit, and keeps the
app-wide buttons from `status_hints` (`/ search`, `^r retry`, `^k jump`, `? help`)
against the right edge. A hint with a key is a button that sends
`Action::PressKey`, so a tap goes through the same key path. Navigation
keys every list shares (`j/k`, `h/l`, `g/G`, paging) belong in `help()`
only, never in `hints()`. Keep `help()`, `hints()`, and the key handler
in step: all three cover only what works for the row, sub-tab, and mode
on screen. While the screen captures input the status bar shows only
`F1 help` and `^c quit`, and the form draws its own key line (Setup,
Settings, the forms on Networks).

**Toolbar row.** Filter and sub-tab strips go through
`widgets/sub_tabs.rs` (`sub_tab_strip`: every tab keeps its width, and
the active one is bold and underlined, never bracketed). State that
describes the view (the sort, a band, an AP focus, the feed state, a
move in progress) goes through `widgets/toolbar.rs`: `toolbar::render`
puts the strip on the left and a `toolbar::chip` against the right
edge, and drops the right side when the row has no room. A chip shows
the key that changes it. Row counts go in the screen title.

**Tables and details.** List tables draw through `table::Sheet`. A list
that can grow long is a `table::Rows`, which `Sheet::draw` measures once
and then draws only the visible rows of: build a new one whenever the rows
or anything their cells read changes. A column
without a rank always shows, a ranked one comes in once every lower rank
fits, and `number()` aligns values on the right. `table::place_detail`
puts an open detail beside the list when the area it is given is 140 columns
or wider (a 142-column terminal, less the border) and under it below that. Do not place a detail by hand.

**Dialogs** draw through `widgets/modal.rs`, which owns the frame, the
size, and the key line, so a new one looks and closes like the rest.

**Needs attention** (`screens/dashboard/attention.rs`) turns data the
Dashboard already holds into rows, one per problem. A new check goes
there, with a `Topic` that keeps the cursor on it across refreshes. Every
source a check reads must also count in `coverage()`, because `All clear`
may show only when everything was read.

**Writes** never touch the Controller from a screen. A screen returns
an action and the App runs it:

- `Action::Run { command, notice }` runs a `Command` through
  `run_command`: a progress toast shows at once, a success calls
  `full_refresh()` so the store has the change before `notice.done`
  replaces it as the newest toast, and a failure becomes an error toast.
- `Action::ShowConfirm(ConfirmRequest)` asks first. The request carries
  the prompt, a `detail` line saying what yes costs, and the action to
  dispatch on yes. A question opens only while nothing else has the
  keyboard: one that arrives late, from background work, is dropped with a
  toast to press the key again.
- `Action::OpenPrompt(PromptRequest)` asks for one value. The answer
  comes back to the asking screen as `Action::PromptSubmitted`; the
  screen remembers what it asked for, and reopens the prompt with a
  hint when the value cannot be used.
- The `Request*` actions (restart, block, fixed IP, port update, network
  delete) are resolved App-side, where the store supplies names and
  MACs. That is what keeps them correct under `--demo` redaction.
- A write whose result the store can show is checked after the refresh,
  not assumed: `app/rule_switch.rs` (firewall `E` and `L`),
  `app/wifi/ssids.rs` (SSID writes, against the record read back), and
  the port and fixed IP paths in `app/devices_clients.rs` report a change
  the controller accepted but does not show as an error or warning.

**Palette and copy.** `Ctrl+k` opens `app/palette.rs`. Its index is built
from the update actions the screens receive, never from the Controller's
store, because a redacting session rewrites those updates and the store
still holds real names. A screen offers values to `y` and `Y` through
`Component::copyable()`, most useful first; mark a value the screen does
not draw as such, and a `--demo` session will not offer it. Never offer a
secret, except a voucher's code, which exists to be handed out: mark it
`unsaid` and no toast repeats it. The copy leaves as OSC 52 between two frames (`Tui::copy`).

**Topology** lays its map out in whole cells (`screens/topology/layout.rs`)
at one of four levels (`face.rs`). A level drops facts and never cuts one.
A device without a reported uplink goes under "uplink unknown"; never
place it under the gateway by guesswork.

**Access** arrives once per connect as `Action::AccessUpdated(Access)`
with three flags: `integration`, `session`, and `live_events`. Screens
use them to explain an empty panel (waiting, nothing there, or not
readable with this profile) and to skip fetches the controller would
refuse. A demo fleet session reports full access.

The theme picker is `ThemePicker` in `widgets/theme_picker.rs`, around
opaline's `ThemeSelector`. Settings embeds it, and the palette opens it over
any screen as `Overlay::Theme`. `Esc` rolls back to the theme that was active
when it opened.

Take every color from `theme.rs`, never a literal. A frame is drawn over
`theme::base_style()`: the terminal's own background where the theme can be
read on it, the theme's anywhere else. An effect must skip kitty image cells
(`outside_images()` in `effects.rs`), because their foreground color holds the
image ID. Charts take their cell size from `graphics::cell_size()`, which
follows a font zoom, not from the picker, which keeps the size from launch.

---

## Error Handling

Two error types, composed via `From` impls:

- **`CoreError`** (`unifly-api/src/core_error.rs`): library-level, with one
  `From<unifly_api::Error>` impl mapping transport errors
- **`CliError`** (`unifly/src/cli/error.rs`): CLI-level, `thiserror` +
  `miette` for rich terminal diagnostics, wraps `CoreError`

**Conventions:**

- Use `thiserror` for library errors, never `anyhow` in `unifly-api`
- CLI error messages are formatted by `miette` with color and snippets
- **Never `.unwrap()`** on user-provided data. Workspace lint
  `clippy::unwrap_used = "deny"` enforces this
- `?` is the standard propagation. Use `.map_err(CliError::from)` when a
  layer boundary needs it
- `CliError` picks the exit code (`exit_code` in `cli/error.rs`), which
  scripts depend on

---

## Testing

### Layout

```
crates/unifly-api/tests/
  integration_client_test.rs     # wiremock-based Integration API tests
  integration_switching_test.rs  # LAG, MC-LAG, and stack reads
  session_client_test.rs         # wiremock-based Session API tests
  system_log_client_test.rs, critical_alerts_test.rs
                                 # events and alarms, modern and legacy
  stats_client_test.rs, modern_stats_test.rs, dpi_stats_test.rs
                                 # legacy, Network 11, and DPI statistics
  site_manager_client_test.rs    # wiremock-based Site Manager cloud tests
  firewall_filter_contract_test.rs  # request shapes against openapi/
  controller_runtime_test.rs     # Controller lifecycle, refresh, and writes;
  controller_runtime/            #  more cases, one file per area

crates/unifly/tests/
  cli_test.rs, cli/              # assert_cmd-based CLI tests (no controller)
  cli_switching_test.rs          # the devices switching commands
  command_surface_test.rs        # documented commands parse; -F conflicts
  config_resolution_test.rs      # flags, environment, profiles, [defaults]
  skill_test.rs, skill_examples_test.rs  # embedded guide and payloads
  e2e_test.rs, e2e/              # gated e2e suite, dockerized controller

tests/e2e/                       # docker-compose.yml + wait-for-controller.sh
```

Unit tests are inline in source files under `#[cfg(test)] mod tests`, or in
a `tests.rs` beside the module. `crates/unifly-api/openapi/` holds the
Integration API specifications the contract tests read.

The e2e suite (`e2e_test.rs`) is feature-gated behind `--features e2e`
and drives the built binary against a real UniFi Network controller
running in simulation mode via `tests/e2e/docker-compose.yml`. `just
e2e` runs the full lifecycle (up, wait, test, tear down); `UNIFLY_E2E_URL`,
`UNIFLY_E2E_USERNAME`, `UNIFLY_E2E_PASSWORD`, `UNIFLY_E2E_SITE`, and
`UNIFLY_E2E_TIMEOUT_SECS` override the connection defaults. CI runs the
same lifecycle in `.github/workflows/e2e.yml`. The `integration_profile_*`
tests form a second lane for the Integration API (REST, `X-API-KEY`)
that runs only when `UNIFLY_E2E_API_KEY` is set and skips otherwise; the
simulation image cannot mint a key (Integration auth is backed by the
UniFi OS account subsystem the bare image lacks), so this lane needs a
real UniFi OS controller plus a console-minted key. See `CONTRIBUTING.md`
for the full provisioning findings.

### Libraries

- **wiremock**: mock HTTP servers for the Integration, Session, and
  Site Manager client test suites.
- **assert_cmd** + **predicates**: CLI tests that spawn the built binary.
- **tempfile**: per-test config dir isolation so tests don't touch
  `~/.config/unifly/`.

### Policy

- Reproduce argument parsing with `just parse <args>`. The example calls
  Clap and exits before profile resolution or command dispatch. A bare
  binary or `just cli` can use the default controller and inherited
  credentials even when you expect an argument error. Use an isolated
  mock or disposable controller for tests that need dispatch.
- Unit tests should be pure and deterministic. No real network calls.
- Integration tests use wiremock or assert_cmd, never a real controller.
  The one carve-out is the feature-gated e2e suite, which targets the
  dockerized controller and never runs in a default `cargo test`.
- Tests must not require a specific UniFi hardware or firmware version.
- Test what the TUI draws with `render_lines` in `tui/table.rs`, which
  renders into a `ratatui::TestBackend` and returns the rows as text.

---

## Code Policies

### Lint Configuration

`[workspace.lints]` in `Cargo.toml` sets the profile. `unsafe_code` is
forbidden. Clippy `all`, `perf`, and `pedantic` are denied, and so are
`unwrap_used` (use `?`, `.ok()`, `.unwrap_or()`), `enum_glob_use`, and
`out_of_bounds_indexing`.

Numeric casts, `too_many_lines`, `cognitive_complexity`, `future_not_send`,
`manual_let_else`, and `semicolon_if_nothing_returned` only warn locally,
but CI runs `-D warnings`. Fix them, or add a narrow `#[allow]` with a
reason. `scripts/check-maintainability.sh` caps the length of some files and
refuses complexity allows in them.

A few pedantic rules are allowed workspace-wide for pragmatic reasons. Do
not disable other pedantic lints without a strong reason.

### Format

`rustfmt.toml` pins: edition 2024, 100-char max width, field init
shorthand, try shorthand. All are stable options, so `just fmt` uses the
pinned toolchain's rustfmt, then Prettier. CI checks with nightly rustfmt.

### Secrets

All credentials flow through `secrecy::SecretString`. Do not:

- Log secret values via `tracing` or `println!`
- Deserialize them into plain `String`
- Embed them in error messages. Serde's own text quotes the value it did
  not expect, so decode a whole answer with `Error::undecodable` and a
  single record with `error::from_record`, which name fields and types but
  no values. A failed request goes through `body_preview`, which masks the
  fields `should_redact_field` knows and quotes the rest
- Store them in plain files outside the OS keyring unless the user
  explicitly opts in via `auth_mode` config

**Credential precedence**: when both an explicit `api_key` (or
`password`) is set in a profile's TOML config and a corresponding
keyring entry exists, the explicit config value wins. This is the
opposite of the older behavior; see PR #22 (`config/mod.rs` resolve
paths). Treat this as the contract for any code that reaches into
config when materializing `AuthCredentials`.

### Dependencies

`deny.toml` enforces:

- Vulnerability advisories fail the build
- License allowlist: MIT, Apache-2.0, BSD-2/3-Clause, CDLA-Permissive-2.0,
  ISC, Unicode-3.0, Zlib, MPL-2.0
- Wildcards are denied
- Sources other than crates.io warn; keep all deps on crates.io anyway

Run `cargo deny check` before adding or upgrading dependencies. New
licenses require a deliberate policy update.

---

## Pull Request Reviews

**Always handle and respond to CodeRabbit reviews.** Read the review summary
and inline threads after each push, including findings on an earlier head
that remain relevant. A green check alone does not establish that a review
ran; inspect its result for skipped or rate-limited reviews.

Every actionable thread needs a direct reply with its disposition and
evidence: the fixing commit and validation, a concrete reason to decline,
or a tracked follow-up with scope and rationale. A top-level summary does
not replace inline replies. Treat findings as claims to verify, and fix
confirmed issues without weakening tests, lints, or product behavior.

Before merging or reporting completion, check the latest head's CI and
review state, and ensure no actionable finding is unanswered. Respond to
follow-up findings too. Final PR replies end with `~ via nova ⚡` on its own
line.

---

## Release Workflow

Releases use the shared workflow at
`hyperb1iss/shared-workflows/.github/workflows/rust-release.yml`.

### Before triggering

Run `just changelog-cut X.Y.Z` and commit the result. It moves the
`[Unreleased]` notes under `## [X.Y.Z] - <date>`, opens a fresh empty
`[Unreleased]`, and updates the compare links. Skipping it leaves the
shipped notes under `[Unreleased]`, so the changelog credits them to the
next release.

### Steps (handled automatically once triggered)

1. `.github/workflows/release.yml` is triggered manually via
   `workflow_dispatch` with a `version` or `bump` input.
2. The shared workflow bumps the workspace version in `Cargo.toml` and
   the plugin manifests (its `version-files` list), runs the
   full build + test + clippy gate, generates release notes with git-iris
   and uploads them as an artifact, commits the bump, tags `vX.Y.Z`,
   pushes the commit and tag, and dispatches `.github/workflows/cicd.yml`
   on the tag with its run ID.
3. That dispatched cicd run (the only one that releases; a tag push does
   not trigger cicd):
   - Rebuilds and tests via the shared rust-ci workflow
   - Builds release artifacts for 4 targets (linux amd64+arm64, macOS
     arm64, Windows x86_64 MSVC). Linux links through `cargo zigbuild`
     against glibc 2.28, because a plain build needs whatever glibc the
     runner image has, and 0.17.0 shipped needing 2.43
   - Publishes `unifly-api` and `unifly` to crates.io (shared rust-publish)
   - Creates a GitHub Release with all artifacts and the notes artifact
     from the release run (git-iris regenerates them only as a fallback)
   - Updates the Homebrew formula, the AUR package, and the ClawHub skill

Recovering a failed release depends on how far it got:

- **Nothing published yet** (the dispatch never ran, or the cicd run failed
  before `publish`): rerun `release.yml` with the same `version` and
  `resume_release` set. It regenerates the notes and dispatches a fresh
  cicd run on the existing tag without moving it.
- **Crates already on crates.io** (a later job such as the GitHub Release,
  Homebrew, or AUR failed): rerun just the failed jobs of the existing
  cicd run (`gh run rerun <run-id> --failed`). A fresh dispatch would try
  to publish again and fail, because `cargo publish` rejects a version
  that already exists.

Pushing a tag by hand does not release anything.

---

## Sacred Rules for Agents

1. **Never `git push` without explicit approval.** Bliss handles all
   pushes. Commit locally, show the result, wait.
2. **Never force-push to main without a `--force-with-lease` and an
   explicit confirmation.** The main branch is shared. Force pushes have
   gone wrong before.
3. **Never bypass hooks** with `--no-verify`, `--no-gpg-sign`, or similar.
   If a hook fails, investigate. Do not route around it.
4. **Never commit secrets, API keys, or the `token/` directory.** That
   directory is `.gitignore`d but guard against accidental `git add -A`.
   Prefer adding files by name.
5. **Never commit `docs/plans/`**. It is a scratch area for design notes
   and tracking docs that should not ship. The directory is gitignored.
6. **Never delete or modify files you did not touch.** Other agents may be
   working in this repo simultaneously. Respect their in-progress work.
7. **Never run destructive operations** (`cargo clean` in CI paths,
   `git reset --hard`, `git clean -fd`, etc.) without explicit approval.
8. **Never `.unwrap()` in production code paths.** The `unwrap_used` lint
   will fail the build. Use `?`, `.ok()`, `.unwrap_or_default()`, or
   proper error propagation.
9. **Never introduce `unsafe` code.** `unsafe_code = "forbid"` at the
   workspace level. There is no justification in this codebase.
10. **Never remove or weaken an existing clippy lint** to work around a
    warning. Fix the code instead.

---

## Plugin Manifests

Three plugin manifests must stay in sync with `workspace.package.version`:

```
.claude-plugin/plugin.json          # Claude Code plugin
.claude-plugin/marketplace.json     # Claude Code marketplace listing
.cursor-plugin/plugin.json          # Cursor marketplace plugin
```

The `version` field in each must match the workspace version exactly.

The release workflow patches all three through its `version-files` input,
so a normal release keeps them in sync. The discovery skill is versionless;
ClawHub publication receives the release version explicitly.
Check them by hand only when bumping the version outside `release.yml`.

---

## Non-Obvious Gotchas

### UniFi API Quirks

- **CSRF tokens rotate.** The Session client captures `X-CSRF-Token` on
  login and updates it from `X-Updated-CSRF-Token` on every response. Do
  not cache the token across requests; trust the rotating value.
- **UniFi OS wraps some errors as HTTP 200.** Response bodies can look
  like `{"error": {"code": N, "message": "..."}}` with a 200 status. The
  envelope decoder must detect this before parsing the `data` field.
- **`stat/admin` is controller-level, not site-scoped.** Use `api_url`
  not `site_url` for admin operations.
- **Integration field names differ from expectations.** `networks get`
  uses `hostIpAddress` (not `host`), `prefixLength` (not `prefix`),
  `dhcpConfiguration.mode/leaseTimeSeconds/ipAddressRange` (not
  `dhcp.server.*`). The `networks list` endpoint returns SUMMARY data
  without `ipv4Configuration`. Must fetch each network individually to
  get full config. `parse_network_fields` in `convert/network.rs` handles
  both old and new styles.
- **Integration clients lack fields** the UI shows: `wireless`,
  `uplink_device_mac`, `vlan`, `tx_bytes`, `rx_bytes`, `hostname`, IPv6
  addresses. These must come from Session API. Hybrid merge matches by MAC,
  falling back to the IPv4 address, in `controller::refresh::merge`. Guest,
  authorized, and blocked state is merged by MAC from `stat/sta` and
  `rest/user`, and block, unblock, and kick go to `cmd/stamgr` whenever a
  session exists: a blocked client that left the connected list has no
  Integration UUID to act on.
- **`stat/rogueap?within=` is a look-back in seconds**, not milliseconds.
  A value in the wrong unit is accepted and quietly returns the wrong set.
- **`wifiman/{ip}/` band field is `wlan_band`**, not `band`. Values are
  `2.4g` / `5g` / `6g` (station data uses `ng` / `na` / `6e`). Uplink
  devices use `display_name` (not `device_name`/`name`) and `experience`
  (not `wifi_experience`). Neighbor signal is nested:
  `signal: [{"signal": -67, "signal_type": "AP_AP"}]`.
- **`stat/report/*.ap` and `*.site` use different attribute prefixes**.
  `.ap` expects `ng-cu_total`; `.site` expects `ap-ng-cu_total`.
- **`system-log/client-connection/{mac}`** requires MAC duplication in both
  the URL path and the `?mac=` query parameter. The response uses a deeply
  nested `parameters` structure: event details live under
  `parameters.DEVICE_FROM.name`, `parameters.WLAN.name`,
  `parameters.SIGNAL_STRENGTH.name`, `parameters.RADIO_BAND.name`,
  `parameters.CHANNEL.name`, etc., **not** in flat top-level fields.
- **`stat/current-channel`** returns country-level regulatory data, not
  per-radio rows. Channel lists are keyed by band: `channels_ng` (2.4 GHz),
  `channels_na` (5 GHz), `channels_na_dfs`, `channels_6e` (6 GHz), plus
  width-specific variants (`channels_na_40`, `channels_6e_80`, etc.) and
  AFC data. Country is identified by `code` (numeric, e.g. `"840"`),
  `key` (e.g. `"US"`), and `name` (e.g. `"United States"`).
- **Session v2 observability routes return raw JSON**, not the classic
  `{meta, data}` envelope. Use `get_raw()` / `raw_get()` patterns.
- **Device `radios` come from the session `radio_table`**, merged with
  `radio_table_stats` by `parse_session_radios` in `convert/interface.rs`. The
  Integration `interfaces` JSON is not the source.
- **An Integration PUT replaces the whole record.** An update must send
  back every field it fetched, including ones unifly does not model
  (the flattened `extra` on the ACL types). An ACL rule written without
  its `protocolFilter` matches every protocol. Unset optional fields are
  left out, not sent as null.
- **The Integration WiFi list is a summary** without `hidden`,
  `client_isolation`, `band_steering`, `mlo_enabled`, or `fast_roaming`.
  Those `WifiBroadcast` fields are `Option<bool>` and stay `None` until
  the broadcast's detail is read. An SSID with per-network preshared
  keys (`preshared_key_count > 0`) has no single passphrase to write.
- **A VPN update is completed from the live record**
  (`controller/commands/vpn.rs::keep_omitted`): `enabled` and the secrets a
  file leaves out are sent back as they are. A key is not carried over to
  another `vpn_type`, a private key not to a new `public_key`, and a masked
  value is refused by field name.
- **A fixed IP is keyed by the session network `_id`**, not the
  Integration UUID. `controller/commands/fixed_ip.rs` maps a UUID
  through `rest/networkconf`'s `external_id`, accepts an `_id` or a
  name, and with no network picks the LAN whose subnet holds the
  address.
- **Pending devices come from `/v1/pending-devices`** on Integration
  profiles, as an optional fetch, keyed `pending:<mac>` in the device
  snapshot.
- **Network writes are checked by kind.** Isolation, internet access,
  mDNS, and IPv6 exist only on some network kinds and are refused on
  the others. Turning IPv6 on delegates a prefix from a WAN: the one the
  site already uses or its only one, otherwise the caller must name it
  (`--ipv6-wan`). An emptied DNS list removes the override key, and delete
  sends `force` as a query parameter only when set.

### CLI Quirks

- **`eprintln!` in `cli/` is a local macro** (`cli/mod.rs`) that ignores a
  closed stderr, where the standard one panics. In `bin/cli.rs` write to
  stderr by hand. After a write has been made, print its answer with
  `output::print_after_write`, so a full disk does not read as a failed
  write that is safe to send again.
- **Docs are tested.** `command_surface_test.rs` parses every `unifly` line in
  the fenced shell blocks of the README, docs, skill guides, agents, and slash
  commands. A renamed flag fails there until the prose follows.
- **Masked secrets never go back.** Reads replace secrets with
  `***REDACTED***` (`***` in the settings table).
  `session_queries/unredacted.rs` refuses a write that still holds one; call
  it from any new write that sends a body the user may have copied from a
  read. An update that leaves a secret out keeps the live one
  (`keep_omitted` in `controller/commands/vpn.rs`), since the user
  has no way to send it back.
- **Request files refuse unknown keys.** Create and update requests carry
  `deny_unknown_fields`, so a typo fails instead of vanishing. The VPN
  requests are the exception: they pass extra fields to the controller.
- **Create commands print the created entity on stdout** in the selected
  `--output` format: `-o plain` emits the bare ID, `-o json | jq -r .id`
  is the capture idiom. The confirmation message goes to stderr.
  `sites create` and `system backup create` have no record to print, VPN
  records name the ID `_id`, and `hotspot create` prints an array. VPN
  create responses pass through session-query redaction, so generated
  private keys and PSKs stay off stdout. A response that cannot be
  rendered warns on stderr and still exits zero; the create succeeded,
  and failing would invite duplicate-create retries.
- **`nat policies list` works in session-only auth.** The session
  refresh snapshot fetches the v2 NAT inventory alongside the other
  session collections.
- **Port range writes use integer `start`/`stop` fields** from the OpenAPI
  spec. Reads also accept legacy `startPort`/`endPort` names and string
  values. The Integration E2E firewall round trip verifies writes and
  readback. DNS record types are `*_RECORD` tokens (`A_RECORD`, not `A`).
  Integration list pages decode per-item so one unparseable record cannot
  blank a collection, and pagination advances by the server-reported count.
- **Default list limit is 25.** The truncation notice goes to stderr, so
  stdout looks complete. Agents and scripts should pass `--all` or
  `--limit 200+` for enumeration.
- **`events watch --types` takes `EventCategory` enum values** (Device,
  Client, Network, System, Admin, Firewall, Vpn, Unknown) case-insensitive,
  **not `EVT_*` glob patterns**. The matching logic is in
  `cli/commands/events.rs::watch_events`.
- **`admin revoke <ADMIN>` is positional**, not a `--email` flag.
- **`nat policies update`** uses `--name` or `--description` (mutually
  exclusive) for the display label. Both map to the v2 API `description`
  field. The `--name` flag is the user-friendly alias.
- **`firewall policies patch`** is the partial-update path for `logging` and
  `reportFlowEnabled` (`--report-flow`), the only fields the controller's
  PATCH takes. `patch --enabled` is sent as a full update (GET, then PUT of
  the whole record), and `FirewallPolicyPatch` has no `enabled` field.
- **`firewall groups`** uses the Session API (`rest/firewallgroup`), not
  Integration. The `external_id` (UUID) in group responses is what
  firewall policies reference. Policy create/update supports
  `--dst-port-group` / `--dst-address-group` flags (and `dst_port_group`
  / `dst_address_group` shorthand fields in `--from-file` JSON) to
  resolve group names to `external_id` UUIDs automatically.
- **`--dry-run` previews a write** on `devices port-set` and on ACL and
  firewall policy `create` and `update`. It resolves and validates the
  request, prints the change, and sends nothing. Other writes have no
  preview.
- **`refs` answers "what depends on this before I delete it"** for
  networks (`networks refs`), firewall zones (`firewall zones refs`), and
  traffic lists (`traffic-lists refs`). Other entities have no equivalent.
- **`unifly api <path>`** sends `integration/` paths through the
  Integration client, preserving API-key auth and cloud connector routing.
  Other paths use the Session client with automatic CSRF handling. Failed
  mutations are not replayed through a different authentication path.
- **Network 11 stats use explicit time-series queries.** Probe
  `v2/api/stats/source` once per Session client; a strict 404 selects legacy
  reports. Modern requests use `v2/api/stats/series` with a quoted
  `siteId.eq('UUID')` filter. The UUID is the Session site's `_id`, not its
  Integration ID. Preserve native bucket durations in milliseconds and
  fractional metrics. Modern `daily` means native 8-hour buckets; monthly
  uses native monthly retention. Do not substitute 8-hour data for yearly
  history. Monthly wire bounds expand to January anchors to avoid the
  controller's timezone alignment bug; returned buckets still overlap the
  original requested window.
- **Site creation sends the display name as `desc`.** The controller
  generates the internal site reference. Supplying `name` in the wire
  request breaks creation on Network 11. The CLI accepts `--name` or its
  `--description` alias, not both.
- **`clients roams` and `clients wifi`** accept any client identifier
  (name, hostname, IP, or MAC). Names resolve against the in-memory
  snapshot, so that client must appear in `clients list`. For an offline
  client pass the MAC to `roams`, or the IPv4 address to `wifi`.
- **`wifi neighbors`** defaults to 25 results. Use `--all` or `--limit N`
  to see more.
- **`devices ports / ports-export / port-set`** are the switch port
  config-as-code surface. Port indices are **1-based** to match the
  controller's wire format. `port-set --from-file` accepts a JSONC
  payload matching `ApplyPortsRequest` (a `ports` array with per-port
  `index`, `name`, `mode`, `native_network_id`/`native_vlan`,
  `tagged_network_ids`/`tagged_vlans`, `tagged_all`, `poe`, `speed`,
  `reset`). Splice semantics: ports not listed keep their existing
  override; `"reset": true` removes that port's entry. The CLI `--poe`
  flag accepts only `off`, `auto`, `pasv24`, `passthrough` (no `on`,
  because `auto` IS the on/negotiate mode). Setting speed to "auto"
  on the wire means `autoneg: true` with no `speed` field, not
  `"speed": "auto"` (which the controller rejects). `ports
--with-clients` and `ports-export --with-clients` annotate output
  with connected clients (and `// last-seen <ts>: <mac>` markers in
  the export, for git-diff drift detection).
- **`settings`** (top-level) reads and writes site-level Session API
  settings. Typed controls share the same credential checks and readback as generic writes.
  It needs Session HTTP: `hybrid`, `session`, or an API key on UniFi OS.
- **`vpn` spans both APIs.** `vpn servers / tunnels` are read-only views on
  the modern Integration API;
  `vpn site-to-site / remote-access / clients / peers / magic-site-to-site / settings`
  are Session-backed. `vpn connections list/get/restart` is the legacy v2
  connection inventory and restart path. `vpn remote-access suggest-port` and
  `vpn remote-access download-config <id>` are convenience helpers;
  `vpn peers subnets` enumerates configured peer subnets.
- **Serde defaults to PascalCase** for enums without `#[serde(rename_all
= "...")]`. When writing JSON payload files for `--from-file`, use
  `"Gateway"` not `"gateway"`, `"Wpa2Personal"` not `"wpa2_personal"`.
  Exception: `FirewallAction` has a custom deserializer that accepts
  lowercase.

### TUI Quirks

- **Do not `println!` or `eprintln!` in the TUI.** Stderr and stdout are
  captured by the alternate screen. All TUI logging goes to a file via
  `tracing_appender` with a `WorkerGuard` held by `launch()`.
- **Panic hooks must be installed before terminal setup** so that panics
  restore the terminal state before crashing. `terminal::install_hooks`
  handles this. `event.rs::stop_signal` turns `SIGTERM`, `SIGHUP`,
  `SIGINT`, and `SIGQUIT` into a normal quit, which restores it too.
- **The data bridge auto-reconnects.** Failed connects retry with
  exponential backoff (2s doubling to a 30s cap, indefinitely), emitting
  `Reconnecting`/`Disconnected` actions so the status bar stays
  truthful. `Ctrl+r` forces an immediate retry while disconnected by
  cancelling the old bridge and spawning a fresh one. Bridge lifetimes
  on one controller are serialized: each new bridge task first awaits
  its predecessor's `JoinHandle`, so teardown always completes before
  the next connect starts. A switch to another controller
  (`apply_connection`) does not wait on the one being left, and sets
  `Connecting` at once. While connected, `Ctrl+r` runs `full_refresh()`
  instead; the `refreshing` flag makes a held key one refresh.
- **`Reconnecting` has two meanings.** `unifly-api` publishes
  `ConnectionState::Reconnecting` from the second failed periodic
  refresh in a row (`refresh/periodic.rs`), with the clients still
  installed, and any successful `full_refresh()` publishes `Connected`
  again. So after a connect it means "the link is failing", and data,
  fetches, and writes must carry on; before one it means "still
  connecting". Screens tell the two apart with `screens/link.rs`
  (`Link::Unsteady`), and the App with `controller_reachable()`. Only
  `Disconnected`, `Connecting`, and `Failed` may refuse a write up
  front. `full_refresh()` is single-flight (`refresh_gate`).
- **`Tab` belongs to the App.** It always switches screens. Sub-tabs,
  filters, and periods step with `h`/`l` and the left and right arrows
  on every screen; never bind `Tab` in a list screen. A form may use it
  for the next field, since it captures input.
- **A screen that uses `Esc` must return an action** (`Action::Invalidate`
  will do). `None` means the key was not used, and the App goes on to
  its own `Esc`: dismiss a warning or error toast, then clear a kept
  filter, then go back a screen.
- **Paging keys reach list screens as vim keys.** `list_alias` turns
  `PgDn`/`PgUp` into `Ctrl+d`/`Ctrl+u` and `Home`/`End` into `g`/`G`
  unless the screen captures input, so bind the vim keys and the rest
  follows.
- **Chords are not letters, and pastes are not keys.** A `Ctrl` or `Alt`
  chord is never forwarded to a list screen as its plain letter (only
  `Ctrl+d` and `Ctrl+u` are). Global keys match the key code alone,
  because terminals differ on reporting Shift with `?`. Bracketed paste
  is on: text arrives as one event for the search bar, a prompt, or a
  screen that captures input, and is dropped anywhere else.
- **Help descriptions have about 24 columns** in the overlay, and key
  labels have 12. A longer description wraps onto the next row and a
  wider key takes a row of its own, so nothing is cut, but both cost
  rows on an 80x24 terminal. Word them to fit; several screens have a
  test that holds their keys and descriptions to the column.
- **Do not close a form before its save lands.** The Networks save is
  App-side: the form locks, closes once the refreshed data has arrived,
  and stays open with the draft and the reason on a failure.
- **Never write a stand-in back.** Under redaction a prompt or a form opens
  on stand-in values, and a new one can be filled from what a screen shows. An
  answer equal to the starting value is a no-op (the port rename), a name
  edited from a stand-in is refused before it is sent (`App::is_masked`, for
  port and network names), and an address goes through `App::unmask` first
  (network forms, and DNS records that hold an address) or `Sanitizer::real_ip` (fixed IPs). Both look it
  up in the sanitizer's own record of what it handed out, never in the store:
  a refresh may have changed the network or the client since the form opened.
- **Map a name once.** Under redaction a name the App puts in a question or a
  toast comes from `shown_name` or from a screen, so it already reads as the
  rows do, and nothing looks for names in it again: the client `Guest` is not
  the SSID `Guest`. Text from the controller or the system can name anything,
  the controller's host included, and goes through `shown_text`, or
  `Sanitizer::sanitize_error` in a spawned task. In a toast, hand it to
  `Notification::because` or `Notification::failure`, never into the message.
  Addresses are replaced in both.
- **Firewall reordering is a draft.** `K`/`J` move the policy on screen
  only; `Enter` sends one `Action::MovePolicy` with the net steps and
  `Esc` drops the draft. Nothing is written per keypress.
- **Background fetch failures belong in their panel**, not in a toast on
  a timer. Stats, WiFi, and Alarms carry the error in the screen state.
- **A late answer must not land on the wrong controller or the wrong
  moment.** Work that reads or drives a controller reports back through
  `App::deliveries()` (`Deliveries` in `data_bridge.rs`), never through the
  plain action channel. It tags each answer with the controller generation as
  `Action::FromController`, and `process_action` drops the ones from before a
  switch. Only a failed write among them still gets a toast, so run a write
  with `spawn_op` and a read with `spawn_read`. A background check that ends
  in a question (`Action::NetworkDeleteChecked`, the SSID visibility read)
  asks only if the user is still on that row with nothing open.
- **Refuse locally, with the reason.** A key the row or the profile's
  access cannot serve returns a toast from the screen (`refusal`,
  `not_ours`, `NEEDS_SESSION`, `NEEDS_INTEGRATION`) and is left out of
  `hints()` and `help()`. Do not confirm first and fail afterwards.
- **An unknown setting is not `false`.** The WiFi list is a summary, so
  the SSIDs tab reads each record (`screens/wifi/ssid_detail.rs`) and
  draws `Setting::Reading`, `Unknown`, or `Absent` until it knows. A
  toggle such as `H` reads the record before it asks which way to go.
- **Locate state follows the controller's answer.** `locating` is
  updated when the command succeeds, never before it runs, and is
  cleared on a controller switch.
- **`Action::ControllerChanged` clears everything a screen holds**: open
  details, forms, drafts, and fetched data. Applying a connection from
  Settings sends it.
- **Onboarding and Settings save only what a test connected with.**
  Both run `forms/probe.rs`: the test resolves the profile through
  `resolve_session_connection` (a typed password ahead of
  `UNIFI_PASSWORD`; Settings puts the launch flags on top, the wizard
  prefills its steps from them instead), and fails a hybrid connect that
  only warned. A launch flag stands down once the form changes a value
  it covers, and `ApplyConnection` carries the `ConnectionOverrides`
  the test ran under. `--timeout` and `--no-cache` stay session flags
  and are never written. A save writes back what the form did not
  change (`api_key_env`, `host_id_env`, unused-mode credentials) as
  loaded. Each test has a generation; a cancelled or replaced one
  reports nothing. The save runs after that check, off the UI loop, and
  `ApplyConnection` carries the tested `ControllerConfig`, never one
  rebuilt from the form. A sign-in test never reads the profile's
  session cookie cache: it parks its cookie in a private cache
  (`Handover`), and only a successful save moves it into the profile's,
  which is how one MFA code serves both the test and the dashboard. A
  discarded test logs its session out through
  `Controller::logout_session()`, and `forms/parked.rs` sweeps parked
  cookies whose owner process is gone at launch (not under
  `--demo-fleet`). In a redacting session the wizard masks every value
  (`OnboardingScreen::hide_values`). In a test build `ProbeSlot` starts
  nothing, so unit tests hand the
  screens results directly and never reach the network, the keyring, or
  the real config.

---

## File Organization Conventions

### Source Files

- One entity per file under `cli/args/` and `cli/commands/`.
- When a command has many subhandlers (e.g. `devices`, `clients`,
  `firewall`, `config_cmd`, `acl`, `cloud`, `vpn`, `settings`), split
  into a subdirectory with `mod.rs` and per-subcommand files.
- Domain types live in `unifly-api/src/model/<entity>.rs` and are
  re-exported from `lib.rs`.
- Request structs for mutations live in
  `unifly-api/src/command/requests/<group>.rs`.

### Documentation Files

- `README.md`: end-user install, features, TUI screenshots
- `CONTRIBUTING.md`: contributor onboarding and PR workflow
- `CHANGELOG.md`: version history
- `ROADMAP.md`: known limits and planned work
- `SECURITY.md`: how to report a vulnerability
- `AGENTS.md` / `CLAUDE.md`: this file (CLAUDE.md is a symlink)
- `skills/unifly/SKILL.md`: agent skill for USING the CLI
- `crates/unifly-api/README.md`: the library's crates.io page, including
  migration notes that the changelog links to
- `docs/content/`: Zola docs site content (guide, reference, architecture)
- `docs/config.toml`: Zola site configuration
- `docs/images/`: committed screenshots. The README's promo video is a GitHub
  `user-attachments` upload (a repo file cannot play inline in a README).
  To replace it, open a pull request whose first commit takes the old URL
  out of the README. Upload the new file with
  `gh pr edit <number> --attach <file>`, copy the `user-attachments` URL
  from that pull request's body, and commit it to the README. The v0.11.0
  release carries the source cuts of the first promo; later releases carry
  none

The docs site deploys via `.github/workflows/docs.yml`, which triggers
only on `docs/**` changes (and edits to the workflow itself). Root
markdown changes do not redeploy the site.

### Scratch Areas

All of these are gitignored, so a fresh clone or worktree lacks them:

- `docs/plans/`: design docs and session tracking
- `research/`: external research, API audit notes
- `specs/`: early project specs, some outdated
- `target/`: cargo build artifacts

---

## When Making Changes

### Adding a New Command

1. Define clap args in `cli/args/<cmd>.rs`
2. Add `Command::<Cmd>(args)` variant in `cli/args.rs`
3. Implement `handle()` in `cli/commands/<cmd>.rs`
4. Add the dispatch arm in `cli/commands/mod.rs::route`
5. Call the matching `util::access` gate if the command needs one API
6. Verify the generated `unifly skill commands` inventory includes the command
7. Update `crates/unifly/skill/commands.md` with operational gotchas
8. Add a happy-path test in `crates/unifly/tests/cli_test.rs`. A command
   that deletes or interrupts something calls `util::confirm` and joins the
   list in `tests/cli/safety.rs`; `--from-file` conflicts with every flag it
   replaces, which `command_surface_test.rs` enforces
9. If the demo fleet can answer it, add the command path to `SUPPORTED` in
   `cli/demo_fleet.rs`

### Adding a New API Endpoint

1. Add the request type to `unifly-api/src/command/requests/<group>.rs`
2. Add the implementation to `unifly-api/src/controller/commands/<group>.rs`
3. Add wiremock-based tests in
   `crates/unifly-api/tests/integration_client_test.rs` or
   `session_client_test.rs`
4. Re-export from `unifly-api/src/lib.rs` if it is part of the public API
5. Update the CLI surface if the endpoint needs a command

### Adding a New Domain Type

1. Define in `unifly-api/src/model/<entity>.rs`
2. Add conversion logic under `unifly-api/src/convert/` (handles both
   Integration and Session field shapes)
3. Add an `EntityCollection<T>` to `unifly-api/src/store/data_store.rs`
   if the type is reactive
4. Re-export from `unifly-api/src/lib.rs`

### Updating the Agent Skill

The installed `skills/unifly/SKILL.md` is a discovery stub. Keep operational
instructions in `crates/unifly/skill/`, embedded by `cli/skill.rs` so Cargo
packages and standalone binaries carry the matching guide. The command
inventory is generated from Clap; do not maintain another command table.

`unifly skill --install` writes the stub into `~/.agents/skills/unifly/`
(or `--dir`, or `--claude`) from an embedded copy at
`crates/unifly/skill/discovery-skill.md`, because Cargo cannot package
files outside the crate. Edit both copies together; a unit test fails when
they differ. The installer replaces an existing `SKILL.md` without `--force`
only when its digest is in `PUBLISHED_DIGESTS` (`cli/skill/install.rs`), so
whenever the stub changes, append its new digest (the failing test prints
it) and never remove old ones.

When behavior changes, update the relevant core, commands, concepts, or
workflows topic. Update the payload templates under `skill/examples/` when
request shapes change, and keep the example registry and deserialization
tests in sync. Runtime bundling prevents version skew; behavioral prose
still needs source review when auth, output, or mutation semantics change.

The skill command must remain offline and independent of configuration,
credentials, and controller access. Run the skill tests in both the default
and CLI-only builds, and check Cargo packaging includes every guide asset.
