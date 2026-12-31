# Contributing to unifly

Thanks for your interest in contributing! Bug reports, feature ideas, and code contributions all help make unifly better.

## Reporting Bugs

Open a [GitHub Issue](https://github.com/hyperb1iss/unifly/issues) with:

- unifly version (`unifly --version`)
- Controller model and firmware version
- Steps to reproduce
- Expected vs. actual behavior
- The output of `unifly doctor`, if the problem is connecting
- Relevant error output (`-vvv` shows the most detail; check it for names and addresses before you post it)

## Requesting Features

Open a [GitHub Issue](https://github.com/hyperb1iss/unifly/issues) describing:

- The use case: what problem does this solve?
- How you'd expect it to work (CLI syntax, TUI behavior, etc.)
- Whether it relates to the Integration API, the Session API, or Site Manager, if you know

Check the [ROADMAP.md](ROADMAP.md) first; it might already be planned.

## Development Setup

### Prerequisites

- **Rust** via [rustup](https://rustup.rs/). `rust-toolchain.toml` pins the version, and rustup installs it on the first build. The crates promise to build on Rust 1.94 (edition 2024), so avoid newer library APIs.
- **lld** on Linux, which `.cargo/config.toml` sets as the linker (`apt install lld`, `pacman -S lld`)
- **just** task runner: `cargo install just`
- **Node.js**: `just check` runs Prettier through `npx`
- **Docker**, only for the end-to-end suite

You do not need a UniFi controller. The demo fleet runs the TUI and most read-only commands offline, and the tests use mock servers.

### Build & Test

```bash
git clone https://github.com/hyperb1iss/unifly.git
cd unifly
cargo build --workspace
cargo test --workspace
```

### Run from Source

```bash
just parse networks update "Guest LAN" --clear-dns  # parse only, no controller
just tui --demo-fleet              # the dashboard, offline
just cli --demo-fleet devices list # most read-only commands, offline
just cli devices list              # against your configured controller
```

`just cli` is `cargo run -p unifly --`. Without `--demo-fleet` it uses your real unifly config, so a write command changes your real network.

### Workspace Structure

```
crates/
  unifly-api/      # Library: HTTP/WS transport, Controller, DataStore, domain models
  unifly/          # Single binary: CLI commands + TUI dashboard (feature-gated via `tui` feature)
```

Dependency chain: `unifly` depends on `unifly-api`. The TUI is optional: build without it using `--no-default-features --features cli`.

The [architecture docs](https://hyperb1iss.github.io/unifly/architecture/) explain how the pieces fit. [AGENTS.md](AGENTS.md) has the code policies, the module map, and the controller quirks worth knowing before you change something.

## Code Style

### Formatting

```bash
just fmt                  # rustfmt, plus Prettier for Markdown, YAML, and JSON
just fmt-check            # the same, read-only
```

`rustfmt.toml` sets a 100-character width and uses only stable options, so the pinned toolchain's rustfmt is all you need. CI runs the nightly rustfmt over the same options.

### Linting

```bash
just clippy               # cargo clippy --workspace --all-targets
```

The main rules:

- `unsafe_code = "forbid"`: no unsafe code, period
- `unwrap_used = "deny"`: use `?`, `.ok()`, `.unwrap_or()`, or proper error handling
- `pedantic = "deny"`: clippy pedantic lints are enforced (with a few pragmatic exceptions)
- `all = "deny"` and `perf = "deny"`

Some lints, such as the numeric casts and function length, only warn on your machine. CI runs clippy with `-D warnings`, so fix those too or add a narrow `#[allow]` with a reason. `[workspace.lints]` in `Cargo.toml` has the full list.

### Conventions

- Error types use `thiserror`. The CLI renders them with `miette`; the library never uses `anyhow`
- Async runtime is `tokio`
- Entity IDs use the `EntityId` enum (`Uuid` | `Legacy`) for dual-API compatibility
- Secrets are wrapped in `secrecy::SecretString`. Never log or display credentials

## Testing

### Test Layout

```
crates/unifly-api/tests/
  controller_runtime_test.rs     # Controller lifecycle, refresh, and writes
  integration_*_test.rs          # Integration API client
  session_client_test.rs         # Session API client, login, and cookies
  system_log, critical_alerts, stats_client, modern_stats, dpi_stats
                                 # Session API features, one file each
  site_manager_client_test.rs    # Site Manager cloud API
  firewall_filter_contract_test.rs  # request shapes against the OpenAPI spec

crates/unifly/tests/
  cli_test.rs                    # CLI tests; more cases live in cli/
  cli_switching_test.rs          # LAG, MC-LAG, and stack commands
  command_surface_test.rs        # every documented command parses
  config_resolution_test.rs      # flags, environment, profiles, defaults
  skill_test.rs, skill_examples_test.rs  # the embedded agent guide and payloads
  e2e_test.rs                    # feature-gated suite, dockerized controller
```

Unit tests are inline in source files under `#[cfg(test)] mod tests`, or in a `tests.rs` beside the module when they are long.

### Test Libraries

| Library                         | Purpose                                                          |
| ------------------------------- | ---------------------------------------------------------------- |
| **wiremock**                    | Mock HTTP servers for Integration/Session/Site Manager API tests |
| **assert_cmd** + **predicates** | CLI tests that spawn the built binary                            |
| **tempfile**                    | Per-test config dir isolation                                    |

### End-to-End Tests

The e2e suite (`crates/unifly/tests/e2e_test.rs`) drives the built binary against a real UniFi Network controller running in simulation mode inside Docker (`tests/e2e/docker-compose.yml`). It is feature-gated behind `--features e2e` and never runs in a default `cargo test`.

```bash
just e2e            # full lifecycle: start controller, wait, test, tear down
just e2e-up         # start the controller container
just e2e-wait       # poll until the controller is ready
just e2e-build      # compile the gated test binary without running it
just e2e-test       # run the suite against a running controller
just e2e-down       # stop and remove the container
```

`just e2e` sets `UNIFLY_E2E_SIMULATION=1` when `UNIFLY_E2E_URL` is unset or empty, and so does the CI job. The variable marks the seeded simulation, whose pending-device list must not be empty. Leave it unset for any other controller, where the test only checks the pending list against the inventory.

Connection defaults are overridable via `UNIFLY_E2E_URL`, `UNIFLY_E2E_USERNAME`, `UNIFLY_E2E_PASSWORD`, `UNIFLY_E2E_SITE`, and `UNIFLY_E2E_TIMEOUT_SECS`. CI runs the same lifecycle in `.github/workflows/e2e.yml`.

The suite has two lanes. The session lane authenticates with username and password and runs on every e2e invocation against the simulation controller. The Integration lane (tests named `integration_profile_*`) exercises the modern Integration API (REST, `X-API-KEY`). It lists DNS policies, firewall policies and zones, networks (plus one `networks get`), Wi-Fi broadcasts, ACL rules, and traffic lists, and runs create/delete round trips for a DNS A record and a firewall policy with a destination port range. It runs only when `UNIFLY_E2E_API_KEY` carries a key and skips otherwise (the key reaches the CLI through the profile's `api_key_env`, so it never lands on disk).

The simulation image cannot provision an Integration key by script. The controller ships the full Integration surface (`/integration/v1/`), but key authentication resolves through the UniFi OS account subsystem rather than the Network application's local store, and the bare `jacobalberty/unifi` image has no UniFi OS layer. A session login exposes no key-creation endpoint, and seeding the controller's Mongo `api_key` collection directly does not yield a key the Integration filter accepts. To run the Integration lane, use a disposable UniFi OS console, such as the [validation lab](#network-11-validation-lab) below, never the one your network depends on. The lane writes to the live site: it creates DNS records (`e2e-*.unifly.test`) and a disabled firewall policy (`e2e-fwp-*`) that matches TCP ports 8000 to 9000 between two zones, Internal to External where they exist. It changes the action from allow to block and verifies the policy stays disabled. It deletes them again, and starts by deleting every record that matches those prefixes. A run that is interrupted leaves its policy in place until the next one. It also accepts any TLS certificate.

Mint a key in the console (Control Plane, Integrations), name the test site, and run only this lane, since the session tests assert simulation-mode state and toggle site settings:

```bash
UNIFLY_E2E_URL=https://<console> UNIFLY_E2E_API_KEY=<key> UNIFLY_E2E_INTEGRATION_SITE=<test-site> \
  cargo test -p unifly --features e2e --test e2e_test -- --test-threads=1 integration_profile
```

Without `UNIFLY_E2E_INTEGRATION_SITE` the lane uses `UNIFLY_E2E_SITE`, and `default` without that.

### Network 11 Validation Lab

The Docker simulation controller remains the legacy CI lane. Network 11
validation uses UniFi OS Server, because the standalone Network image
cannot provide its account subsystem or mint Integration API keys.

The 0.13 validation environment uses UniFi OS Server 6.0.21 with Network
11.0.99 on a Debian 13.7 VM (2 vCPUs, 4 GiB RAM, 50 GiB sparse disk).
Local-only onboarding avoids a UI.com account. Host forwarding exposes the
console on localhost; the guest has no bridge into the managed LAN.
Install the official UniFi OS Server package, complete local onboarding,
and mint an Integration key through the console's Integrations page.

Synthetic devices can populate real controller telemetry through
[jamesbraid/unifi-emu](https://github.com/jamesbraid/unifi-emu/tree/56542317eeb8c49868624d489d90db5dcd20f6af).
The pinned emulator exchanges actual inform/adoption messages. A U7 Pro,
USM8P switch, and UXG Enterprise gateway exercise
wireless, switching, and WAN statistics with a client. The gateway inform
must advertise its Ethernet ports and supported firewall API versions for
WAN statistics and zone-based firewall provisioning. Do not seed the
controller database to fabricate successful API responses.

Critical-alert validation requires a real transition. A simulated gateway
can report elapsed WAN downtime in `uptime_stats.WAN` after a healthy
baseline. Acknowledge the resulting alert while the link is still down,
verify its system-log record is read, then restore the original inform
driver and confirm connected devices and WAN statistics. Physical port
flags alone do not exercise this monitoring path.

Use a telemetry site for Session tests and a separate site with firewall
zones for Integration write round trips. The Session lane changes test-site
DPI and Teleport settings and restores them; run it only on a disposable
controller. Tests share one authenticated session seed in memory and copy
it into isolated per-test caches. The wrong-password test uses a fresh
login. Both lanes run sequentially because settings tests share site state.

Record the controller version, authentication mode, exact command, exit
status, nonempty data assertions, and cleanup readback. A green process
with a skipped test is not a completed round trip. The fresh lab validates
current monthly buckets; old populated monthly history and populated
LAG/MC-LAG/stack detail remain fixture coverage unless suitable hardware
and retained history are available.

### Test Policy

- Unit tests should be pure and deterministic. No real network calls.
- Integration tests use wiremock or assert_cmd, never a real controller. The feature-gated e2e suite is the one exception: it targets the dockerized controller and only runs through the `just e2e*` recipes or an explicit `--features e2e`.
- Tests must not require a specific UniFi hardware or firmware version.

## Pull Request Workflow

1. **Fork** the repository
2. **Branch** from `main` (`feature/my-feature` or `fix/my-fix`)
3. **Implement** your changes with tests where applicable
4. **Run the gate locally** before pushing:
   ```bash
   just check               # fmt-check + maintainability + clippy + test
   ```
   CI also runs `cargo deny check`, a Windows build, and the e2e suite.
5. **Open a PR** targeting `main`
6. Describe what changed and why. Link the relevant issue if one exists.
7. CodeRabbit reviews each PR automatically. Reply to its threads: fix what is right, and say why when something is not.

Feedback is collaborative, not adversarial. We'll work through any issues together.

## License

By contributing, you agree that your contributions will be licensed under the [Apache License 2.0](LICENSE), the same license covering the project.
