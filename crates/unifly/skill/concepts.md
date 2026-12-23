# Access, configuration, identifiers, and raw data

The core guide (`unifly skill`) has the auth summary, JSON field names, and exit
codes. This topic covers what sits behind them.

## Which API answers

- **Integration API** (needs an API key): networks, WiFi configuration, firewall
  policies and zones, ACLs, DNS, traffic lists, vouchers, WANs, and the VPN server
  and tunnel lists.
- **Session HTTP** (needs a password, or an API key on UniFi OS): events, alarms,
  health, stats, NAT, firewall groups, switch port settings, DHCP reservations,
  site settings, backups, admins, WiFi and client diagnostics, and every other VPN
  command.
- **Live events** (needs a password): `events watch`.
- **Site Manager** (needs its own API key): everything under `cloud`.

A self-hosted controller, unlike UniFi OS, may refuse an API key on Session
routes. A cloud profile reaches the Integration API through the connector and has
no Session access at all, so `system health` cannot test a cloud connection; use
`devices list`.

With only the Integration API, client and device records arrive without wireless
detail, bandwidth, or uplinks. Those fields are `null`: unknown, not zero.

`doctor -o json` reports `status` (`ok`, `partial`, or `failed`), a `capabilities`
map (`integration`, `session_http`, `live_event_cookie`, `cloud_identity`), and
one entry per check. `partial` still exits 0, so read the capability you need. A
`null` capability was not tested.

## Configuration and credentials

Configuration lives at `~/.config/unifly/config.toml` on Linux and macOS, and
`%APPDATA%\unifly\config\config.toml` on Windows. `unifly skill examples
config.toml` prints a template. `config show` masks API keys, passwords, and
`totp_command` arguments in every output format. It shows the file only, not the
flags or environment variables that override it.

A value resolves from its flag or environment variable, then the profile, then
`[defaults]`, then the built-in fallback (30-second timeout, TLS verified).
`[defaults]` also sets `output` and `color`, so a script that omits `-o` may not
get a table.
Three cases differ:

- A `username` in the profile wins over `UNIFI_USERNAME`.
- `UNIFI_PASSWORD` wins over the profile and the keyring.
- An `api_key` or `password` written in the profile wins over its keyring entry.

Connection variables start with `UNIFI_`: `UNIFI_PROFILE`, `UNIFI_URL`,
`UNIFI_SITE`, `UNIFI_API_KEY`, `UNIFI_USERNAME`, `UNIFI_PASSWORD`,
`UNIFI_HOST_ID`, `UNIFI_TIMEOUT`, and `UNIFI_INSECURE`. A `UNIFLY_` variable
only affects display, update checks, or installation.

Keep TLS verification on and set `ca_cert` for a private CA. A profile's
`ca_cert` overrides an inherited `defaults.insecure = true`, and
`--insecure=false` overrides both.

`unifly config set-password PROFILE` stores the profile's API key or password in the OS keyring. For
MFA, set the profile's `totp_command` to an argv array that prints a code, such
as `["op", "item", "get", "UniFi", "--otp"]`; it runs at every login, without a
shell and with a 10-second limit. A code from `UNIFI_TOTP` or `totp_env` works
for one login only. After a password change, `--no-cache` skips the saved session
cookie.

## Identifiers

Integration records use UUIDs, and Session records use 24-character hex IDs. One
network has one of each, and they are not interchangeable. `networks list` prints
the UUID; `devices ports` prints the Session ID in `native_network_id`. Match the
two by network name or VLAN.

A lookup tries the record ID first. After that, the spelling decides: an IP
matches only IPs, a MAC (any separator or case) only MACs, and anything else only
names. A record named `10.0.0.5` therefore answers only to its ID. Two matches exit
2 and list both IDs, so use IDs in scripts. Device commands, `clients diagnose`,
and `clients roams` pass an unknown MAC on to the controller. `clients wifi` does
the same with an unknown IPv4 address.

Local `--filter` expressions run against the JSON field names, reach nested fields
(`wireless.ssid.eq('Guest')`), and ignore case. They support no `and`, `or`, or
numeric comparison; use jq for those. A malformed expression exits 2.

Named lists sort by name. Firewall policies sort by zone pair and `index`, ACL and
NAT rules by index, and events and vouchers newest first. `--offset` pages
therefore never overlap.

## Output

`-o json-compact` prints the whole result on one line; use `jq -c '.[]'` for one
record per line. `events watch` prints one JSON object per line. `stats` and `api`
print JSON for table and plain output too. `-q` suppresses the result as well as
messages, so never combine it with output you need. Truncation notices and
confirmations go to stderr; keep it separate from the JSON.

Every typed key is present on every record, with `null` when unknown, except in
`wifi get`, `stats` rows, and firewall filters, which omit what they lack.

`system health` returns one record per subsystem (`wan`, `www`, `wlan`, `lan`,
`vpn`), with the ISP, speed test, and AP counts under `extra`.

## Stats rows

`stats` rows come through as the controller sends them: hyphenated keys, `time` in
epoch milliseconds, and no key at all for a value the controller did not report.

- `stats site`: `time`, `bytes`, `num_sta`, `wlan-num_sta`, `lan-num_sta`.
- `stats gateway`: `time`, `bytes`, `wan-tx_bytes`, `wan-rx_bytes`,
  `lan-tx_bytes`, `lan-rx_bytes`.
- `stats device`, `stats client`: whatever `--attrs` names. Read one row first.
- `stats dpi`: the shape depends on the endpoint that answered. Read it first.

Byte counts cover the whole bucket, so divide by its length for a rate:
`jq '.[-1]["wan-rx_bytes"] * 8 / 300 / 1e6'` gives Mbps for a `5m` row. Network 11
rows also carry the bucket's actual `duration` in milliseconds. `--attrs` replaces
the default set, so include `time`.

## Raw API

Use `unifly api PATH` only when no typed command fits. The path starts after the
controller's own prefix, and the profile's site is never filled in:

```text
api/s/SITE/stat/device                       Session, {meta, data} envelope
v2/api/site/SITE/...                         Session, plain JSON
integration/v1/sites/SITE_UUID/clients       Integration, paged JSON
```

`integration/` paths use the API key and work through the cloud connector. Every
other path needs Session HTTP. `SITE` is the short site name (`internal_name` in
`sites list`). `-m post --data '{...}'` writes at once, with no preview and no
prompt. CSRF tokens are handled for you. Answers come back as the controller sent
them, unmasked: `rest/networkconf`, `rest/wlanconf`, and `get/setting` hold keys
and passphrases, so pick the fields you need with `jq` and never print those whole.

`stat/rogueap` takes epoch seconds. `stat/current-channel` is a regulatory table,
not live radio state.
