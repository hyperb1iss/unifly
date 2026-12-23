---
description: Find out why a UniFi client or device is slow, dropping, or offline, without changing anything
argument-hint: "<client or device> [what happened]"
allowed-tools: Bash(unifly skill:*)
---

# UniFi diagnosis

Explain this problem on the UniFi network: "$ARGUMENTS". If that is empty, ask which
client or device to look at. Change nothing.

1. Run `unifly skill`. If `skill` is an unknown command, tell the user to update
   unifly and work from `unifly --help`.
2. Identify the target with `clients find` and `devices list --all`. A client that is
   offline may need its MAC.
3. For a client, start from `clients diagnose NAME --since 24h -o json`, then check
   its AP, signal, and switch port at the time of each drop. For a device, follow the
   outage recipe in `unifly skill workflows`.
4. Look for other clients or devices that failed in the same minute. A shared fault
   usually explains more than the one the user noticed.

Answer in this order: the cause, or "not established"; the timeline that supports it,
with times; what else was affected; and the smallest next step, given as a command
or a physical check. Separate what the data shows from what you infer, and list the
sources that were unavailable.
