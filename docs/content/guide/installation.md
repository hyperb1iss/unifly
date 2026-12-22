+++
title = "Installation"
description = "Install unifly via Homebrew, Cargo, AUR, or binary download"
weight = 1
+++

## Quick Install

```bash
# Linux / macOS
curl -fsSL https://raw.githubusercontent.com/hyperb1iss/unifly/main/install.sh | sh
```

```powershell
# Windows
irm https://raw.githubusercontent.com/hyperb1iss/unifly/main/install.ps1 | iex
```

The installer downloads the latest release binary for your platform and installs the [agent skill](@/guide/agents.md) for your user. Set `UNIFLY_NO_SKILL=1` to skip the skill.

- **Linux and macOS**: the binary goes in `/usr/local/bin` if you can write there, otherwise in `~/.local/bin`. Set `INSTALL_DIR` to an existing directory to choose another place. If the directory is not on your `PATH`, the installer prints the line to add to your shell profile.
- **Windows**: the binary goes in `%LOCALAPPDATA%\unifly\bin`, and the installer adds that to your user `PATH`. Open a new terminal to pick it up.

## Supported Platforms

| Platform              | Prebuilt binary | Needs                  |
| --------------------- | --------------- | ---------------------- |
| Linux x86_64          | Yes             | glibc 2.28 or newer    |
| Linux arm64           | Yes             | glibc 2.28 or newer    |
| macOS (Apple Silicon) | Yes             |                        |
| Windows x86_64        | Yes             |                        |
| macOS (Intel)         | No              | `cargo install unifly` |

glibc 2.28 covers Ubuntu 20.04, Debian 10, RHEL 8, and anything newer; `ldd --version` prints yours. Releases from 0.13.0 to 0.17.0 were built on a newer system: their x86_64 binary needs glibc 2.43 and stops with `GLIBC_2.43' not found` on Ubuntu 24.04 and Debian 13, and their arm64 binary needs 2.39. Use a later release or [Cargo](#package-managers) there. Alpine and other musl systems need Cargo too.

## Package Managers

```bash
# Homebrew
brew install hyperb1iss/tap/unifly
```

```bash
# AUR (Arch)
yay -S unifly-bin
```

```bash
# Cargo (Rust 1.94+ and a C compiler)
cargo install unifly
```

## From Source

Install Rust through [rustup](https://rustup.rs/). On Linux, a checkout also needs the `lld` linker (`apt install lld` or `pacman -S lld`).

```bash
git clone https://github.com/hyperb1iss/unifly.git
cd unifly
cargo build --workspace --release
# Binary at target/release/unifly
```

Or install directly from git:

```bash
cargo install --git https://github.com/hyperb1iss/unifly.git unifly
```

For the CLI without the dashboard, add `--no-default-features --features cli` to either `cargo install` command.

## Shell Completions

```bash
# Bash
mkdir -p ~/.local/share/bash-completion/completions
unifly completions bash > ~/.local/share/bash-completion/completions/unifly
```

```bash
# Zsh: needs `fpath+=~/.zfunc` above `compinit` in ~/.zshrc
mkdir -p ~/.zfunc
unifly completions zsh > ~/.zfunc/_unifly
```

```bash
# Fish
mkdir -p ~/.config/fish/completions
unifly completions fish > ~/.config/fish/completions/unifly.fish
```

```powershell
# PowerShell: add this line to $PROFILE to keep it
unifly completions powershell | Out-String | Invoke-Expression
```

## Agent Skill

Coding agents find unifly through a small discovery skill. Package managers
install unifly for every user and cannot write into your home directory, so
after Homebrew, AUR, Cargo, or a manual download, add it yourself:

```bash
unifly skill --install
```

It lands in `~/.agents/skills/unifly/SKILL.md`. See
[AI Agent Skill](@/guide/agents.md) for Claude Code and other directories.

## Verify

```bash
unifly --version
unifly --demo-fleet devices list
```

The demo lists devices on a fictional network, including the offline access point `ap-dock`. No credentials are needed.

## Update checks

Run `unifly check-update` to compare your installed version with the latest stable release on GitHub. The check never installs anything. To upgrade, use your package manager or rerun the installer.

The dashboard and interactive controller commands with table output check in the background. After a successful check, unifly waits 24 hours before checking again. You never have to wait for GitHub. The check uses a separate HTTPS connection and sends no controller details or credentials.

Set `UNIFLY_NO_UPDATE_CHECK=1` to disable automatic checks. You can still run `unifly check-update` manually. Automatic checks skip CI, demo modes, pipelines and offline commands. You can also suppress a check with `--quiet`.

## Next Steps

- [Quick Start](@/guide/quick-start.md) walks you through connecting a local controller or Site Manager.
- [Authentication](@/guide/authentication.md): choose the right auth mode
- [Troubleshooting](@/troubleshooting.md): if something goes wrong
