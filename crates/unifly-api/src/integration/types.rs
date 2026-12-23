//! Integration API response types for the UniFi Network Integration API (v11.1.61).
//!
//! All types match the JSON responses from `/integration/v1/` endpoints.
//! Field names use camelCase via `#[serde(rename_all = "camelCase")]`.

mod common;
mod guests;
pub use guests::{GuestAuthorization, GuestEndResult, GuestPassword, GuestUsage, HotspotGuest};
mod inventory;
mod network;
mod policy;
mod reference;
mod switching;

pub use common::{ApplicationInfoResponse, ErrorResponse, Page, SiteResponse};
pub use inventory::{
    ClientActionRequest, ClientActionResponse, ClientDetailsResponse, ClientResponse,
    DeviceActionRequest, DeviceAdoptionRequest, DeviceDetailsResponse, DeviceResponse,
    DeviceStatisticsResponse, DeviceTagResponse, PendingDeviceResponse, PortActionRequest,
};
pub use network::{
    NetworkCreateUpdate, NetworkDetailsResponse, NetworkReferencesResponse, NetworkResponse,
    WifiBroadcastCreateUpdate, WifiBroadcastDetailsResponse, WifiBroadcastResponse,
};
pub use policy::{
    AclRuleCreateUpdate, AclRuleOrdering, AclRuleResponse, ApplicationCategoryFilter,
    ApplicationFilter, DestTrafficFilter, DnsPolicyCreateUpdate, DnsPolicyResponse, DomainFilter,
    FirewallPolicyCreateUpdate, FirewallPolicyDestination, FirewallPolicyOrdering,
    FirewallPolicyOrderingEnvelope, FirewallPolicyPatch, FirewallPolicyResponse,
    FirewallPolicySource, FirewallZoneCreateUpdate, FirewallZoneResponse, IpAddressFilter,
    IpAddressItem, Ipv6IidFilter, MacAddressFilter, NatPolicyCreateUpdate, NatPolicyResponse,
    NetworkFilter, PortFilter, PortItem, RegionFilter, SiteToSiteVpnTunnelFilter,
    SourceTrafficFilter, TrafficMatchingListCreateUpdate, TrafficMatchingListResponse,
    VoucherCreateRequest, VoucherCreationResult, VoucherDeletionResults, VoucherResponse,
    VpnServerFilter,
};
pub use reference::{
    CountryResponse, DpiApplicationResponse, DpiCategoryResponse, RadiusProfileResponse,
    VpnServerResponse, VpnTunnelResponse, WanResponse,
};

pub use switching::{
    LagConfiguration, LagMember, LagResponse, McLag, McLagDomainResponse, McLagPeer, McLagPeerRole,
    SwitchStackLag, SwitchStackLagMember, SwitchStackResponse, SwitchStackUnit,
    SwitchStackUnitRole,
};
