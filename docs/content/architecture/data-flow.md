+++
title = "Data Flow"
description = "Connection lifecycle, reactive DataStore, and WebSocket subscriptions"
weight = 2
+++

## Connection Lifecycle

This is a hybrid profile (API key plus login) in the TUI:

{% <mermaid> %}
sequenceDiagram
participant App
participant Controller
participant IntegrationAPI
participant SessionAPI
participant WebSocket
participant DataStore

    App->>Controller: connect()
    Controller->>SessionAPI: Detect the platform
    Controller->>IntegrationAPI: Resolve the site (API key)
    Controller->>SessionAPI: Log in (cookie + CSRF)
    Controller->>IntegrationAPI: Fetch devices, clients, networks, policies...
    Controller->>SessionAPI: Fetch live fields, health, events, NAT, groups
    Controller->>DataStore: Merge and apply one snapshot
    Controller->>Controller: Start command processor and refresh task
    Controller->>WebSocket: Open the event stream

    loop Every 10 seconds in the TUI
        Controller->>IntegrationAPI: Refresh
        Controller->>SessionAPI: Refresh
        Controller->>DataStore: Apply
        DataStore-->>App: watch channels fire
    end

    loop As frames arrive
        WebSocket-->>App: Events, broadcast at once
        WebSocket-->>DataStore: Device statistics, applied once a second
    end

{% </mermaid> %}

The auth mode decides which parts run:

| Auth mode   | Integration API       | Session API   | Between refreshes                   |
| ----------- | --------------------- | ------------- | ----------------------------------- |
| **API key** | Yes                   | With the key  | Nothing                             |
| **Session** | No                    | With a cookie | WebSocket                           |
| **Hybrid**  | Yes                   | With a cookie | WebSocket                           |
| **Cloud**   | Through the connector | No            | Device statistics polled every 30 s |

A cloud profile refreshes every 60 seconds instead of 10. If the login of a hybrid profile fails, the connection carries on with the Integration API and warns about what is missing.

When a refresh fails, the store keeps the data it has. After two failed refreshes in a row the connection state reads `Reconnecting`, and the next one that works sets it back to `Connected`.

## Data Store Architecture

Each collection pairs a `DashMap` with a `tokio::watch` channel:

{% <mermaid> %}
graph LR
subgraph EntityCollection
DM["DashMap<br/><i>Lookup by key</i>"]
WS["watch channel<br/><i>Latest snapshot</i>"]
end

    API["API response"] --> DM
    DM --> WS
    WS --> CLI["CLI (read once)"]
    WS --> TUI["TUI (subscribe)"]

{% </mermaid> %}

- **Writes** update the map, then publish a new snapshot. A refresh batches its writes, so subscribers see one change per collection.
- **CLI reads** call `devices_snapshot()` and its siblings for the latest data.
- **The TUI subscribes** with `devices()` and waits on `changed()`.

## Entity IDs

Records carry a different ID depending on the API they came from:

| API         | ID format       | Example                                | Variant            |
| ----------- | --------------- | -------------------------------------- | ------------------ |
| Integration | UUID            | `a1b2c3d4-e5f6-7890-abcd-ef1234567890` | `EntityId::Uuid`   |
| Session     | ObjectId string | `66a1b2c3d4e5f60718293a4b`             | `EntityId::Legacy` |

The store's own keys are separate from both. Clients and devices are keyed by MAC address, which both APIs report, so their records can be merged. Everything else is keyed by a type prefix and its ID, such as `net:<id>` or `wifi:<id>`.

## CLI vs TUI

| Pattern         | CLI                                                                    | TUI                                    |
| --------------- | ---------------------------------------------------------------------- | -------------------------------------- |
| **Connection**  | `connect_inventory()`, or `connect_lightweight()` for direct API calls | `connect()`                            |
| **Data access** | One snapshot, or one direct request                                    | Subscriptions                          |
| **Refresh**     | None                                                                   | Every 10 seconds, and after each write |
| **Live events** | `events watch` only                                                    | Always, when the profile has a login   |
