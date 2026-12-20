# Authentication, identifiers, and data contracts

Load `unifly skill commands` for command discovery and `unifly skill workflows`
for examples. The guidance below explains behavior that command help alone
does not establish.

## Choose the transport

| Profile auth mode | Available paths                                                      |
| ----------------- | -------------------------------------------------------------------- |
| `integration`     | Integration API with an API key; Session HTTP also works on UniFi OS |
| `session`         | Session HTTP and WebSocket with username/password                    |
| `hybrid`          | Integration API plus authenticated Session HTTP and WebSocket        |
| `cloud`           | Site Manager fleet API and connector-routed Integration API          |

The Integration API handles networks, WiFi configuration, firewall policies
and zones, DNS, ACLs, traffic lists, vouchers, and VPN server/tunnel views.
Session HTTP handles NAT policies, firewall groups, switch port settings,
DHCP reservations, site settings, VPN configuration and observability,
historical stats, admin, backups, and device operations.

API-key mode on UniFi OS supports most HTTP operations without a password,
including client/device enrichment and WiFi observability. Self-hosted
controllers and other controller variants may need Session authentication
for those routes. Live `events watch` needs a Session cookie; use `session`
or `hybrid`. The TUI can poll without WebSocket access.

Cloud mode has no Session client. Session-only commands and the raw `api`
command cannot use the cloud connector. Fleet commands under `cloud` query
Site Manager directly. Select an Integration read for connector checks and
a fleet read for fleet checks; `system health` requires Session HTTP.

## Configuration and credentials

Configuration lives at `~/.config/unifly/config.toml` on Linux and macOS,
and `%APPDATA%\unifly\config\config.toml` on Windows. Use named profiles with
`-p NAME` or `UNIFI_PROFILE` for multiple controllers. Local setup uses
`unifly config init`; cloud setup uses `unifly config cloud-setup`.

Inspect saved configuration with `unifly config show`. Every output format
masks stored API keys and passwords as `****`, along with the arguments of
a `totp_command`, so JSON output is as safe to read as the table. The
display does not resolve all command-line or environment overrides.
Account for those overrides when checking the actual controller, site, or
credentials.

Connection values generally resolve as flag/environment, profile,
`[defaults]`, then built-in fallback. The timeout fallback is 30 seconds.
A saved username takes precedence over `UNIFI_USERNAME`. For passwords,
`UNIFI_PASSWORD` takes precedence over the profile and keyring.
TLS verification is enabled by default. A profile CA certificate overrides
an inherited `defaults.insecure = true`. The flag `--insecure=false` forces
verification over an insecure profile/default; bare `-k` disables it.

Connection environment variables use `UNIFI_` (for example `UNIFI_URL`,
`UNIFI_API_KEY`, `UNIFI_USERNAME`, `UNIFI_PASSWORD`, `UNIFI_SITE`,
`UNIFI_HOST_ID`, `UNIFI_TIMEOUT`, and `UNIFI_INSECURE`). The insecure
override takes `true`/`false`, `1`/`0`, `yes`/`no`, or `on`/`off`. The theme
variable is `UNIFLY_THEME`.
`UNIFI_DEMO_FLEET` and `UNIFI_DEMO_SEED` switch to the synthetic demo fleet,
which never reads configuration; see `unifly skill commands`.

Store passwords in the OS keyring with `unifly config set-password PROFILE`,
or supply credentials through the configured environment sources. An
explicit profile `password` or `api_key` takes precedence over its keyring
entry. Do not print secrets while inspecting configuration or commands.
For MFA, the best source is a profile `totp_command`: an argv array (no
shell, 10 s limit) that prints the current code, for example
`totp_command = ["op", "item", "get", "UniFi", "--otp"]`. unifly runs it for
every login that needs a code, so long-running sessions such as the TUI
renew themselves when the cookie expires; a locked password manager may
prompt on each retry, about every 30 s while the session stays expired. A
one-off code via `UNIFI_TOTP`, `totp_env`, or the hidden `--totp` flag
serves only the first login and cannot renew a session. With 1Password's
`op read`, append `?attribute=otp` to the reference so it prints the code.
The flag `--no-cache` bypasses cached Session login cookies (useful after
password rotation).

## Identifiers and query scope

