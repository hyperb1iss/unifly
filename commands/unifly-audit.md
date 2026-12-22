---
description: Read-only audit of UniFi WiFi security, firewall policy, isolation, and internet exposure
argument-hint: "[profile]"
allowed-tools: Bash(unifly skill:*)
---

# UniFi security audit

Audit the configuration of the UniFi network. Profile to use, if one is named here:
"$ARGUMENTS". Pass it as `-p` on every command, or leave `-p` out to use the
configured default. Change nothing.

1. Run `unifly skill`, then `unifly skill workflows` for the isolation and exposure
   recipes. If `skill` is an unknown command, tell the user to update unifly and
   work from `unifly --help`.
2. Save as JSON: `networks list --all`, `firewall zones list --all`,
   `firewall audit`, `acl list --all`, `nat policies list --all`,
   `wifi list --all`, `devices list --all`, and `clients list --all`. Run
   `wifi get` on each SSID for its hidden and client isolation settings.
3. Work through internet exposure, isolation between networks, rule order and
   disabled rules, WiFi security modes, and firmware waiting to be installed.

Judge each finding against how the network is meant to work. Missing logging or
WPA2 support is not a finding on its own, and guest WiFi reaching the internet is
intended. For each finding give the evidence, what it allows, and the exact command
or setting that would fix it. Rank by impact.

Configuration shows intent, not reachability, so say what only a live test would
settle. A failed read means unknown, never "nothing there". List what the profile's
access could not check.
