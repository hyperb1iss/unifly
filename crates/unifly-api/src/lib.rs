//! Async Rust client, reactive data layer, and domain model for UniFi
//! controller APIs.
//!
//! Start with [`Controller`]: it logs in, merges the controller's two local
//! APIs into one model, keeps it fresh in the background, and routes writes.
//! Use the clients under it for direct access to single endpoints.
//!
//! ```no_run
//! use secrecy::SecretString;
//! use unifly_api::{AuthCredentials, Controller, ControllerConfig, TlsVerification};
//!
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! let controller = Controller::new(ControllerConfig {
//!     url: "https://192.168.1.1".parse()?,
//!     auth: AuthCredentials::ApiKey(SecretString::from("your-api-key")),
//!     tls: TlsVerification::DangerAcceptInvalid,
//!     ..Default::default()
//! });
//! controller.connect().await?;
//! println!("{} devices", controller.devices_snapshot().len());
//! controller.disconnect().await;
//! # Ok(())
//! # }
//! ```
//!
//! ## Transport layer
//!
//! - **Integration API** ([`IntegrationClient`]): the documented REST interface,
//!   authenticated with an `X-API-KEY` header. Primary surface for reading and
//!   writing devices, clients, networks, WiFi, firewall rules, and other managed
//!   entities.
//!
//! - **Session API** ([`SessionClient`]): UniFi's internal `/api/` and `/v2/api/`
//!   surface, authenticated by session cookie + CSRF (username/password login) or
//!   by the API key on UniFi OS. Covers what the Integration API does not:
//!   events, statistics, admin users, DPI data, NAT, switch ports, site settings,
//!   and real-time WebSocket events (the WebSocket always needs the cookie).
//!
//! - **Site Manager API** ([`SiteManagerClient`]): Ubiquiti's cloud API for every
//!   console on an account.
//!
//! The clients share a [`TransportConfig`] with a timeout and a [`TlsMode`]:
//! system CA, custom PEM, or accept-any for self-signed controllers. **The
//! default accepts any certificate**; choose [`TlsMode::System`] or
//! [`TlsMode::CustomCa`] when the controller has one you can verify.
//!
//! ## Domain layer
//!
//! - [`Controller`]: connection lifecycle, background refresh, and command routing.
//!
//! - [`DataStore`]: reactive storage built on `DashMap` and `watch` channels.
//!
//! - [`EntityStream`]: a subscription to one collection, with the current
//!   snapshot and a wait for the next change.
//!
//! - [`model`]: canonical types (`Device`, `Client`, `Network`, `FirewallPolicy`,
//!   `Event`, and more). [`EntityId`] holds either API's identifier.
//!
//! ## Features
//!
//! - `demo` (off by default): `Controller::demo`, a synthetic offline fleet for
//!   tests and examples.

// ── Transport layer ──────────────────────────────────────────────
pub mod auth;
pub mod error;
pub mod integration;
pub mod session;
pub mod site_manager;
pub mod transport;
pub mod websocket;

// ── Domain layer ─────────────────────────────────────────────────
pub mod command;
pub mod config;
pub mod controller;
pub mod convert;
pub mod core_error;
#[cfg(feature = "demo")]
pub mod demo;
pub mod model;
pub mod store;
pub mod stream;

// ── Transport re-exports ─────────────────────────────────────────
pub use auth::{AuthStrategy, ControllerPlatform, Credentials};
pub use error::Error;
pub use integration::IntegrationClient;
pub use integration::types as integration_types;
pub use jiff::{SignedDuration, Timestamp};
pub use session::models as session_models;
pub use session::{SessionClient, TotpProvider};
pub use site_manager::SiteManagerClient;
pub use site_manager::types as site_manager_types;
pub use transport::{TlsMode, TransportConfig};

// ── Domain re-exports ────────────────────────────────────────────
pub use command::requests::*;
pub use command::{ChangePreview, Command, CommandResult};
pub use config::{AuthCredentials, ControllerConfig, TlsVerification};
pub use controller::{
    ApplyPortsSummary, ConnectionState, Controller, EventHistoryQuery, PortProfileUpdate,
};
pub use core_error::{CoreError, SiteHint};
#[cfg(feature = "demo")]
pub use demo::{DEFAULT_DEMO_SEED, DemoFleetOptions};
pub use store::DataStore;
pub use stream::EntityStream;

pub use model::{
    AclRule, Admin, Alarm, Client, ClientType, Country, Device, DeviceState, DeviceType,
    DpiApplication, DpiCategory, EntityId, Event, EventCategory, EventSeverity, FirewallGroup,
    FirewallGroupType, FirewallPolicy, FirewallZone, HealthSummary, IpsecSa, MacAddress,
    MagicSiteToSiteVpnConfig, NatPolicy, NatType, Network, PoeMode, PortMode, PortProfile,
    PortSpeedSetting, PortState, RadiusProfile, RemoteAccessVpnServer, Site, SiteToSiteVpn,
    StpState, SysInfo, SystemInfo, TrafficMatchingList, UplinkMedium, VpnClientConnection,
    VpnClientProfile, VpnInventory, VpnServer, VpnSetting, VpnTunnel, WanInterface, WireGuardPeer,
};
