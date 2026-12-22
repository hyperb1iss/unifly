// ── Typed request structs for Command payloads ──
//
// Every Command variant that previously took `serde_json::Value`
// now uses one of these strongly-typed request structs instead.

mod acl;
mod dns;
mod network;
mod policy;
mod ports;
mod traffic;
mod vouchers;
mod vpn;

pub use acl::{
    AclDeviceFilter, AclEndpoint, AclProtocol, CreateAclRuleRequest, UpdateAclRuleRequest,
};
pub use dns::{CreateDnsPolicyRequest, UpdateDnsPolicyRequest};
pub use network::{
    CreateNetworkRequest, CreateWifiBroadcastRequest, DhcpUpdate, UpdateNetworkRequest,
    UpdateWifiBroadcastRequest,
};
pub use policy::{
    CreateFirewallGroupRequest, CreateFirewallPolicyRequest, CreateFirewallZoneRequest,
    CreateNatPolicyRequest, PortSpec, TrafficFilterSpec, UpdateFirewallGroupRequest,
    UpdateFirewallPolicyRequest, UpdateFirewallZoneRequest, UpdateNatPolicyRequest,
};
pub use ports::{ApplyPortEntry, ApplyPortsRequest};
pub use traffic::{CreateTrafficMatchingListRequest, UpdateTrafficMatchingListRequest};
pub use vouchers::CreateVouchersRequest;
pub use vpn::{
    CreateRemoteAccessVpnServerRequest, CreateSiteToSiteVpnRequest, CreateVpnClientProfileRequest,
    CreateWireGuardPeerRequest, UpdateRemoteAccessVpnServerRequest, UpdateSiteToSiteVpnRequest,
    UpdateVpnClientProfileRequest, UpdateWireGuardPeerRequest,
};
