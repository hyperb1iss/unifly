+++
title = "AI Agent Skill"
description = "Version-matched UniFi guidance for coding agents"
weight = 9
+++

The installable unifly skill is a discovery stub. It tells an agent to run
`unifly skill`, which prints the guide embedded in the installed binary.
Updating the CLI updates its guide at the same time.

## Install

Install the [unifly binary](@/guide/installation.md) on the machine where the agent
runs, then add the discovery skill for your user:

```bash
unifly skill --install
```

This writes `~/.agents/skills/unifly/SKILL.md`, the shared user skills
directory. Claude Code reads its own directory, so target it with `--claude`
(`$CLAUDE_CONFIG_DIR/skills`, or `~/.claude/skills` by default), or pick any
skills directory with `--dir`:

```bash
unifly skill --install --claude
unifly skill --install --dir ~/work/agent-skills
```

The command works offline without configuration. It prints the installed path
on stdout and its status on stderr (`--quiet` keeps only the path). Running
it again is safe: an identical skill is left alone, and one installed by
`npx skills add` or an earlier release is upgraded in place. Any other
`SKILL.md` at that path, such as a locally edited copy, stays untouched and the
command exits with code 6 unless you pass `--force`. A symlinked skill
directory or `SKILL.md` means something else manages the skill (a checkout, or
`npx skills add` in link mode), so the command reports where the link points
and writes nothing, even with `--force`.

The quick install scripts run this step for you (set `UNIFLY_NO_SKILL=1` to
skip it). `install.sh` skips it when run as root, since that home directory may
belong to someone else. Homebrew and AUR install unifly for every user and cannot write into
your home directory, so they print a reminder instead. After `cargo install`,
run it yourself.

The [skills CLI](https://github.com/vercel-labs/skills) installs the same stub
for many agents at once:

```bash
npx skills add hyperb1iss/unifly
```

For Claude Code, the repository also provides a plugin with the skill, a network
manager agent, and three slash commands:

```text
/plugin marketplace add hyperb1iss/unifly
/plugin install unifly@hyperb1iss
```

Older binaries that do not recognize `unifly skill` need an update before
they can serve the guide. Until then, use the installed binary's `--help` for
syntax rather than assuming current online instructions match its behavior.

## Load Guidance as Needed

```bash
unifly skill
unifly skill commands
unifly skill concepts
unifly skill workflows
unifly skill examples
unifly skill examples switch-ports.jsonc
```

The first page is meant to be enough for most read-only questions. The others load
only when a task reaches them:

| Topic       | What it holds                                                                          |
| ----------- | -------------------------------------------------------------------------------------- |
| (none)      | Which command answers which question, JSON field names, exit codes, access, and safety |
| `workflows` | Recipes for outages, isolation, exposure, port and firewall plans, and monitors        |
| `commands`  | Notes on each command family, mostly about writes, and every command path              |
| `concepts`  | Transports, configuration, credentials, identifiers, stats rows, and raw API paths     |
| `examples`  | Payload templates. Add a name to print one for saving and editing                      |

The command list is generated from the binary's own parser, so it cannot name a
command the installed version lacks.

Every topic works offline without a configured controller. Commands used to
inspect or modify the network still need the appropriate credentials.
Configuration setup uses `unifly config init` locally or
`unifly config cloud-setup` for Site Manager.

A payload that passes unifly's own checks can still be refused by a particular
controller, so an agent should preview where `--dry-run` exists and read every
change back.

## Agent and Slash Commands

The plugin's agent and slash commands load the same guide from the binary:

| Entry point                               | Purpose                                                                |
| ----------------------------------------- | ---------------------------------------------------------------------- |
| Network manager agent                     | Works in its own context, so large JSON stays out of your conversation |
| `/unifly:unifly-status [profile]`         | Health, offline devices, alarms, and recent faults                     |
| `/unifly:unifly-diagnose <name> [detail]` | Why a client or device is slow, dropping, or offline                   |
| `/unifly:unifly-audit [profile]`          | WiFi security, firewall policy, isolation, and internet exposure       |

The slash commands change nothing. Each one reports the checks that the profile's
access could not run, because a failed read is not evidence that something is absent.

## Example Requests

- "Use only the offline demo fleet. Find the offline access point and show the evidence."
- "On the home profile, check whether the IoT VLAN can reach my trusted network. Cite the matching firewall rules in order, flag any missing data, and make no changes."
- "Why did ring-doorbell drop off the WiFi this morning?"
- "Plan port 12 on the core switch as a trunk for a new access point. Show me what would change and apply nothing."
- "Export the switch port configuration so I can review the VLAN assignments."
- "List the consoles visible through my Site Manager profile."

The agent reads the relevant guide topic, inspects state, carries the user's
authorization through the task, and verifies changes afterward.

## Next Steps

- [Quick Start](@/guide/quick-start.md): configure the CLI
- [Authentication](@/guide/authentication.md): choose local or cloud access
- [CLI Commands](@/reference/cli.md): inspect the available operations
