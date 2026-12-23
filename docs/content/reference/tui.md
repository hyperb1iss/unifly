+++
title = "TUI Dashboard"
description = "11-screen terminal dashboard and network client, with the keys for every screen"
weight = 2
+++

The `unifly tui` subcommand launches a terminal client for your UniFi network. Eleven screens cover live monitoring (bandwidth charts, events, WiFi observability) and day-to-day management: restarting and adopting devices, blocking clients, editing networks, adding DNS records and guest vouchers, toggling and reordering firewall rules, and managing SSIDs.

## Launch

```bash
unifly tui                   # Launch with default profile
unifly tui -p office         # Use a specific profile
unifly tui -k                # Accept self-signed TLS certs
unifly tui -v                # Verbose logging to temp directory
unifly tui --demo-fleet      # Synthetic offline fleet, no controller needed
```

## Screens

Navigate with number keys `1`-`9`, `Tab`/`Shift+Tab`, a click or tap on the tab bar, or `,` for Settings:

| Key | Screen         | When to Use                                                                |
| --- | -------------- | -------------------------------------------------------------------------- |
| `1` | **Dashboard**  | What needs attention, and the state of the whole site. Start here.         |
| `2` | **Devices**    | Inspecting, restarting, upgrading, or adopting a device; switch port work  |
| `3` | **Clients**    | Finding a client, blocking or kicking it, fixed IPs, guest access          |
| `4` | **Networks**   | Reviewing and editing VLANs; local DNS, VPN status, and guest vouchers     |
| `5` | **Firewall**   | Auditing, toggling, deleting, and reordering policies; zones, ACL, and NAT |
| `6` | **Topology**   | Understanding physical network layout, tracing uplink paths                |
| `7` | **Events**     | Troubleshooting from the live feed, older history, and active alarms       |
| `8` | **Stats**      | Historical analysis, bandwidth trends, DPI app breakdown                   |
| `9` | **WiFi**       | AP health, SSID management, channel overlap, client experience, roaming    |
| `,` | **Settings**   | Editing and switching profiles, testing a connection, changing the theme   |
|     | **Onboarding** | Setup wizard, shown when the launch has no profile it can connect with     |

## Key Bindings

Press `?` (or `F1`) on any screen for the keys that work there. The overlay lists the active screen's keys for the mode it is in (list, open detail, form, held policy move) beside the global ones and the navigation every list shares. The status bar offers only the actions that work for the selected row (see Status Bar and Toolbar below). The overlay follows the same rule: it lists `/` only on screens where search filters something, and a description too long for its column wraps onto the next row.

### Global

| Key                                   | Action                                                            |
| ------------------------------------- | ----------------------------------------------------------------- |
| `1`-`9`, `,`                          | Jump to screen, or open Settings                                  |
| `Tab` / `Shift+Tab`                   | Next / previous screen, on every screen                           |
| `j` / `k` / `Up` / `Down`             | Move up / down in a list                                          |
| `g` / `G` / `Home` / `End`            | Jump to top / bottom                                              |
| `Ctrl+d` / `Ctrl+u` / `PgDn` / `PgUp` | Page down / up                                                    |
| `h` / `l` / `Left` / `Right`          | Step the screen's sub-tabs, filter, or period                     |
| `Enter`                               | Open or toggle the detail of the selected row                     |
| `Esc`                                 | Close, unfilter, or go back (order below)                         |
| `Ctrl+k`                              | Jump to anything (see below)                                      |
| `/`                                   | Search (Devices, Clients, Networks, Topology, Events, WiFi)       |
| `y` / `Y`                             | Copy the selection's address / its MAC or ID                      |
| `Ctrl+r`                              | Refresh now, or retry the connection while disconnected           |
| `n`                                   | Notification history                                              |
| `?` / `F1`                            | Help overlay for the screen and mode on show                      |
| `a`                                   | About                                                             |
| `Ctrl+l`                              | Redraw the screen                                                 |
| `q` / `Ctrl+c`                        | Quit. `Ctrl+c` quits from every state, dialogs and forms included |

`Esc` closes one thing per press, innermost first:

1. Whatever the screen has open: a detail panel, a held policy move, the WiFi AP focus, the Topology selection, the Alarms view.
2. A warning or error toast.
3. A kept search filter.
4. The screen itself, going back once to the screen you came from.

On Topology a kept search comes first: `Esc` clears it before it closes the client list or the selection.

While a field has the keyboard (the search bar, a form on the Networks screen, a prompt, Setup, Settings), keys type into it and no shortcut fires, so `q` and digits are text. `?` is text there too, which is why `F1` also opens help. Pasted text goes to that field as one piece, and a newline in it never submits; a paste anywhere else is dropped, so it cannot run as a burst of shortcut keys. A `Ctrl` or `Alt` chord never acts as its plain letter.

While a form is open (on the Networks screen, in Setup, or in Settings), the status bar shows only `F1 help` and `^c quit`, and the help overlay lists only the keys that still work. `Ctrl+r` does nothing there, so a refresh cannot swap the record being edited. Held down anywhere else, `Ctrl+r` is one refresh, not a queue of them.

### Jump to Anything

`Ctrl+k` opens a palette over any screen that has no field open. Type part of a name, an IP, or a MAC, and `Enter` opens the match on its own screen with its detail showing. It finds screens and their sub-tabs, devices, clients, networks, DNS records, VPNs, SSIDs, firewall policies and zones, ACL and NAT rules, and commands. Voucher codes are left out. Names also match by scattered letters (`apgal` finds `ap-gallery`). Addresses match as written, and a MAC matches with or without its separators.

With nothing typed, the palette lists your last four jumps, the screens, and the commands that work everywhere, including **Change the theme**.

| Key                 | Action         |
| ------------------- | -------------- |
| `Up` / `Down`       | Move           |
| `Ctrl+p` / `Ctrl+n` | Move           |
| `PgUp` / `PgDn`     | Move a page    |
| `Enter`             | Open the match |
| `Esc` / `Ctrl+k`    | Close          |

### Copy to the Clipboard

`y` copies what the selected row is reached by and `Y` copies its identifier. A toast shows the text that was copied, except for a voucher's code, which would otherwise stay in the notification history.

| Selected row                   | `y`                             | `Y`                     |
| ------------------------------ | ------------------------------- | ----------------------- |
| Device or client               | IP                              | MAC                     |
| Network                        | Subnet, or its name without one | ID                      |
| DNS record                     | Name                            | What it answers with    |
| VPN                            | Address                         | ID                      |
| Voucher                        | Code                            | ID                      |
| Firewall policy, zone, or rule | Name                            | ID                      |
| SSID                           | Name                            | ID                      |
| WiFi neighbor                  | Name                            | BSSID                   |
| Event or alarm                 | Message                         | MAC, where it names one |

The copy goes through your terminal (OSC 52), so it lands on the machine you sit at, over SSH too. The terminal has to allow it. In tmux, set `set-clipboard on` or `allow-passthrough on`. The terminal never confirms a copy, so a refused one cannot be reported.

In a `--demo` session the copied text is the stand-in on screen, and IDs are not offered.

### Status Bar and Toolbar

