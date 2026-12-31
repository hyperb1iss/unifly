# Roadmap

What unifly cannot do yet, what comes next, and what is not planned. The [changelog](CHANGELOG.md) lists what has shipped.

Want something here sooner, or something that is missing? [Open an issue](https://github.com/hyperb1iss/unifly/issues).

## Known Limits

### Controller access

- **Live events need a password.** An API key covers reads and writes on UniFi OS, including most of the Session API, but the event WebSocket only accepts a login. `events watch` needs a `hybrid` or `session` profile.
- **Cloud profiles reach the Integration API only.** Site Manager does not proxy the Session API, so statistics, events, NAT, switch ports, and site settings need a direct connection to the console.
- **The Session API is undocumented.** Ubiquiti can change it in any release. unifly asks the controller which generation of a route it has where two are known, and reports an error for anything it does not recognize.
- **CI runs against Network 10.0 only.** The end-to-end suite uses a simulated controller, which has no Integration API key and no Network 11 release. Those paths rely on mock servers and on tests against the published API specifications.

### Features

- **Backups cannot be restored.** `system backup` creates, lists, downloads, and deletes. Restoring a file still happens in the UniFi console.
- **Previews cover some writes.** `--dry-run` works on `devices port-set` and on updates to networks and WiFi. ACL rules and firewall policies support create and update previews. NAT, DNS and VPN have no preview.
- **Dependency checks cover some records.** `refs` answers "what uses this?" for networks, firewall zones, and traffic lists. WiFi networks and firewall groups have no equivalent.
- **VPN writes are lightly tested.** Creating and updating VPN servers, tunnels, clients, and peers has less automated coverage than the rest of the CLI. Check the result in the console.
- **Some lists can be partial.** DNS, ACL, firewall, NAT, voucher, and traffic-list commands fail when the controller refuses or cuts short a read. Other commands use what they could load and print a warning on stderr, so scripts should not discard stderr.

### Performance

- **Refreshes run in sequence.** A refresh reads the Integration API, then the Session API, so a slow controller delays both.
- **Writes run one at a time.** A slow command holds up the ones behind it.

### Library and packages

- **`unifly-api` accepts any TLS certificate by default.** Set `TlsVerification` or `TlsMode` yourself when you build on the library. The CLI and TUI verify certificates unless told not to.
- **The AUR source package is behind.** `unifly-bin` follows every release. The separately maintained `unifly` source package does not.

## Next

In priority order.

1. **Open the worst site first.** A fleet view in the TUI that ranks Site Manager sites by packet loss, latency, and offline devices, and opens one without changing the saved default. The `unifly cloud` commands already read this data.
2. **Finish dependency checks.** `refs` for WiFi networks and firewall groups, to run before a delete. An incomplete scan must say so and never read as safe.
3. **Firmware inventory.** One command that shows the current version of every device and which have an update. The TUI already filters to devices with updates.
4. **WiFi recommendations with evidence.** Turn the neighbor, channel, roam, and experience data into specific suggestions, each one showing the readings behind it.
5. **Backup restore.** It ships once it has been tested end to end against a disposable console, recovery from a failed restore included.

## Later

Ideas without a commitment.

- **Staged firmware upgrades**: roll an update out in waves and stop on a failure
- **Traffic flows**: per-connection history from the controller's flow log
- **QoS and traffic routes** beyond the app blocks and speed limits in `traffic-rules`
- **Batch operations**: one change across many devices or networks, such as restarting every access point of a model
- **Topology export**: GraphML or DOT from `topology`
- **Console diagnostics**: CPU, memory, disk, and service state
- **Config migration**: upgrade a config file when a profile field changes shape

## Not Planned

- **An MCP server.** [`unifly skill`](https://hyperb1iss.github.io/unifly/guide/agents/) gives agents guidance that matches the installed version, and any agent with a shell can run the CLI. A second agent surface would need its own upkeep.

## Controller Compatibility Notes

What we know about undocumented routes, for anyone working on the items above. Measured on Network 10.6.109 in November 2026 unless marked as reported by a third party. [unpoller](https://github.com/unpoller/unifi) and [unifi-mcp](https://github.com/sirkirby/unifi-mcp) are the other useful references.

### Site policy writes

- Network 10.0.162 and 11.0.99 accepted `POST v2/api/site/{site}/content-filtering/create`. Use `ADVERTISEMENT` for ad blocking. The collection itself answers GET. On 10.6.109 a UX7 owner reported that legacy ad-blocking fields on `rest/setting/ips` returned success and disappeared on readback.
- Network 11.0.99 listed classic traffic rules but rejected creates with HTTP 501. Network objects use a separate inventory. Network 10.0.162 accepted classic writes.
- On 11.0.99 mDNS scope uses `global/config/network`. A settings write can save the service list while ignoring network scope.

### Classic routes

| Route                          | Status on 10.6.109                                                                            | What unifly does                                                                      |
| ------------------------------ | --------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| `GET stat/event`               | 404, also on 10.2.105 and 10.6.106                                                            | Reads `system-log/all`, and pages this route by `POST` when that one is a 404         |
| `GET stat/alarm`               | 404                                                                                           | Reads `system-log/critical`, with the same fallback                                   |
| `GET stat/report/*`            | Works. [Reported empty on Network 11](https://github.com/sirkirby/unifi-mcp/issues/926)       | Asks `stats/source`, then reads `stats/series` on Network 11, or this route by `POST` |
| `GET stat/device`              | Works. [Reported to lose `stat` on 11.0.81](https://github.com/unpoller/unpoller/issues/1104) | Does not read `stat`                                                                  |
| `GET stat/ips/event`           | Reported 404                                                                                  | Does not call it                                                                      |
| `GET stat/sta`, `stat/sysinfo` | Work                                                                                          | Reads them                                                                            |

### System log

- `POST v2/api/site/{site}/system-log/all` takes `timestampFrom` and `timestampTo` in epoch milliseconds, `pageNumber` from 0, and `pageSize`. It also accepts `categories`, `severities`, and `searchText`.
- Rows carry the categories `SECURITY`, `CLIENT_DEVICES`, `UNIFI_DEVICES`, and `AUDIT`. Asking for `MONITORING` or `SYSTEM` returns 400.
- Firewall blocks dominate: 12,339 of 12,920 rows over 7 days were `SECURITY`, nearly all of them blocks. Filter on the `SECURITY_FIREWALL` subcategory, because intrusion alerts share the category.
- Some rows have no `message`. Fill the `{PARAM}` placeholders in `message_raw` from `parameters`.
- `device-alert`, `admin-activity`, `client-alert`, `update-alert`, and `threat-alert` return the same paged envelope, though `admin-activity` rows have their own shape. `critical` returns a bare list. `triggers`, `monitor`, and `vpn` are 404.

### Statistics and flows

- `v2/api/stats/source` answers for the whole controller: `LEGACY` on 10.6.109, `MODERN` on Network 11.
- The modern statistics routes are reported to need a Full Admin account. View-only accounts get 403.
- Upgrading to Network 11 is reported to discard statistics history. This is unconfirmed.
- `POST v2/api/site/{site}/traffic-flows` is reported to return at most 50 flows per request on 10.6.109. unifly does not call it yet.
