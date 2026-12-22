# unifly-api

[![Crates.io](https://img.shields.io/crates/v/unifly-api.svg)](https://crates.io/crates/unifly-api)
[![Documentation](https://docs.rs/unifly-api/badge.svg)](https://docs.rs/unifly-api)
[![License](https://img.shields.io/crates/l/unifly-api.svg)](https://github.com/hyperb1iss/unifly/blob/main/LICENSE)

Async Rust client, reactive data layer, and domain model for UniFi controller APIs. This is the engine behind the [unifly](https://github.com/hyperb1iss/unifly) CLI and TUI.

## Overview

`unifly-api` talks to Ubiquiti UniFi Network controllers over three APIs:

- **Integration API** (`IntegrationClient`): the documented REST interface, authenticated with an `X-API-KEY` header. It covers devices, clients, networks, WiFi, firewall, ACL, DNS, hotspot, and VPN inventory.
- **Session API** (`SessionClient`): the controller's own `/api/` and `/v2/api/` routes, authenticated by a login cookie and CSRF token, or by the API key on UniFi OS. It covers events, statistics, WiFi observability, DPI, NAT, switch ports, firewall groups, site settings, admins, and the WebSocket event stream (which always needs the cookie).
- **Site Manager API** (`SiteManagerClient`): Ubiquiti's cloud API for every console on an account.

`Controller` sits on top of the first two. It logs in, merges both APIs into one model, refreshes in the background, streams changes, and routes writes.

The clients share a `TransportConfig` with the TLS mode (system CA, custom PEM, or accept-any) and the timeout. **The default accepts any certificate**, because most consoles ship a self-signed one. Set `TlsMode::System` or `TlsMode::CustomCa` when you can verify the console.

Needs Rust 1.94 and a `tokio` runtime. The optional `demo` feature adds `Controller::demo`, a synthetic offline fleet for tests and examples.

## Quick Example

```rust
use secrecy::SecretString;
use unifly_api::{AuthCredentials, Controller, ControllerConfig, TlsVerification};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let controller = Controller::new(ControllerConfig {
        url: "https://192.168.1.1".parse()?,
        auth: AuthCredentials::ApiKey(SecretString::from("your-api-key")),
        // For a console with a self-signed certificate.
        tls: TlsVerification::DangerAcceptInvalid,
        ..Default::default()
    });
    controller.connect().await?;

    for device in controller.devices_snapshot().iter() {
        println!("{}", device.name.as_deref().unwrap_or("unnamed"));
    }

    controller.disconnect().await;
    Ok(())
}
```

The [library guide](https://hyperb1iss.github.io/unifly/reference/library/) shows the lower-level clients, subscriptions, writes, and the demo fleet. The full API is on [docs.rs](https://docs.rs/unifly-api).

## Migrating from 0.16

### ACL and firewall requests

ACL requests now take `model::AclRuleType` and `model::AclAction`. Replace
the old zone IDs and port strings with `AclEndpoint` selectors. Set
`protocol_filter` on IPv4 rules and `network_id_filter` on MAC rules.
Use `AclDeviceFilter` to restrict enforcement to specific switches.
On update, `source_ports` and `destination_ports` edit just the ports
without discarding the current address selectors.

On `UpdateFirewallPolicyRequest`, set `merge_source_filter` or
`merge_destination_filter` to edit a port or address while preserving
the other conditions. Both default to false for full filter replacement.

Use `Controller::preview_acl_create` or `Controller::preview_firewall_policy_create`
for a proposed create. The corresponding `preview_acl_update` and
`preview_firewall_policy_update` methods read the existing rule first.
The returned `ChangePreview` includes the proposed request in `after`.

When matching `model::TrafficFilter::Other`, handle the new `ports` field
or use `..` to ignore it. VPN and IPv6 interface filters can reference port
lists even when the other conditions are outside the model.

### Timestamps

Import `Timestamp` and `SignedDuration` from `unifly_api`. Model fields and
the event history cursor now use Jiff's `Timestamp` in place of Chrono's
`DateTime<Utc>`. Use `Timestamp::now()` for the current instant and
`Timestamp::from_millisecond(ms)?` for Unix milliseconds. The constructor
returns a `Result`. Jiff supports years from -9999 to 9999.

The store reports data age as `Option<SignedDuration>`. To get a nonnegative
`std::time::Duration`, use
`store.data_age().and_then(|age| std::time::Duration::try_from(age).ok())`.

The library guide covers [earlier versions](https://hyperb1iss.github.io/unifly/reference/library/#migrating).

## License

Licensed under the Apache License, Version 2.0. See [LICENSE](https://github.com/hyperb1iss/unifly/blob/main/LICENSE) for details.
