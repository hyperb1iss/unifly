---
description: Read-only UniFi health check covering devices, WANs, alarms, and recent faults
argument-hint: "[profile]"
allowed-tools: Bash(unifly skill:*)
---

# UniFi status check

Report the health of the UniFi network. Profile to use, if one is named here:
"$ARGUMENTS". Pass it as `-p` on every command, or leave `-p` out to use the
configured default. Change nothing.

1. Run `unifly skill`. That page has every command and field name this check
   needs. If `skill` is an unknown command, tell the user to update unifly and
   work from `unifly --help`.
2. Save `devices list --all`, `clients list --all`, `wans list`, `alarms list`,
   and `system health` as JSON, and `events list --within 24 --limit 1000`. When
   one fails, note its exit status and carry on: a cloud profile cannot run the
   ones that need a Session.
3. For anything unhealthy, find when it started and what depends on it. The guide's
   `workflows` topic has the outage recipe.

Lead with one sentence: healthy, or what is wrong. Then list each fault with its
start time, evidence, and effect, worst first. Give device counts by state, the
client count, and WAN state in one line. End with the checks that could not run.
If the output says demo mode, say the data is fictional.