The status bar is the last row of the screen and the one place a screen's key hints are drawn. From the left it shows the connection state, then `│`, then the actions the selected row or the screen can take right now, such as `Enter detail  D diagnose  b block  I fixed IP  F forget  y copy` on Clients. While a detail is open, `Esc close` takes the place of `Enter detail`. As many actions as fit are shown, most important first. Against the right edge sit `/ search` on screens that search, `^r retry` while disconnected, `^k jump` from 80 columns, and `? help`, and after them the sponsor button on terminals 100 columns or wider.

Navigation that every list shares (`j`/`k`, `h`/`l`, `g`/`G`, paging) is not in the status bar, and neither are `Ctrl+r` to refresh, `,` for Settings, and `q` to quit. The help overlay lists them all.

The first row inside a list screen is its toolbar. Sub-tabs and filters sit on the left, every tab keeps its width, and the active one is bold and underlined in the accent color. State that describes the view sits against the right edge as a chip that shows its own key, such as `s sort name ↑` on Devices and Clients, and is left out when the row has no room for it. Row counts are in the screen title.

### Mouse and Touch

Tabs, list rows, key hints, dialogs, and dashboard panels take a click, so the TUI runs on a touchscreen kiosk without a keyboard. On a touchscreen, taps work wherever the terminal reports them as mouse clicks.

| Target               | Click or tap                                                                                                                                                                                                                                                                         |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Tabs**             | Switches to the tab: the screen tabs along the bottom, the Devices and Clients filters, the Devices detail tabs, the Networks, Firewall, and WiFi sub-tabs, the Stats periods, and the Events categories                                                                             |
| **Table rows**       | The first tap selects a row, and a second tap does what `Enter` does there: opens a device, client, or event, or toggles the detail on Networks, Firewall, and WiFi                                                                                                                  |
| **Open details**     | A tap on another row moves an open device or client detail to it. The device detail keeps its tab, so stepping from switch to switch stays on their ports. A tap on a port or client row moves its cursor                                                                            |
| **Key hints**        | Every hint with a key is a button that presses it: `R restart`, `Esc close`, and the status bar's `/ search`, `^r retry`, `^k jump`, and `? help`. Toolbar chips that show a key are buttons too: `s sort`, `Space ● live`, `v alarms`. A form hint such as `←/→ pick` is plain text |
| **Dialogs**          | A confirmation takes `y` and `n` taps, and a tap outside it answers no. A prompt cancels on a tap outside it. Help, About, and the notification history close on a tap outside them                                                                                                  |
| **Notifications**    | A tap dismisses the toast                                                                                                                                                                                                                                                            |
| **Dashboard panels** | A tap focuses the panel and opens its screen: WAN Traffic opens Stats, Gateway opens the gateway, Health opens Devices, and Networks, WiFi, Top Clients, and Recent Events open their screens. A tapped problem, access point, or client row opens what it names instead             |
| **Topology**         | A tap selects the device under it, and a second tap opens it on the Devices screen                                                                                                                                                                                                   |
| **Form fields**      | In the forms on the Networks screen a tap focuses a field and flips an on/off field. Settings and Setup fields take taps too                                                                                                                                                         |
| **WiFi AP focus**    | The `focus ap-atrium ✕` chip on the toolbar clears the focus                                                                                                                                                                                                                         |

The wheel moves the selection in lists, and an open device or client detail follows it; over a device's Ports or Clients tab it moves that list instead. On the Dashboard it steps through the problems while the pointer is on them. On Events it moves through the feed, pausing a live feed first when you scroll back. On Topology the wheel scrolls the map, `Ctrl` with the wheel zooms at the pointer, and a drag pans. In the Networks form it steps through the fields. In Settings it scrolls the form, and walks the theme picker when that is open, previewing each theme; a tap outside the picker cancels it.

The TUI captures the mouse, so hold `Shift` while dragging to select text with the terminal.

Typing still needs a keyboard: search, prompts, the forms on the Networks screen, the Settings fields, and the setup wizard.

## Feedback

Everything the TUI does on the controller reports back the same way:

- **Toasts** stack in the bottom-right corner above the tab bar, up to four at a time, clear of the selected row, and wrap long text instead of cutting it. One never replaces another, so an error is not wiped by the success that lands after it. The newest toast is always drawn: when the stack is taller than the screen the older ones give way, and when a fifth arrives the oldest one that is not a warning or an error goes first, never the one that just arrived. Notes and successes clear after 3 seconds, warnings after 8, errors after 10. `Esc` dismisses warnings and errors, and a tap dismisses any toast.
- **Confirmations** come before anything disruptive (a restart, a block, a delete, turning a rule on or off). The dialog names the target and says what yes costs. `y` confirms; `n` or `Esc` cancels. A question longer than the dialog scrolls with the arrows and the page keys, and `y` works once you have reached its end. A key held down since before the dialog opened does not confirm. A question that arrives late, from a check that ran in the background, opens only when nothing else is open. Otherwise it is dropped with a notice to press the key again.
- **Prompts** ask for a single value, such as a fixed IP, a port name, or a passphrase. `Enter` saves and `Esc` cancels. The field takes the line-editing keys and a paste. A passphrase is masked, and `Ctrl+t` shows or hides it. A value that cannot be used reopens the prompt on what you typed, saying what is wrong with it.
- **Progress**: a command shows a progress toast the moment it starts, which goes when its result appears as the newest toast. When the command lands, the TUI fetches the controller's data again, so the screens show the change without waiting for the next poll.
- **Checked results**: where the controller's record can be read back (a firewall rule's switch, an SSID's settings, a port's PoE mode or name, a fixed IP), the result is checked against it. A change the controller accepted but did not apply is reported as such, not as done. If you switch to another controller while a change is running, you hear about it only if it may have failed.
- **History**: `n` opens the last 50 notifications, newest first, with the time each was shown. `Esc` or `n` closes it.

A key that cannot do anything for the selected row says why in a toast (an offline device cannot be restarted, a wired client cannot be kicked, a firmware upgrade needs a controller session this profile lacks) instead of sending a command that would fail. A jump to a device or client that has left the controller says so and stays on the screen you are on.

## Screen Reference

### Dashboard

The dashboard answers one question first: does anything need you? **Needs attention** has the focus when it opens, so `Enter` goes straight to the worst problem.

| Panel               | What It Shows                                                                                                      |
| ------------------- | ------------------------------------------------------------------------------------------------------------------ |
| **Needs attention** | Everything wrong on the site, worst first, one row per problem                                                     |
| **WAN Traffic**     | Mirrored chart (download up, upload down, each on its own scale), live rates, the peak, and how old the data is    |
| **Gateway**         | Model, firmware, uptime, WAN IP, ISP, CPU and memory, last speed test, DNS, and IPv6                               |
| **Health**          | Internet, WiFi, LAN, and VPN, each with its state and load, then device, client, alarm, and firmware totals        |
| **WiFi / APs**      | State, client count, experience, channels, and airtime per access point                                            |
| **Networks**        | VLAN, subnet, and client count per network, with a bar for its share of the site's clients                         |
| **Top Clients**     | The heaviest clients by traffic                                                                                    |
| **Recent Events**   | The latest events, with only warnings and errors in color. Below 26 rows it becomes one line with the latest event |

**Needs attention** lists:

- a failing connection to the controller, and any part of the network the controller reports as failing, with its reason
- devices that are offline, updating, or waiting for adoption
- active alarms
- access points whose clients have poor WiFi (at least three clients averaging under 80%), and devices at 90% CPU or memory
- restarts in the last 10 minutes, and firmware updates that are waiting

