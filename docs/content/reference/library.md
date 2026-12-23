+++
title = "Library (unifly-api)"
description = "Rust library for custom UniFi integrations"
weight = 3
+++

[![Crates.io](https://img.shields.io/crates/v/unifly-api.svg)](https://crates.io/crates/unifly-api)
[![docs.rs](https://docs.rs/unifly-api/badge.svg)](https://docs.rs/unifly-api)

The engine behind unifly is published independently on [crates.io](https://crates.io/crates/unifly-api). Use it to build your own UniFi tools, integrations, or automations in Rust.

## Quick Start

Add to your `Cargo.toml`:

```toml
[dependencies]
unifly-api = "0.18"
secrecy = "0.10"
tokio = { version = "1", features = ["full"] }
```

The crate needs Rust 1.94 or newer. Its one optional feature, `demo`, adds the [offline demo fleet](#develop-without-a-controller).

{% <warning title="TLS verification is off by default"> %}
`TransportConfig::default()` and `ControllerConfig::default()` accept any certificate, because most consoles ship a self-signed one. The CLI turns verification on for its own connections; in your code, set `TlsMode::System` or `TlsMode::CustomCa(path)` (`TlsVerification` for the `Controller`) whenever the console has a certificate you can verify.
{% </warning> %}

## Integration API Client

`IntegrationClient` maps one method to each REST endpoint. List calls are paged and take a site UUID, so start from the site list:

```rust
use secrecy::SecretString;
use unifly_api::{ControllerPlatform, IntegrationClient, TlsMode, TransportConfig};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let transport = TransportConfig {
        tls: TlsMode::DangerAcceptInvalid,
        ..Default::default()
    };
    let client = IntegrationClient::from_api_key(
        "https://192.168.1.1",
        &SecretString::from("your-api-key"),
        &transport,
        ControllerPlatform::UnifiOs,
    )?;

    let sites = client.list_sites(0, 50).await?;
    let site = sites.data.first().ok_or("this key can see no sites")?;

    // One page: site UUID, offset, limit.
    let page = client.list_devices(&site.id, 0, 50).await?;
    println!("{} of {} devices", page.data.len(), page.total_count);

    // Every page.
    let devices = client
        .paginate_all(200, |offset, limit| {
            client.list_devices(&site.id, offset, limit)
        })
        .await?;
    println!("{} devices in total", devices.len());
    Ok(())
}
```

A record the models cannot decode is dropped from the page with a `tracing` warning. Compare `data.len()` with `count` when a partial page would mislead you.

## Session API Client

`SessionClient` covers what the Integration API leaves out: events, statistics, device commands, switch ports, and site settings. With a username and password:

```rust
use secrecy::SecretString;
use unifly_api::{SessionClient, TransportConfig};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let url = "https://192.168.1.1".parse()?;
    let transport = TransportConfig::default();
    let platform = SessionClient::detect_platform_with_transport(&url, &transport).await?;

    // "default" is the site's internal reference, not its display name.
    let client = SessionClient::new(url, "default".into(), platform, &transport)?;
    client
        .login("admin", &SecretString::from("your-password"), None)
        .await?;

    for device in client.list_devices().await? {
        println!("{} {}", device.mac, device.name.unwrap_or_default());
    }
    client.logout().await?;
    Ok(())
}
```

The third argument to `login` is a TOTP code for accounts with MFA. On UniFi OS an API key also works for these HTTP routes; the `Controller` sets that up for you.

## High-Level Controller

`Controller` manages both APIs, background refresh, WebSocket events, and data merging:

```rust
use secrecy::SecretString;
use unifly_api::{AuthCredentials, Controller, ControllerConfig, TlsVerification};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let config = ControllerConfig {
        url: "https://192.168.1.1".parse()?,
        auth: AuthCredentials::ApiKey(SecretString::from("your-api-key")),
        tls: TlsVerification::DangerAcceptInvalid,
        refresh_interval_secs: 30,
        ..Default::default()
    };
    let controller = Controller::new(config);
    controller.connect().await?;

    // What a hybrid login or a cloud connection could not reach.
    for warning in controller.take_warnings().await {
        eprintln!("{warning}");
    }

    // Snapshot: the data as of now.
    let devices = controller.devices_snapshot();
    println!("Found {} devices", devices.len());

    // Subscription: a new snapshot each time the collection changes.
    let mut stream = controller.devices();
    while let Some(updated) = stream.changed().await {
        println!("{} devices", updated.len());
    }

    Ok(())
}
```

`changed()` returns `None` only once every clone of the controller is gone. A disconnect does not end the loop, so watch `controller.connection_state()` if you need to react to one.

### Writes

Send a `Command` through `execute`. It fails with `CoreError::ControllerDisconnected` when no connection is up:

```rust
use unifly_api::{Command, Controller, CoreError, MacAddress};

async fn block(controller: &Controller, mac: &str) -> Result<(), CoreError> {
    controller
        .execute(Command::BlockClient {
            mac: MacAddress::new(mac),
        })
        .await?;
    // The store shows the client as blocked after the next refresh. Ask for one now:
    controller.full_refresh().await
}
```

For ACL rules and firewall policies, `preview_acl_update` and `preview_firewall_policy_update` (and the matching `_create` methods) return the request that would be sent, without sending it.

### Develop Without a Controller

With the `demo` feature, `Controller::demo` serves a synthetic fleet offline. The same seed always builds the same fleet, which suits tests and examples:

```toml
unifly-api = { version = "0.18", features = ["demo"] }
```

```rust
use unifly_api::{Controller, DemoFleetOptions};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let controller = Controller::demo(DemoFleetOptions::with_seed(42));
    controller.connect().await?;
    for device in controller.devices_snapshot().iter() {
        println!("{}", device.name.as_deref().unwrap_or("unnamed"));
    }
    controller.disconnect().await;
    Ok(())
}
```

## Which Type to Use

| Type                | Use it for                                                                  |
| ------------------- | --------------------------------------------------------------------------- |
| `Controller`        | Apps that read merged data from both APIs, subscribe to changes, or write   |
| `IntegrationClient` | Direct calls to single REST endpoints with an API key                       |
| `SessionClient`     | Direct calls to events, statistics, device commands, ports, and settings    |
| `SiteManagerClient` | Account-wide reads from Ubiquiti's cloud: consoles, sites, ISP data, SD-WAN |

A `Controller` can connect in four ways:

| Method                  | Loads at connect      | Keeps running                                                       |
| ----------------------- | --------------------- | ------------------------------------------------------------------- |
| `connect()`             | Everything            | Refresh every `refresh_interval_secs` (300 by default), live events |
| `connect_inventory()`   | Everything but events | The same                                                            |
| `connect_lightweight()` | Nothing               | The same; the store stays empty until the first refresh             |
| `Controller::oneshot()` | Everything            | Nothing: it runs your closure, then disconnects                     |

Live events need a cookie session (`Credentials` or `Hybrid`). Without them, the controller polls device statistics every `polling_interval_secs` (10 by default) instead. To turn all background work off, set `refresh_interval_secs: 0`, `websocket_enabled: false`, and `polling_interval_secs: 0`.

## Architecture

{% <mermaid> %}
graph TD
subgraph "unifly-api"
IC["IntegrationClient<br/><i>REST + API key</i>"]
SC["SessionClient<br/><i>Cookie + CSRF, or API key</i>"]
WS["WebSocket<br/><i>Live events and device stats</i>"]
CTRL["Controller<br/><i>Lifecycle + routing</i>"]
DS["DataStore<br/><i>DashMap + watch</i>"]
end

    CTRL --> IC
    CTRL --> SC
    CTRL --> WS
    IC --> DS
    SC --> DS
    WS --> DS
    DS --> ES["EntityStream<br/><i>Reactive subscriptions</i>"]

{% </mermaid> %}

| Type              | Purpose                                                                                                                                        |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `Controller`      | Main entry point. Clones share one connection, so pass it to as many tasks as you like                                                         |
| `DataStore`       | Entity storage. `DashMap` for lookups, `watch` channels for updates                                                                            |
| `EntityStream<T>` | Subscription. `current()` is the last snapshot this stream returned, `latest()` the newest one, and `changed()` waits for the next             |
| `EntityId`        | `Uuid(Uuid)` for Integration API records, `Legacy(String)` for Session API records                                                             |
| `AuthCredentials` | `ApiKey`, `Credentials`, `Hybrid`, or `Cloud`                                                                                                  |
| `CoreError`       | What `Controller` methods return. The direct clients return the lower-level `Error`, whose `is_transient()` says whether a retry is worthwhile |

[docs.rs/unifly-api](https://docs.rs/unifly-api) has every type and method.

## Migrating

Each section covers the breaking changes of one release. Work through every one between your version and the one you are moving to.

### To 0.18

- `enabled` is an `Option<bool>` in `CreateSiteToSiteVpnRequest`, `CreateRemoteAccessVpnServerRequest`, and `CreateVpnClientProfileRequest`, and in the updates that share those types. `None` turns a new VPN on and leaves an existing one as it is.
- `UpdateWireGuardPeerRequest` is a type of its own instead of an alias. Its `preshared_key` is optional: `None` keeps the stored one, and an empty string removes it.
- `CreateFirewallPolicyRequest` and `UpdateFirewallPolicyRequest` gain `protocol`. `None` means any protocol for a new policy and no change for an existing one.
- The `body` of `Error::Deserialization` is a `SecretString`, since an answer can hold a VPN key. Call `expose_secret()` to read it.
- Struct literals need the new fields of `Alarm` (`client_mac`, `ssid`), `DeviceStats` (`uplink_measured_at`), `DnsPolicy` (`enabled`, `priority`, `server_domain`, `service`, `protocol`, `port`, `weight`), and `SessionClientEntry` (the wired counters and the live rates).
- `CreateNetworkRequest` and the create and update requests for WiFi, DNS, NAT, traffic lists, zones, and groups refuse unknown keys when you deserialize them.

### To 0.17

ACL requests, firewall filter edits, and timestamps changed. The [crate README](https://github.com/hyperb1iss/unifly/blob/main/crates/unifly-api/README.md#migrating-from-016) has the full guide.

### To 0.16

- `UpdateNetworkRequest` gains `ipv6_wan_id`. Leave it `None` to use the site's only delegating WAN.
- `Client` gains `link_last_observed_at`, and the Integration API's `ClientResponse` gains `uplink_device_id`. Use `None` for unknown values when you build either type.

### To 0.14

- `hidden`, `client_isolation`, `band_steering`, `mlo_enabled`, and `fast_roaming` on `WifiBroadcast` are `Option<bool>`. They stay `None` until the broadcast's detail is read, because the controller's list does not carry them.
- `FirewallPolicyPatch` loses `enabled`. Enable or disable a policy with a full `UpdateFirewallPolicyRequest`.
- `IntegrationClient::delete_network` takes a `force` argument.
- `Command::SetClientFixedIp` takes an optional `network_id`. `None` picks the network whose subnet holds the address.
- Struct literals need the new `EventHistoryQuery::until`, `DhcpConfig::relay_servers`, `AclRuleResponse::extra`, and `AclRuleCreateUpdate::extra` fields.
- `ConnectionState::Reconnecting` can appear on a connected controller, from the second failed refresh in a row. The clients stay installed and commands still run.

### To 0.13

- **NAT.** Five Integration methods for the unsupported `firewall/nat` route are gone. Use the Session client's `list_nat_rules`, `create_nat_rule`, `update_nat_rule`, and `delete_nat_rule`, or the matching controller commands. To read one rule, pick it out of the list by ID.
- **Sites.** `SessionClient::create_site(name)` and `Command::CreateSite { name }` take one display name, and the controller generates the internal reference. Deletion accepts an internal reference or a Session site ID. An Integration site UUID is a different identifier and works for neither.
- **Networks.** `CreateNetworkRequest` gains `device_id`: the owning switch's Integration UUID for a switch-managed network, `None` otherwise. Gateway- and switch-managed networks need an IPv4 host and prefix in `subnet`, even with DHCP off. DHCP needs both range bounds, in ascending order.
- **Statistics.** Network 11 reports return the controller's native buckets, partial ones included. Divide by each bucket's `duration` (milliseconds) to get a rate. `daily` means 8-hour buckets on Network 11. `get_device_stats_in_range` and `get_client_stats_in_range` take explicit Unix-millisecond bounds.
- **Events.** `Event::ssid` carries the wireless name. If you redact event messages, map this field before you replace SSID text in the message.
- **Firewall filters.** The source and destination filter enums gain VPN server, site-to-site tunnel, and IPv6 interface-identifier variants, so exhaustive matches need new arms. A policy update is rejected when it would lose a filter the library cannot represent: replace that filter explicitly, or use a policy patch for the fields it supports. A MAC selector nested in a network or IP-address filter is a single string; a standalone MAC-address filter keeps its list. Domain and IP-range filters serialize as `DOMAINS` and `IP_ADDRESS_RANGE`.

### To 0.11

- `SessionDevice`, `SessionClientEntry`, and `SessionUserEntry` lose their flattened `extra` map. Call `SessionClient::get_device_raw` for the full device record.
- `ControllerConfig` gains `totp_provider`, a closure that returns a current TOTP code for each login. Set it to `None` or use `..Default::default()`.
- WebSocket connections take a `CookieProvider` closure in place of a fixed cookie string.

### To 0.10

Converting a raw Integration DNS response into a `DnsPolicy` can fail. `TryFrom` replaces the old `From` impl and returns `UnrecognizedDnsRecordType`, with the offending token, for a record type the library does not model:

```rust
use unifly_api::integration_types::DnsPolicyResponse;
use unifly_api::model::DnsPolicy;
use unifly_api::model::dns::UnrecognizedDnsRecordType;

fn convert(response: DnsPolicyResponse) -> Result<DnsPolicy, UnrecognizedDnsRecordType> {
    DnsPolicy::try_from(response)
}
```

## Next Steps

- [Architecture Overview](@/architecture/_index.md): how the crates fit together
- [Data Flow](@/architecture/data-flow.md): connection lifecycle and DataStore design
- [API Surface](@/architecture/api-surface.md): Integration API vs Session API endpoints