Integration records generally use UUIDs; Session records use legacy string
IDs. A network's Integration UUID is not interchangeable with its Session
ID. Devices and clients also have MAC addresses. Inspect the accepted
identifier in command help before composing a pipeline. In particular,
`clients block` expects a MAC, whereas plain list output emits entity IDs.

Commands that target one device, client lookups, and the `get` commands
for networks, WiFi, firewall, NAT, ACL, DNS, traffic lists, and vouchers
try the record ID first. After that the identifier's spelling decides how
it is read: an IP address matches only IP addresses, a MAC (any separator
or case) only MACs, and anything else only display names, compared exactly
but case-insensitively. A MAC- or IP-shaped identifier never falls back to
names, so a record named `10.0.0.5` answers only to its ID. Commands that
take a device MAC pass an unmatched MAC through unchanged; an unmatched IP
or name is not found (exit 4). Two matches fail with exit 2 and list each
candidate's ID instead of guessing, so prefer IDs in scripts that must not
stop. VPN, cloud, and settings commands keep their own IDs and keys.

Client lookup with `clients find` searches name, hostname, IP, and MAC.
The observability commands `clients roams` and `clients wifi` resolve names
and other indirect identifiers against the current client snapshot.
Passing a MAC to `clients roams` or an IPv4 address to `clients wifi`
also reaches clients absent from the snapshot.

List commands using common pagination default to 25 rows. Pass `--all`
when supported to enumerate the available collection. Some commands accept
only `--limit` (including events, alarms, and hotspot lists); consult their
help. A larger display limit cannot recover records missing from the
controller response or current snapshot.

Ordinary list filters run locally against serialized field names and
support one expression: `field.eq('value')`, `field.contains('value')`, or
`field.in('a','b')`. Equality and substring matching ignore case. Boolean
combinators and range comparisons are unsupported. A malformed expression
is a usage error (exit 2). A well-formed expression naming a field the JSON
output lacks matches nothing with exit status zero, so verify field names
before concluding the collection is empty. The filter on `hotspot purge`
instead goes to the controller's Integration filter DSL.

## Output and secret handling

JSON list output is an array; JSON get output is usually an object.
Compact JSON serializes the whole result on one line. Event streaming is
different: each event is a separate JSON line. Quiet mode suppresses normal
output, so do not combine `-q` with commands whose JSON you need to capture.
Dynamic/raw endpoints may retain controller-specific schemas.

Site settings hide nested `x_` credential fields by default. The opt-in
flag `--with-secrets` reveals them. Settings updates merge with existing
values, but replacing arrays can remove hidden credentials. Inspect the
relevant unredacted array privately before replacing it; use
`--allow-secret-removal` only when removing those credentials is intended.
The settings export command always emits JSON.

VPN get/create records redact keys and pre-shared secrets. A redacted
record is not a complete backup or a ready-to-replay secret-bearing
payload. Restore required secret fields from an authorized source before
an update. Downloaded VPN configurations can contain credentials; keep
them out of logs and source control.

## JSON field names

Typed records use snake_case keys. The typed records below (every path
except the `report.*` rows) serialize each listed key on every record, with
`null` when the controller did not report a value,
so there is no alternate spelling to fall back on. Some nested structures
omit empty keys instead: firewall policy traffic filters drop an absent
`ports` and an empty `mac_addresses`. For a field not listed here, read one
record's keys (`jq '.[0] | keys'`) rather than guessing. The controller's
wire names, such as `uplink`, `radio_table`, `system_stats`, `datetime`, or
`msg`, do not appear in typed output.

Each line names a record path and its keys; `[]` means each element of an
array. A `device` comes from `devices list`, `get`, or `stats` (one shape);
a `client` from `clients list` or `get`; an `event` from `events list`; an
`alarm` from `alarms list`; `health[]` from `system health`; a `wan` from
`wans list`; and `report.site[]` and `report.gateway[]` rows from
`stats site` and `stats gateway`.