One problem gets one row. Devices that are down only because their uplink is down fold into the uplink's row, and an alarm about a device that is already listed is not repeated. `All clear` means that devices, alarms, and health were all read. When something could not be read, the panel says what.

A panel with nothing to show says whether it is still connecting or which access it lacks. A WAN rate that has stopped arriving is not drawn as a flat line: the panel says how old the last one is (`no rate for 47s`), or `not connected`. A list that is cut says how much it leaves out (`+7 more, 2 not online`). The status bar says where `Enter` goes from the focused panel.

| Key                      | Action                                                                                           |
| ------------------------ | ------------------------------------------------------------------------------------------------ |
| `h` `j` `k` `l` / arrows | Move the focus between panels                                                                    |
| `j` / `k`                | In Needs attention, step through the problems first                                              |
| `g` / `G`                | First / last panel                                                                               |
| `Enter`                  | Open the selected problem's device, alarm, or screen; on another panel, the screen it summarizes |
| `S`                      | Run a WAN speed test (asks first)                                                                |

The speed test needs a gateway on the site and a direct controller session. Its result shows on the Gateway panel's `Speed` line about a minute later, as download, upload, and how long ago it ran (`↓2.4G ↑1.9G just now`).

### Devices

The table filters by type and sorts by name, status, clients, traffic, or uptime. The Updates filter carries the count of devices with firmware waiting (`Updates 1`), and the sort shows at the right of the toolbar (`s sort name ↑`). `Enter` opens a detail with a tab per aspect the device has: Overview (identity, uplink, and the CPU, memory, load, and traffic figures), Radios on access points, Clients, and Ports on anything with ports. A gateway's Clients tab lists every client that reaches it, with a Via column naming the switch or access point each one attaches to; other devices list their own. The Ports and Clients tabs have a cursor of their own, with a position such as `port 3 of 24` on the pane's border (`port 9 · 3 of 4` where the port's number and its row differ), so every row is reachable on a short terminal.

Devices waiting for adoption are listed with the adopted ones on profiles that reach the Integration API, so `A` has something to act on.

| Mode                 | Key                | Action                                                            |
| -------------------- | ------------------ | ----------------------------------------------------------------- |
| List                 | `h` / `l`          | Filter (All / Gateways / Switches / APs / Offline / Updates)      |
| List                 | `s` / `r`          | Sort by the next column / reverse the sort                        |
| List                 | `Enter`            | Open the device                                                   |
| List and detail      | `R`                | Restart the device (asks first)                                   |
| List and detail      | `L`                | Locate: flash the LED, and again to stop                          |
| List and detail      | `U`                | Upgrade firmware when an update is waiting (asks first)           |
| List and detail      | `A`                | Adopt a device that is pending adoption (asks first)              |
| List and detail      | `P`                | Provision the device again (asks first)                           |
| List and detail      | `T`                | Run a speed test on a gateway (asks first)                        |
| Detail               | `h` / `l`          | Previous / next detail tab                                        |
| Detail               | `j` / `k`, `g`/`G` | Move through the ports or clients; on other tabs, the next device |
| Detail               | `F`                | Remove the device from the site (asks first)                      |
| Detail               | `Esc`              | Close the detail                                                  |
| Detail (Clients tab) | `Enter`            | Open that client on the Clients screen                            |
| Detail (Ports tab)   | `C`                | Power cycle the selected PoE port (asks first)                    |
| Detail (Ports tab)   | `O`                | Turn the port's PoE off (asks first), or back on as it was        |
| Detail (Ports tab)   | `N`                | Rename the selected port                                          |

The Ports tab shows each port's mode, native network, and tagged networks where the controller has a Session API. The PoE and rename keys write port settings, which need that session too; without one the tab says so in place of the profile columns and the keys are not offered. The tab reads the port settings again on every device refresh, `Ctrl+r` included.

- **PoE**: `O` needs the port's settings, so while they load it asks you to press it again in a moment. Turning PoE back on restores the mode the port had when the TUI last saw it on (passive 24V stays passive 24V) without asking. When that mode was never seen this session, it asks before writing auto.
- **Remove**: `F` on an online device factory resets it, and it has to be adopted again. An offline device is only dropped from the site, and the confirmation says to reset it by hand. A device that is not adopted has nothing to remove.
- **Speed test**: the result of `T` shows on the Dashboard's Gateway panel about a minute later.
- **Access**: `U`, `P`, and `T` need a controller session, and `F` and the port power cycle need the Integration API. On a profile without the one a key needs, the key says so and sends nothing.

### Clients

The table filters by type and sorts by name, signal, traffic, or duration, and the sort shows at the right of the toolbar (`s sort name ↑`). `Enter` opens a detail with the IPv4 address, the first global and unique local IPv6 addresses (with a count of any others), network and VLAN, uplink, connection time, fixed IP, radio link for wireless clients, traffic, and guest and blocked state.

The Link column says what each connection is worth: signal bars and dBm for a wireless client, the switch port's speed for a wired one.

| Mode            | Key       | Action                                                         |
| --------------- | --------- | -------------------------------------------------------------- |
| List            | `h` / `l` | Filter (All / Wireless / Wired / VPN / Guest / Blocked)        |
| List            | `s` / `r` | Sort by the next column / reverse the sort                     |
| List            | `Enter`   | Open the client                                                |
| List and detail | `D`       | Diagnose the selected client                                   |
| List and detail | `b`       | Block the client, or unblock a blocked one (asks first)        |
| List and detail | `x`       | Disconnect a wireless client (asks first)                      |
| List and detail | `I`       | Set the fixed IP; clear the field to remove it                 |
| List and detail | `A`       | Authorize a guest for some minutes, or revoke one (asks first) |
| List and detail | `F`       | Forget the client (asks first)                                 |
| Detail          | `j` / `k` | Previous / next client                                         |
| Detail          | `h` / `l` | Change the filter, which closes the detail                     |
| Detail          | `Esc`     | Close the detail                                               |

- **Blocked** lists the connected clients that are blocked and, with a controller session, the offline ones the controller remembers. An offline row takes `D` to diagnose it, `b` to unblock it and `F` to forget it.
- **Fixed IP**: `I` works on wired and wireless clients. The network is picked from the address, and an address outside every network's subnet changes nothing and says so.
- **Access**: `I`, `A`, and `F` need a controller session. Without one they say so before asking anything.

#### Diagnose a Client

Press `D` in Clients, in WiFi's Clients tab or on a paused event with a client MAC. The view opens with a verdict, such as `Disconnected once in the last 7 days, cause unknown`. Below it are:

- **The connection now**: access point or switch port, network, band, signal, and addresses.
- **Not known**: what the records leave open, including any history the controller would not give.
- **The last 7 days**: roams, connects, and disconnects, newest first, grouped by day in local time.

A terminal 134 columns or wider keeps the facts beside the history while it scrolls.

| Key                 | Action                     |
| ------------------- | -------------------------- |
| `j` / `k`, wheel    | Scroll                     |
| `Ctrl+d` / `Ctrl+u` | Half a page down / up      |
| `g` / `G`           | Top / bottom               |
| `Ctrl+r`            | Read the history again     |
| `y`                 | Copy the client's MAC      |
| `Esc` / `D` / `q`   | Back to the same selection |

The history follows the MAC on this site, even for an offline client. If a station refresh fails, the last readings stay up and **Not known** says when they were taken. A change of access point or switch clears them.

If a device reported an uplink failure within 30 seconds before a disconnect, the view also shows other disconnects on that device in the same interval. The timing alone cannot prove a cause.

Try `unifly --demo-fleet --demo-seed 42 clients diagnose handheld-02 --since 7d` for the same report in the CLI, with UTC times.

### Networks

Four sub-tabs: Networks, DNS, VPN, and Vouchers. `h`/`l` or the arrow keys step between them, and each keeps its own cursor, search, and open detail.

| Sub-tab  | Key             | Action                                         |
| -------- | --------------- | ---------------------------------------------- |
| All      | `h` / `l`       | Previous / next sub-tab                        |
| All      | `/`             | Search this sub-tab                            |
| All      | `Enter` / `Esc` | Show or hide the detail / hide it              |
| Networks | `e` / `c` / `D` | Edit / create / delete a network               |
| DNS      | `E` / `c` / `D` | Turn a record on or off / add one / delete one |
| VPN      | `R`             | Restart a client connection                    |
| Vouchers | `c` / `D`       | Create vouchers / delete one                   |

Deleting, restarting, and turning a record on or off ask first.

#### VLANs

The list shows each network's VLAN, how many clients are on it, its subnet, and how much of its DHCP pool is taken. **Pool** counts only addresses held by clients that are online now, so leases of devices that are away are not in it.

`Enter` shows or hides a detail panel with the network's status, purpose, zone, gateway and subnet, DHCP range, lease, DNS, and IPv6 settings: the mode, the prefix it serves (for prefix delegation, the one the gateway carved from its WAN's delegation), aliases such as a ULA, how hosts get addresses (SLAAC, DHCPv6 and its range), router advertisement priority, and IPv6 DNS servers where they are overridden. A missing address assignment or router advertisement shows as a warning, since hosts then get no address or no default route. A network that relays DHCP to another server reads `Relay` in the DHCP column, and its detail names the servers.

