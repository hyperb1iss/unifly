+++
title = "Architecture"
description = "Unifly is a two-crate Rust workspace with a clean dependency chain."
weight = 3
sort_by = "weight"
template = "section.html"
+++

## Crate Map

{% <mermaid> %}
graph TD
UNIFLY["unifly<br/><i>CLI + TUI (single binary)</i>"]
API["unifly-api<br/><i>Library: transport, controller,<br/>data store, domain models</i>"]

    UNIFLY --> API

{% </mermaid> %}

## Design Principles

### Thin Binaries, Fat Library

The `unifly` crate produces a single binary with CLI commands and a `unifly tui` subcommand, gated by feature flags. Both use `unifly-api` for the Controller lifecycle, DataStore, entity models, and API transport. Config files, profiles, and credential storage live in the `unifly` crate: the library is handed a finished `ControllerConfig` and never reads a config file.

### Reactive Data Store

The `DataStore` uses `DashMap` for concurrent lookups and `tokio::watch` channels for updates. The controller fetches in the background, and the TUI subscribes to entity streams and redraws when a collection changes.

### Dual API Transparency

`unifly-api`'s `Controller` routes each request to the API that serves it and normalizes the response, so callers do not pick a backend. When the active auth mode cannot reach the API a call needs, the call fails with an error that names what is missing.

## Key Types

| Type                | Purpose                                                                            |
| ------------------- | ---------------------------------------------------------------------------------- |
| `Controller`        | Main entry point. Clones are cheap and share one connection                        |
| `DataStore`         | Entity storage. `DashMap` for lookups, `watch` channels for updates                |
| `EntityStream<T>`   | Subscription to one collection: `current()`, `latest()`, `changed()`               |
| `EntityId`          | `Uuid(Uuid)` for Integration API records, `Legacy(String)` for Session API records |
| `AuthCredentials`   | Auth mode: `ApiKey`, `Credentials`, `Hybrid`, or `Cloud`                           |
| `SiteManagerClient` | Cloud fleet client for `api.ui.com` (consoles, sites, devices, ISP, SD-WAN)        |

## Next Steps

- [Crate Structure](@/architecture/crates.md): what each crate does
- [Data Flow](@/architecture/data-flow.md): how data moves through the system
- [API Surface](@/architecture/api-surface.md): Integration API vs Session API