```text
device: id mac ip ipv6_addresses wan_ipv6 name model serial device_type state firmware_version
  firmware_updatable adopted_at last_seen client_count uplink_device_id
  uplink_device_mac uplink_port_idx uplink_medium ports radios stats
device.ports[]: index name state speed_mbps max_speed_mbps connector poe
device.radios[]: frequency_ghz channel channel_width_mhz wlan_standard
  channel_utilization_pct tx_retries_pct
device.stats: uptime_secs cpu_utilization_pct memory_utilization_pct
  load_average_1m load_average_5m load_average_15m last_heartbeat
  uplink_bandwidth
device.stats.uplink_bandwidth: tx_bytes_per_sec rx_bytes_per_sec
client: id mac ip ipv6_addresses name hostname client_type connected_at uplink_device_id
  uplink_device_mac switch_port network_id network_name vlan is_guest
  blocked tx_bytes rx_bytes bandwidth os_name device_class use_fixedip
  fixed_ip wireless
client.bandwidth: tx_bytes_per_sec rx_bytes_per_sec
client.wireless: ssid bssid channel frequency_ghz signal_dbm noise_dbm
  satisfaction tx_rate_kbps rx_rate_kbps
event: id timestamp category severity event_type raw_key message
  device_mac client_mac site_id
alarm: id timestamp category severity message archived device_mac site_id
health[]: subsystem status num_adopted num_sta tx_bytes_r rx_bytes_r
  latency wan_ip gateways extra
wan: id name ip gateway dns
report.site[]: time bytes num_sta wlan-num_sta lan-num_sta
report.gateway[]: time bytes wan-tx_bytes wan-rx_bytes lan-tx_bytes
  lan-rx_bytes
```

Enum values are PascalCase unless noted. A device's `device_type` is
`Gateway`, `Switch`, `AccessPoint`, or `Other`; its `state` is `Online`,
`Offline`, `Updating`, and so on; `uplink_medium` is lowercase `wired` or
`wireless`. A client's `name` is its alias and `client_type` is `Wired`,
`Wireless`, `Vpn`, `Teleport`, or `Unknown`. Bandwidth fields are bytes per
second. Event and alarm `category` is `Device`, `Client`, `Network`,
`System`, `Admin`, `Firewall`, `Vpn`, or `Unknown`; `severity` is `Info`,
`Warning`, `Error`, or `Critical`; `timestamp` is RFC 3339. An event's
`event_type` is the controller key, such as `EVT_AP_Lost_Contact`, and
`raw_key` repeats it.

`wireless` is `null` for wired clients and may also be `null` when the
controller reported no radio details, as with cloud or Integration-only
access. A non-null `wireless` can still hold `null` members, so treat each
radio field as optional and read `client_type` to tell wired from wireless. Telemetry such as
`bandwidth`, byte counters, and `uplink_device_mac` is likewise `null` when
only the Integration API answered.

Site health is an array with one record per subsystem (`wan`, `www`,
`wlan`, `lan`, `vpn`), not one object with CPU and memory fields. `status`
is `ok` when healthy, and `extra` holds the controller's remaining fields
(ISP, speed test, AP counts).

Stats commands pass report rows through as the controller sends them:
`time` is epoch milliseconds, values keep hyphenated attribute names, and
the report lines above list the default requested attributes. A row omits
any attribute the controller did not report rather than holding `null`, so
check for a key before reading it. `--attrs` replaces the defaults. Device and client report rows carry whichever attributes the request
names, so read one row before parsing. DPI output keeps the shape of
whichever endpoint answered (`by_app` or `by_cat` rows, or a v2
traffic-flow summary), so inspect it before parsing as well.

## Raw API paths and controller quirks

The raw `api` command appends its path after the controller's platform
prefix. It does not add `api/s/<site>/` or replace a site in a literal
path. Use a Session site name for Session paths and the actual Integration
site UUID for Integration paths. Raw results keep controller envelopes;
typed commands may unwrap or transform them.

Session v2 observability endpoints generally return raw JSON rather than
the classic `{meta, data}` envelope. The endpoint `stat/rogueap` uses epoch
seconds. Client-connection logs duplicate the MAC in both URL path and
query parameter. The channel inventory is regulatory data, not a list of
each AP's current radio settings.

An authentication or permissions error does not prove a resource is
missing. Preserve stderr and distinguish missing transport, failed login,
forbidden operation, and TLS failure before changing credentials or
retrying. A write with an uncertain outcome needs a read-back before any
retry, especially for create commands.

Exit status is `0` on success. CLI errors use `1` for general failure, `2`
for usage/validation (a config file that fails to load included) or missing
confirmation, `3` for authentication, `4`
for a missing resource, `5` for unsupported/unimplemented operations, `6`
for conflict, `7` for connection/TLS failure, and `8` for timeout. Preserve
the diagnostic as well as the number: not every controller-side error maps
to a specialized exit code.