Every form on this screen uses the same keys:

| Key                 | Action                                                                        |
| ------------------- | ----------------------------------------------------------------------------- |
| `Tab` / `Down`      | Next field                                                                    |
| `Shift+Tab` / `Up`  | Previous field                                                                |
| `Space`             | Flip an on/off field, or step through the choices of a field that offers some |
| `Left` / `Right`    | Move in the text, or step through the choices                                 |
| `Home` / `End`      | Start / end of the text                                                       |
| `Ctrl+w` / `Ctrl+u` | Delete a word / delete to the start                                           |
| `Enter`             | Save                                                                          |
| `Esc`               | Close without saving                                                          |

- **The form** creates and edits with the same fields: name, VLAN ID, gateway and prefix, enabled, the DHCP server with its range and DNS servers, isolation, internet access, mDNS forwarding, and IPv6. A network only offers the fields its kind can take, and one whose kind the controller does not report offers name, VLAN ID, and enabled. IPv6 is offered on gateway-managed networks. Turning it on sets up what the controller's own form starts from: a prefix delegated from the WAN the site's other IPv6 networks use, handed out by SLAAC, with router advertisements on. A static prefix, DHCPv6, or a different WAN is set up in the controller's own interface. A validation error sits under the field it is about and moves the focus there.
- **Limits the form checks**: a VLAN ID from 2 to 4009 (the default network keeps VLAN 1), a prefix from /8 to /30, a DHCP range inside the subnet's usable addresses and clear of the gateway's own, and at most four DNS servers, each an IPv4 address.
- **Saving** locks the form while the controller has the draft and closes it once the new values are on screen. A save the controller refuses keeps the form open with your draft and the reason. A save that turns a network off, cuts its internet access, isolates it, or changes its VLAN, addressing, DHCP, or IPv6 lists what changes and asks first. Turning the DHCP server off deletes its range, lease time, and options, turning one on replaces a relay, turning IPv6 off deletes its settings, and turning it on says where its prefix comes from; the form and the confirmation both say so.
- **Deleting** asks the controller what uses the network, and the confirmation names it (`In use by 14 clients, 1 WiFi network`). If you have moved on by the time that check returns, no dialog opens: a toast says to press `D` on the network again. When the check itself fails, the confirmation says the controller refuses the delete if something uses the network. The default network cannot be deleted.

#### DNS

The records the gateway answers itself: A, AAAA, CNAME, MX, TXT, SRV, and domains it forwards to another DNS server. A record that is off is dimmed. The detail names the client that holds a record's address, where one does.

`c` opens a form whose fields follow the record type, and `Left` or `Right` on the type field changes it. It refuses an address of the wrong kind, a name that is not a host name, and a record the site already has. A record the controller manages itself can only be looked at.

#### VPN

Every VPN the site has, with its state: servers with their remote users under them, site-to-site tunnels, Site Magic links, and VPN clients. The detail adds the far end, the subnets behind it, how long it has been up, and its traffic, as far as the controller reports them. A tunnel or a user nothing reports on reads `unknown`. The state is read every 30 seconds while the sub-tab is open. `R` asks the controller to restart a VPN client's connection.

Servers, tunnels, and users are set up with [`unifly vpn`](@/guide/vpn.md). Keys are never shown.

#### Vouchers

Hotspot codes with what they allow and whether anyone used them: `unused`, `in use`, `full`, or `expired`. `c` makes up to 1,000 at once with a time limit, guests per code, and optional data and speed limits. In a `--demo` session the codes are masked too.

### Firewall

Four sub-tabs, each with its row count: Policies, Zones, ACL Rules, and NAT. Policies sit under a row naming their zone pair and are numbered by their place in it, the order they apply. `Enter` opens a detail panel on any row with what the table cuts: a policy's description, zones, full source and destination filters with ports, protocol, IP version, connection states, schedule, logging, and origin, and the same for ACL rules, NAT rules, and zones.

| Sub-tab           | Key                  | Action                                              |
| ----------------- | -------------------- | --------------------------------------------------- |
| All               | `h` / `l`            | Previous / next sub-tab                             |
| All               | `Enter` / `Esc`      | Show or hide the detail / hide it                   |
| Policies          | `E`                  | Enable or disable the policy (asks first)           |
| Policies          | `L`                  | Turn the policy's logging on or off                 |
| Policies          | `K` / `J`            | Pick the policy up and move it up / down            |
| Policies          | `D`                  | Delete the policy (asks first)                      |
| Policies (moving) | `K` / `J`, `k` / `j` | Move the held policy up / down within its zone pair |
| Policies (moving) | `Enter`              | Apply the move                                      |
| Policies (moving) | `Esc`                | Put the policy back                                 |
| ACL Rules, NAT    | `E`                  | Enable or disable the rule (asks first)             |
| ACL Rules, NAT    | `D`                  | Delete the rule (asks first)                        |

Reordering is pick up, move, apply. `K` or `J` picks the selected policy up and moves it one place on screen only; the row is marked while it is held, the toolbar reads `moving 1 down, not saved`, and nothing reaches the controller. Keep moving it with `K`/`J`, `k`/`j`, or the arrows, then press `Enter` to write the result as one ordering, or `Esc` to put it back. A toast confirms the move, and a move the controller refuses raises an error and leaves the table as it was. The move is written only if the controller still has the order the table showed. When it does not, nothing is written, the list is refreshed, and a warning says to move the policy again.

Rules the controller owns carry a mark and are not yours to change. A system-defined policy, a policy derived from another rule, and an ACL or NAT rule the controller manages refuse `E`, `D`, and a move on the spot, each with its reason, and the status bar and help leave those keys out for such a row. Where a key works, the status bar says what it will do for the selected row: `E enable` or `E disable`, `L log on` or `L log off`. Logging is the exception: `L` works on a system-defined policy too. A move steps over the system-defined policies of a zone pair as one block. Zones are read-only.

If a rule read fails, the status bar shows the age of the retained data. A failed verification after a write leaves the result uncertain. Refresh before trying again.

Every `E` and `L` is checked against the list read back from the controller. A switch the controller accepted but did not apply is an error (`The controller accepted the change, but X is still enabled`), not a success.

### Topology

The map draws the uplink tree the controller reports: the gateway at the top and every switch and access point under the device it connects through, with the parent's port and the link speed on each wired link. Mesh links are dashed and say `mesh`. A device with no reported uplink is listed under **uplink unknown** instead of being placed by guesswork.

There are four zoom levels: close-up, cards, compact, and names. Each step out drops whole facts, so a name or an address is never cut. The map opens at the closest level that shows the whole site and follows the terminal size until you zoom. The title names the level.

Every device shows its state. Offline and updating devices are spelled out. Client count, model, IP, and traffic show as the level allows, and a value the controller did not report is left out or drawn as `─`.

Selecting a device draws its path up to the gateway in a heavy line and opens a panel with its facts. With nothing selected the panel sums up the site.

| Key                                | Action                                                       |
| ---------------------------------- | ------------------------------------------------------------ |
| `h` `j` `k` `l` / arrows           | Move to the device in that direction                         |
| `g` / `G`                          | First / last device                                          |
| `[` / `]`                          | Previous / next device                                       |
| `!`                                | Next device in trouble                                       |
| `Enter`                            | Select a device, then open it on the Devices screen          |
| `c`                                | List the device's clients in the panel; click one to open it |
| `+` / `-`                          | Zoom in / out                                                |
| `f`                                | Fit the whole site                                           |
| `H` `J` `K` `L` / `Shift` + arrows | Pan                                                          |
| `PgUp` / `PgDn`                    | Scroll                                                       |
| `/`                                | Search by name, model, IP, or MAC                            |
| `Esc`                              | Clear the search, then close the client list, then deselect  |

Search moves the cursor to the first match and dims the rest. When no device matches it looks for a client, selects the device that client is on, and lists that device's clients. A MAC address matches once more than two of its digits are typed.

The client list says how each client is attached: its signal, its switch port, or just `WiFi` or `wired`. A dash means the controller did not say. **+N more** at its end opens the device, whose Clients tab lists them all.

### Events

The feed orders events by time and drops repeat deliveries. One toolbar row heads it: the categories on the left, and on the right the feed state and the count of active alarms, each a button that shows its key (`Space ● live`, `v alarms 4`). The feed state says how events arrive: `● live` over the WebSocket, `◐ polling` when the profile has session access without a cookie login, `‖ paused`, or `○ no access`. Once older history is loaded, the right of the top border says how far back the feed reaches (`back to 11-06 17:51`, with `+ blocks` when firewall blocks are in). While the feed is paused, the right of the bottom border gives the cursor position (`event 312 of 314`). Below about 100 columns the feed state and the alarm count move to the title, and `Space pause` and `v alarms` show in the status bar.

An open event names its device and client. When a message gives only addresses (`A network intrusion attempt from 171.25.193.9 to 10.4.20.198`), the `IP now` line shows who holds each known address today. Addresses can change hands, so `d` and `c` require a MAC in the event.

| View                  | Key         | Action                                          |
| --------------------- | ----------- | ----------------------------------------------- |
| Feed                  | `Space`     | Pause / resume the live feed                    |
| Feed                  | `j` / `k`   | Move the cursor; moving back pauses a live feed |
| Feed                  | `Enter`     | Open the selected event                         |
| Feed                  | `h` / `l`   | Filter by category                              |
| Feed                  | `/`         | Filter by message text                          |
| Feed                  | `o`         | Load the events before the oldest one shown     |
| Feed                  | `Esc`       | Cancel a history load that is running           |
| Feed                  | `f`         | Bring firewall blocks in, or take them out      |
| Feed                  | `p`         | Show or hide the events-by-hour heatmap         |
| Feed                  | `v`         | Show the alarms                                 |
| Paused feed or detail | `D`         | Diagnose the client named by MAC                |
| Feed detail           | `d` / `c`   | Open the event's device / client                |
| Feed detail           | `Esc`       | Close the detail                                |
| Alarms                | `x`         | Archive the selected alarm (asks first)         |
| Alarms                | `X`         | Archive every alarm (asks first)                |
| Alarms                | `Enter`     | Open the alarm's device                         |
| Alarms                | `r`         | Read the alarms again                           |
| Alarms                | `v` / `Esc` | Back to the event feed                          |

- **Marks**: a yellow `▲` is a warning and a red `■` is an error. Everything else stays plain, so trouble stands out. Lines such as `Today` and `Yesterday` split a feed that goes back past midnight.
- **Detail**: the whole message, type, severity, and dated time. Opening it pauses a live feed so the event stays put, and a paused feed counts what arrived below it.
- **Categories**: All, Device, Client, Network, System, Admin, Firewall, VPN, and Other.
- **Older history**: each press of `o` loads the events before the oldest one in the feed, a page at a time. A full page says `o for more`. A window with nothing in it widens by itself, from 24 hours to 3 days, 7 days, and 30 days, and the top border says so when nothing older is left (`no older events in 30d`). The feed keeps the newest 10,000 events and says when that limit is reached. `f` does nothing while a load runs.
- **Heatmap**: one color, brighter for busier hours, with a `less` to `more` legend at the right of the hour axis. `p` on a terminal too small to draw it says so.
- **Alarms**: the controller's unarchived alarms, newest first, with their age and category where there is room, and counted in the title, read again every minute while the Dashboard or Events is in front, and after every archive. Archiving one alarm also archives the alerts the controller groups with it, and the confirmation says so. An archive the controller accepted while still listing the alarm as active is a warning, not a success. An empty view offers only `v` and `r`.

Events, older history, firewall blocks, and alarms all need a direct controller session.

### Stats

WAN bandwidth, client counts, and DPI breakdowns by category and by application (up to 30) for one of four periods: 1h, 24h, 7d, and 30d. The periods sit on the toolbar, and a reload under way or one that failed shows at its right.

| Key       | Action                            |
| --------- | --------------------------------- |
| `h` / `l` | Shorter / longer period, wrapping |
| `r`       | Reload this period and the DPI    |

Charts are only drawn under the period they belong to. While a period loads the screen says so, a failed load shows its reason in place of the charts, and a profile without session access is told statistics need one. The DPI panels cover all time and show their own read failures. Their totals are reused for two minutes when you step between periods; `r`, a click on the active period, and `Ctrl+r` always read them again.

### WiFi

Five sub-tabs: Overview, Clients, SSIDs, Neighbors, and Roaming. Each keeps its own sort, search filter, and panel, so nothing done on one changes another. Tables draw straight into the screen frame, and the access point summary line shows on Overview only.

| Sub-tab   | Key             | Action                                                                  |
| --------- | --------------- | ----------------------------------------------------------------------- |
| All       | `h` / `l`       | Previous / next sub-tab                                                 |
| Overview  | `Enter`         | Show or hide the access point's detail                                  |
| Overview  | `Space`         | Focus the tabs on this access point, and again to unfocus               |
| Overview  | `c`             | Show or hide the channel map                                            |
| Overview  | `[` / `]`       | Switch band in the channel map                                          |
| Overview  | `s`             | Cycle the sort (health, clients, channel, name)                         |
| Overview  | `o`             | Open the access point on the Devices screen                             |
| Overview  | `R` / `L` / `U` | Restart (asks first) / locate / upgrade a waiting firmware (asks first) |
| Clients   | `Enter`         | Show or hide the client's WiFi experience                               |
| Clients   | `o`             | Open the client on the Clients screen                                   |
| Clients   | `D`             | Diagnose the selected client                                            |
| Clients   | `r`             | Open the client's roam history                                          |
| Clients   | `s`             | Cycle the sort (health, signal, name)                                   |
| Clients   | `b` / `x` / `F` | Block or unblock / disconnect / forget the client (each asks first)     |
| SSIDs     | `Enter`         | Show or hide the SSID's detail                                          |
| SSIDs     | `E`             | Enable or disable the SSID (asks first, both ways)                      |
| SSIDs     | `N`             | Rename the SSID (asks first)                                            |
| SSIDs     | `P`             | Change the passphrase, typed twice (asks first)                         |
| SSIDs     | `H`             | Hide the SSID, or announce its name again (asks first, both ways)       |
| SSIDs     | `D`             | Delete the SSID (asks first)                                            |
| Neighbors | `s`             | Cycle the sort (signal, channel, security, name)                        |
| Neighbors | `f` / `[` `]`   | Next band / previous and next band                                      |
| Roaming   | `r` / `Enter`   | Refresh the history                                                     |

- **AP focus** narrows the Overview, Clients, and Neighbors sub-tabs to one access point. It shows as a chip at the right of the toolbar on every sub-tab (`focus ap-atrium ✕`), dimmed where it narrows nothing, and `Esc` clears it once the sub-tab's panel is closed.
- **Band**: the band on show is a toolbar chip with its key, `f band 2.4 GHz` on Neighbors and `[/] band 2.4 GHz` while the channel map is open.
- **Channel map**: every radio of every online access point counts on its band, next to the neighbors heard there, with DFS channels marked. A neighbor heard by several of your access points counts once, by its BSSID.
- **WiFi experience** shows a client's signal, rates, and the uplink path between it and the gateway. It follows the client when its address changes.
- **Clients** and the client counts say what is known. A client whose signal could not be read stays in the list with dashes, a count that could not be read is a dash rather than 0, and the toolbar notes when signals are missing or a refresh failed.
- **SSIDs** lists every broadcast with its state, client count, security, bands, network, and hidden flag. The controller's list leaves out visibility, isolation, band steering, fast roaming, and MLO, so the sub-tab reads each SSID in full. Until that read lands the Hidden column shows `…`, and `?` when it failed. The detail rows show `…` while reading, `unknown` when the read failed, and `─` for a setting the controller's record does not carry. A setting is never drawn as "no" before it is known.
- **SSID writes**: `H` reads the SSID from the controller first, then asks `Hide X?` or `Announce X again?` by what it found. `E` asks before enabling as well as before disabling, since either one reprovisions the access points. A second write to an SSID while one is still being applied is refused with a toast. Each write is checked against the record read back, and one the controller accepted but did not apply is reported as a failure.
- **Rename**: a name holds up to 32 bytes (32 plain characters, fewer with accents or emoji), and a name another SSID already has is refused. In a `--demo` session the prompt opens empty, so a stand-in name is never written back.
- **Passphrase**: 8 to 63 ASCII characters, asked for twice because it is typed hidden (`Ctrl+t` shows it). The current passphrase is never shown: the detail's Passphrase row reads `not shown (P to set)`, a count such as `3 per-network keys`, `RADIUS sign-in`, or `none`. `P` is refused on open and enterprise SSIDs, which have no passphrase, and on an SSID that gives each network its own key, which has no single passphrase to change.
- **Roaming** shows the history of the client selected on the Clients sub-tab, in local time, with connects in green and disconnects in red, and stays up when that client leaves the list. The toolbar names the client at its right. When a refresh fails, the history already on screen stays and the toolbar adds `refresh failed`.

The access point list comes with the devices. SSIDs come from the Integration API. Wireless client data, WiFi experience, the channel map, neighbor scans, and roam history need a direct controller session, and each panel says so when the profile has none.

## Lists

Every list screen orders its rows the way the CLI does: devices by name, clients by display name, networks by name, and firewall policies grouped by source zone, then destination zone, in the order they apply. The cursor stays on the same device, client, or policy when data refreshes or the order changes, so an action key always targets the row you see highlighted.

`/` opens a search bar on the Devices, Clients, Networks, Events, and WiFi screens that filters the list as you type. On Topology it marks the matches on the map instead. `Enter` closes the bar and keeps the filter, which stays on show above the list; `/` reopens the bar on that filter to refine it, and `Esc` clears it. `Up`, `Down`, and the page keys still move the filtered list while the bar is open. The other screens (and the Alarms view and the WiFi Roaming sub-tab) have nothing to filter, so `/` there only says where search works, and their status bar and help overlay leave it out.

`Enter` opens a detail in the same place on every screen: beside the list from 142 columns, and right under it on a narrower terminal. The open row stays in view either way.

Columns size themselves to their content. Numbers line up on the right, and a wider terminal adds columns in this order as they fit:

| Screen                 | Always shown                                       | Added in order                                            |
| ---------------------- | -------------------------------------------------- | --------------------------------------------------------- |
| **Devices**            | Name, Model, IP, CPU, Mem, TX and RX rates, Uptime | Clients, Uplink, MAC, Ports up; Firmware from 120 columns |
| **Clients**            | Type, Name, IP, Link, TX and RX totals, Duration   | Network and Uplink, MAC, TX and RX rates, SSID, Radio     |
| **Networks**           | Name, VLAN, Clients, Subnet, DHCP                  | IPv6, Pool, Gateway, Zone, Type                           |
| **Networks** VPN       | Name, Kind, Protocol, Status, Address              | TX and RX totals, Subnets                                 |
| **WiFi** Overview      | AP, Clients, Health, channel per band              | Busy per band, Signal, Model, Uptime                      |
| **WiFi** SSIDs         | SSID, State, Clients, Security, Bands              | Network, Hidden, Health, TX and RX rates                  |
| **Firewall** policies  | Name, Action, Protocol, Source, Destination        | Log, States, IP version                                   |
| **Firewall** ACL rules | Name, Type, Action, Source, Destination            | Scope                                                     |
| **Firewall** NAT rules | Name, Type, Protocol, Destination, Translation     | Source                                                    |

On Devices an arrow means a firmware update is waiting. It follows the firmware version where that column shows, and the name on a narrower terminal.

Where even the first set does not fit, names shrink and end in an ellipsis. An empty table says why: still waiting for the controller, nothing on the site, or not readable with this profile's access.

## Charts

The WAN and Stats charts draw as pixel images on terminals with a graphics protocol (kitty, Ghostty, WezTerm, iTerm2, and Sixel terminals) and as text glyphs elsewhere (octants where the terminal draws those itself, Braille on the rest). The newest value sits in a rail at the chart's right edge. unifly deletes each kitty chart image once it is no longer shown and clears the rest when the TUI exits, so a long session does not fill the terminal's image memory. Set `UNIFLY_DISABLE_GRAPHICS=1` to force text glyphs, or `UNIFLY_GRAPHICS_PROTOCOL` to `kitty`, `sixel`, `iterm2`, or `none` when detection guesses wrong. `UNIFLY_CHART_QUALITY`, or `chart_quality` under `[defaults]`, picks the glyphs: `octant`, `braille`, or `block`.

## Data Refresh

{% <mermaid> %}
graph LR
API["Integration + Session APIs"] -->|"Every 10s"| DS["DataStore"]
WS["WebSocket"] -->|"Real-time push"| DS
DS -->|"watch channels"| TUI["TUI Screens"]

    style WS fill:#50fa7b,color:#0a0a0f
    style DS fill:#80ffea,color:#0a0a0f

{% </mermaid> %}

- **Devices and clients**: polled every 10 seconds from both APIs (every 60 seconds through the cloud connector)
- **Health and system info**: polled on the same cycle
- **Events**: pushed via WebSocket in real time with a cookie session, and picked up by the poll otherwise
- **Bandwidth and device load**: pushed over the WebSocket and applied once a second with a session login. Otherwise read on each refresh, or every 30 seconds through the cloud connector
- **After a command**: fetched again as soon as the command lands
- **On demand**: `Ctrl+r` refreshes now, and on the Stats screen reloads the period too
- **One at a time**: refreshes never overlap, so data fetched before a change cannot land on top of data fetched after it

## Access by Authentication Mode

The TUI works with every authentication mode. What a screen can read and change follows the APIs the profile reaches, and a screen that lacks one says which, in the panel that would have shown the data.

| What                                                                                                 | API Key | Username/Password | Hybrid | Cloud   |
| ---------------------------------------------------------------------------------------------------- | ------- | ----------------- | ------ | ------- |
| Dashboard, Devices, Clients, Topology                                                                | Yes     | Yes               | Yes    | Partial |
| Networks, DNS, and Vouchers; Firewall policies, zones, and ACL rules; WiFi SSIDs (Integration API)   | Yes     | No                | Yes    | Yes     |
| Stats, Events, Alarms, VPN, NAT rules, WiFi observability, switch port settings (controller session) | Yes     | Yes               | Yes    | No      |
| Live event stream (WebSocket)                                                                        | Polled  | Live              | Live   | No      |

- **API Key** covers both APIs on UniFi OS: the key also signs the session HTTP endpoints. Events arrive by polling, since the WebSocket needs a cookie login.
- **Username/Password** has no Integration API, so the Networks, DNS, and Vouchers sub-tabs, the Firewall policies, zones, and ACL rules, and the WiFi SSIDs sub-tab ask for an API key.
- **Hybrid** reaches everything, with live events.
- **Cloud** routes Integration API traffic through the [Site Manager connector](@/guide/cloud.md), one console at a time, with no controller session. Session-backed screens say so and stay empty, and client rows miss their session enrichment fields.

On a cloud profile's Devices screen, `R` restart, `L` locate, `A` adopt, `F` remove, and the port power cycle work, since they go through the Integration API the connector proxies. `U` upgrade, `P` provision, the speed test, and port profiles with their PoE and rename keys need a controller session: the Ports tab says so in place of the profile columns, and each of those keys says so and sends nothing. On the Clients screen the same goes for `I` fixed IP, `A` guest authorization, and `F` forget, and the Blocked filter lists only the blocked clients that are connected.

{% <tip> %}
**API Key mode** works for most of the TUI on UniFi OS. Use **Hybrid mode** when you want events pushed live over the WebSocket instead of picked up by polling.
{% </tip> %}

## Demo Mode

Two flags make the TUI safe to show on screen.

`--demo` (or `UNIFI_DEMO=1`, or `[demo] enabled = true` in config) connects to your real controller and swaps SSIDs, MACs, public IPs, and the ISP's name for deterministic fakes before anything is drawn. Every other name (devices, clients, networks, rules, DNS records, VPNs, people in events) is swapped only when it holds a word you list as `redact_names` or is the same as one of your SSIDs, so the TUI warns at launch while that list is empty. [Redact a Recording](@/guide/configuration.md#redact-a-recording) shows the settings. Switch port labels are swapped with their device, and an error toast shows `controller.example` where it would name the controller's address. The setup wizard is redacted too when it opens in such a session: every field is masked and `Ctrl+T` is refused, sites read `Site 1`, `Site 2`, and the profile name, the launch error, the controller address, and the config path are not shown.

`--demo-fleet` (or `UNIFI_DEMO_FLEET=1`) skips the controller entirely and never reads the config file, so the theme starts from `--theme` or `UNIFLY_THEME`, and one picked with `Ctrl+k` lasts until you quit. The TUI runs against a synthetic, offline network for a fictional creative studio, Neon Harbor Studios, and a simulation animates it about once a second:

- **The fleet**: a UDM Pro Max gateway, three switches, and nine access points (one offline, one finishing a firmware upgrade, one with an update waiting), about 140 clients on six VLANs and four SSIDs, firewall zones and policies, NAT, ACLs, alarms, and a week of event history.
- **What moves**: WAN throughput (with render-upload and asset-sync bursts), device CPU, memory, and load, client traffic and signal, roams, arrivals and departures, and security events such as IPS alerts and firewall drops.
- **Every screen has data**, including Stats history for all four periods, DPI, Wi-Fi neighbors, channel usage, roam history, and per-client Wi-Fi experience.

```bash
unifly tui --demo-fleet                  # The default fleet (seed 2077)
unifly tui --demo-fleet --demo-seed 7    # A different fleet, just as reproducible
unifly tui --demo                        # Falls back to the demo fleet when no controller is configured
```

The same seed reproduces, from launch:

- **The fleet**: every name, model, MAC, IP, ID, port, channel, SSID, and policy.
- **The animation**: WAN traffic, device telemetry, client traffic, roams, arrivals, departures, and events, tick for tick.
- **History**: the Stats charts for every period, the week of past events, roam history, and Wi-Fi neighbors, all laid out relative to the launch time.

Timestamps follow the wall clock, so the same history appears shifted to whenever you launch, and anything you trigger interactively (a restart, a kick, a block) changes what happens after it. To reshoot a sequence, relaunch with the same seed and repeat the same keystrokes at the same moments.

When `--demo` is set and no controller can be resolved from flags, environment, or config, the TUI opens the demo fleet instead of onboarding and logs that it did. The sanitizer never runs on the demo fleet, because its data is fictional already: documentation and private address ranges, locally administered MACs, and invented names.

Most of what the TUI can change plays out in the simulation, with the events and the validation a controller would give:

- **Devices and ports**: restart, locate, upgrade, provision, speed test, port power cycle, PoE off and on, and port rename. An access point can be removed, after which it waits as a pending device, and adopted again.
- **Clients**: block, unblock, kick, forget, guest authorization, and fixed IPs.
- **Networks**: create, edit, and delete, including the refusals (a VLAN in use, a DHCP server without a range).
- **DNS and vouchers**: add and delete records and vouchers, and turn a record on or off.
- **VPN**: restart a client connection.
- **Firewall**: policy enable, logging, delete, and reorder, and ACL and NAT rule toggles and deletes.
- **WiFi**: SSID enable, hide, rename, passphrase, and delete.
- **Alarms**: archive one or all.

Removing the gateway or a switch is refused with a clear error. Settings (`,`) stays closed while the demo fleet is on screen, so a recording never shows or connects a real profile.

`--demo-fleet` and `--demo-seed` are global flags, so a curated set of read-only CLI commands answers from the same fleet for terminal screenshots; see [Demo Fleet](@/reference/cli.md#demo-fleet) in the CLI reference.

The TUI opens with a short reveal, fades between screens, and pulses a chart that sets a new peak. `--no-effects` (or `NO_EFFECTS=1`, or `effects = false` under `[defaults]`) turns all of that off.

## Setup and Settings

The setup wizard opens when the launch has no profile it can connect with: a first run, a profile named with `-p` that does not exist yet, or a saved profile that could not connect (the first step then says why). It asks how unifly signs in, the controller address and whether to verify its certificate (skipped for Cloud), and the credentials, then tests the connection. With several sites on the controller it asks which one. Nothing is saved until a test passes.

Settings (`,`) is the same form for the profile the session runs on, plus the theme and the sponsor button. `Enter` tests the connection with what the form holds; a test that passes saves the profile and reconnects with exactly what was tested. `Esc` cancels a running test. Closing the form, switching profiles, or starting a new profile with unsaved edits asks first in the usual confirmation dialog: `y` drops the edits, `n` or `Esc` keeps them, and `Enter` does not answer it.

| Key                | Action                                                           |
| ------------------ | ---------------------------------------------------------------- |
| `Tab` / `Down`     | Next field                                                       |
| `Shift+Tab` / `Up` | Previous field                                                   |
| `Left` / `Right`   | Change a picker (profile, auth mode, site); move in a field      |
| `Space`            | Toggle a checkbox                                                |
| `Ctrl+T`           | Show or hide the API key or password in the focused field        |
| `n` on Profile     | Name a new profile and set it up in the wizard                   |
| `Enter`            | Test, save, and reconnect (next step in the wizard)              |
| `r` in the wizard  | Retry a test that failed                                         |
| `t` in the wizard  | Turn TLS verification off and retry, after a certificate failure |
| `Esc`              | Cancel a test, go back a step, or close Settings                 |
| `F1`               | Help (`?` would type into the field)                             |

Text fields take the usual line-editing keys (`Home`, `End`, `Ctrl+A`, `Ctrl+E`, `Ctrl+W`, `Ctrl+U`, `Ctrl+K`) and a paste; a newline in a paste never submits the form. Both forms take every key themselves, so the global shortcuts wait until they close; `F1`, `Ctrl+c`, and `Ctrl+l` still work, and so do the dialogs the forms raise.

- **Profiles**: the Profile row walks the saved profiles. Picking another one and passing its test moves the session to it.
- **Sites**: once a test or the running session has read the controller's sites, the Site field offers them as a picker. Typing a letter switches back to a name typed by hand.
- **MFA**: the One-time code field takes a current 6-digit code for the next sign-in. The code is never saved, the field empties after every test result, and the session it opens is the one the dashboard continues with, so one code is enough. A profile's `totp_command` or `totp_env` is shown under it, the command by its program name only (`from a command (oathtool)`), never its arguments. A code given once (typed, `--totp`, or `totp_env`) is sent once per controller and never replayed: a later reconnect asks `totp_command` for a fresh one, or stops and says a two-factor code is required.
- **Secrets**: a typed API key or password is stored in the OS keyring. Without a usable keyring it falls back to plaintext in `config.toml`, and the form says so before you move on. An empty field shows where the value in use comes from (the keyring, or an environment variable), and a key or host ID field says `$NAME is used while it is set` when an environment variable still wins over what the field shows.
- **What a save writes**: only what the form changed. A profile's `api_key_env` and `host_id_env` and the credentials of the auth modes not in use are kept as they were.
- **TLS verification**: the checkbox says what ticking it does (`turns certificate checks off`), and once ticked reads `off: any certificate is accepted` in the warning color. Left alone, it follows the CA certificate field as you edit it. The wizard's last step warns when the saved profile skips verification.
- **Launch flags**: `--site`, `--insecure`, and the other connection flags keep overriding the profile after Settings reconnects, and the fields they override are marked. They stay with the profile the launch selected. Once the form changes a value a flag covers, the flag stands down: its mark goes, a notice says the test and the session after it use what is typed, and the session runs without that flag after the save. In the wizard the flags fill in the steps ahead of time instead, and what the steps show is what gets tested and saved. A `--site` given at launch is always shown on the Site step before anything is saved. `--timeout` and `--no-cache` stay with the session and are never written to the profile.
- **CA certificate and timeout** are edited here too. An empty timeout inherits `[defaults]`. A draft that could not be loaded again (a CA file that does not exist, a timeout of 0) goes back to the step with that field before any test runs.
- **Test sessions**: a sign-in a test opened is logged out when its result is discarded (the form closes, or another test replaces it). A session left behind by a unifly that exited mid-setup is cleaned up at the next launch.

The test signs in with the credentials typed in the form, not a cached session or `UNIFI_PASSWORD`. When it fails, the form explains the failure and what to do next (an unverified certificate, rejected credentials, a missing second factor, an unknown site, an unreachable address, an address that is not a UniFi controller), and moves focus to the field it is about.

## Theme

The TUI uses the [Opaline](https://crates.io/crates/opaline) theme engine with the SilkCircuit color palette. To change it, press `Ctrl+k` and pick **Change the theme**, or use the theme selector in Settings (`,`). Moving through the list previews each theme, `Enter` keeps it, and `Esc` goes back to the one you had. Your pick is saved as `defaults.theme` in the config file. `--theme` or `UNIFLY_THEME` sets the theme for one run, and a name that does not exist is reported at launch.

The TUI asks the terminal for its background color at launch. Where the theme and the terminal are both dark or both light, the terminal's own background stays, transparency included. Otherwise, or when the terminal does not answer, the TUI paints the theme's background so the text can be read. With `UNIFLY_DISABLE_GRAPHICS` set it does not ask, and always paints. To keep a transparent terminal, use `UNIFLY_GRAPHICS_PROTOCOL=none` instead.

## Connection Resilience

When a connection attempt fails or the controller drops mid-session, the TUI reconnects automatically. Retries use exponential backoff starting at 2 seconds and doubling up to a 30-second cap, and they continue indefinitely; until the first data has loaded, the status bar shows the attempt number. Press `Ctrl+r` while disconnected to retry immediately instead of waiting out the backoff.

A link lost after a good connect shows too. One failed refresh is treated as a slow answer: the status stays `connected` and nothing on screen changes. The second failure in a row turns the status bar to `reconnecting` with the age of what is on screen (`data 47s old`), and any refresh that succeeds (the next poll, a `Ctrl+r`, or the one after a command) turns it back to `connected`. While it reads `reconnecting` the screens keep the data they have, and a network save, a policy move, or any other command is still sent, since the controller may well answer it.

Switching to another profile from Settings shows `connecting` at once and does not wait for the controller being left to answer.

On `SIGTERM`, `SIGHUP`, `SIGINT`, `SIGQUIT`, or a closed input stream the TUI quits through its normal path and restores the terminal.

## Next Steps

- [CLI Commands](@/reference/cli.md): the full command reference
- [Authentication](@/guide/authentication.md): understand what each auth mode enables in the TUI
- [Troubleshooting](@/troubleshooting.md): TUI logs, display issues, and common fixes
