+++
title = "Troubleshooting"
+++

Start with `unifly doctor`. The report shows the selected profile, controller origin, site, authentication mode, TLS policy and timeout. Each failed check includes a next step. If you haven't saved a profile yet, run `unifly config init` for a local console or `unifly config cloud-setup` for Site Manager.

```bash
unifly doctor
unifly -p home --site default doctor
unifly doctor -o json
```

The asterisk in `unifly config profiles` marks the saved default. A profile selected with `-p` or `UNIFI_PROFILE` overrides the default. Replace `home` and `default` with your profile and site to try a different connection without saving changes.

| Status    | Exit | Meaning                                                                                               |
| --------- | ---- | ----------------------------------------------------------------------------------------------------- |
| `ok`      | 0    | All checks for this mode passed.                                                                      |
| `partial` | 0    | The site is accessible, but another check failed. Read the failed row before relying on that feature. |
| `failed`  | 1    | No working connection to the selected Network site.                                                   |

The JSON report stays on stdout even on failure. A `null` capability means the probe didn't run. Review profile names, site names and controller addresses before sharing reports.

For a local key, the doctor resolves the Integration site and reads Session HTTP health. A session or hybrid profile makes a fresh login and may need an MFA code. The check leaves the cookie cache alone and reports whether a cookie is available for live events without opening a stream. Cloud checks cover [Site Manager identity and connector access](@/guide/cloud.md) separately. None of these checks test writes.

To try the CLI without contacting a controller, run `unifly --demo-fleet devices list`.

## Connection Problems

### "Connection refused" or timeout

**Cause**: unifly can't reach the controller.

```bash
# Verify the URL is correct and reachable
curl -kI https://192.168.1.1

# Check your profile config
unifly config show -o table
```

- Ensure the URL includes `https://` (not `http://`)
- Include the port if non-standard (e.g., `:8443` for self-hosted controllers)
- Check firewall rules between your machine and the controller

### TLS certificates

If you see a certificate error, check that the controller URL matches a name on its certificate. If you use a private certificate authority (CA), give unifly its trusted PEM file. Replace `home` and the path with your own values.

```bash
unifly -p home config set ca_cert /path/to/your-ca.pem
unifly -p home config set insecure false
unifly -p home --insecure=false devices list
```

An explicit `insecure = true` in a profile skips verification even when that profile has a CA file. Check for this setting if you answered yes to the self-signed certificate question during setup. A profile's CA file takes precedence over `insecure = true` inherited from `[defaults]`.

For a one-time test on a trusted network, `unifly -k devices list` skips certificate verification and sends credentials without verifying the controller's identity. To force verification, use `--insecure=false` with the equals sign. Check `UNIFI_INSECURE` if the behavior differs from your saved profile.

### "403 Forbidden" on POST/PUT/DELETE

Check whether your account or API key has permission to make the change on this site. Read access alone doesn't grant write access.

If you use Username/Password or Hybrid and suspect a stale session, try `unifly --no-cache events list`. A fresh login bypasses the cached cookie. API Key mode doesn't use a login cookie.

## Authentication Issues

### Command unsupported with the current auth mode

Look for the required API in the error and compare it with the profile's `auth_mode` in `unifly config show`.

- **Integration API** requires a local API key or a cloud connector. For a direct connection, run `unifly config init` and choose API Key or Hybrid.
- **Session HTTP** needs a direct connection. On UniFi OS, try a local API key. On a classic controller that rejects the key, use Username/Password or Hybrid.
- **Live events** need a session cookie. Run `unifly config init` and choose Username/Password or Hybrid. Hybrid needs a local API key as well as your username and password.

If you already have a matching profile, try it with `-p` before running setup again. See [Authentication](@/guide/authentication.md) for the full comparison.

### "profile 'NAME' is not defined"

**Cause**: The profile named by `-p`, `UNIFI_PROFILE`, or `default_profile` is not in your config file. The error lists the profiles the file does define.

```bash
# List available profiles
unifly config profiles

# Check for typos in profile name
unifly -p <correct-name> devices list

# Or create the profile
unifly config init
```

### Keyring Errors (Linux)

**Cause**: The Secret Service daemon isn't running (common on headless servers, WSL, or minimal desktops).

```bash
# Check if a keyring daemon is available
dbus-send --session --dest=org.freedesktop.DBus \
  --type=method_call --print-reply \
  /org/freedesktop/DBus org.freedesktop.DBus.ListNames 2>/dev/null | grep -i secret
```

Workaround: Use environment variables instead of the keyring:

```bash
export UNIFI_API_KEY="your-key"
export UNIFI_URL="https://192.168.1.1"
```

## Missing or Empty Data

### Client list missing traffic/hostname/VLAN columns

Client details come from Session HTTP. A local API key usually provides them on UniFi OS. The cloud connector can't reach this API.

If a classic controller rejects the key for Session HTTP, use `unifly config init` to create a direct Username/Password or Hybrid profile. If a Hybrid profile shows a session login warning, check the password and [MFA settings](#mfa-totp). The API key can still return basic device and client lists when login fails.

### DNS records show the wrong type

**Cause**: Older unifly builds mislabeled unrecognized DNS record types as `Forward`. Current builds parse every type the controller reports and skip records they cannot classify (with a warning in verbose output). Upgrade unifly if `dns list` shows `Forward` for records the web UI shows as something else.

Related gotcha: `dns create --record-type` takes lowercase values (`a`, `aaaa`, `cname`, `mx`, `txt`, `srv`, `forward`). Uppercase `A` is rejected by argument parsing, even though table output displays the familiar uppercase names.

### "events watch" hangs or shows nothing

Live events require a WebSocket connection. The stream waits for new events. Use `unifly events list` to see recent history with a local UniFi OS API key, Username/Password, or Hybrid.

- Verify your profile has `auth_mode = "hybrid"` or `auth_mode = "session"` (`"legacy"` also works as a backwards-compatible alias for `"session"`)
- Check that the controller's WebSocket port is accessible

### Results are truncated at 25 rows

**Cause**: Default list limit is 25. This is by design with a truncation hint.

```bash
# Show all results
unifly devices list --all

# Or set a higher limit
unifly clients list --limit 200
```

## Cloud / Site Manager

### "multiple cloud consoles are available"

**Cause**: Your Site Manager API key can see more than one console, and the profile doesn't say which one to use. Unifly auto-resolves the console only when the key sees exactly one console, or exactly one that you own.

```bash
# List consoles and their IDs
unifly cloud hosts

# Pin one in the profile
unifly config set host_id <ID>

# Or override per command
unifly --host-id <ID> networks list
```

### "no cloud consoles are accessible with the current API key"

**Cause**: The API key exists but its role doesn't grant access to any console. Site Manager keys are permission-scoped; a key created with a restricted role can authenticate and still see nothing.

Check the key's permissions at [unifi.ui.com](https://unifi.ui.com) under your account's API keys, or generate a new key with access to the consoles you need.

### Cloud profile misbehaving in other ways

Re-run the guided setup. It validates the API key against the fleet API, lists the consoles the key can actually see, and writes a clean cloud profile:

```bash
unifly config cloud-setup
```

Session-only commands (`events watch`, `stats`, Wi-Fi observability, admin) fail in cloud mode by design; they need direct controller access. See [Cloud & Site Manager](@/guide/cloud.md) for the full boundary.

## TUI Issues

### TUI crashes or shows garbled output

**Cause**: Terminal doesn't support alternate screen mode or Unicode.

- Use a modern terminal emulator (Ghostty, Kitty, Alacritty, iTerm2, Windows Terminal)
- Ensure your locale supports UTF-8: `echo $LANG` should show something like `en_US.UTF-8`
- Try a larger terminal window (minimum ~120x40 recommended)

### "Where are the TUI logs?"

Logs go to a single file in your system temp directory (stderr is captured by the alternate screen):

```bash
# Default path (varies by OS)
# Linux:  /tmp/unifly-tui.log
# macOS:  $TMPDIR/unifly-tui.log  (e.g., /var/folders/.../unifly-tui.log)

# Find it programmatically
python3 -c "import tempfile; print(tempfile.gettempdir() + '/unifly-tui.log')"

# With verbose logging
unifly tui -v      # INFO level
unifly tui -vv     # DEBUG level
unifly tui -vvv    # TRACE level
```

### Theme doesn't look right

```bash
# Override the theme
UNIFLY_THEME=silkcircuit unifly tui

# Or use the theme selector: press , in the TUI to open Settings
```

## MFA / TOTP

### "TOTP required but not provided"

**Cause**: The controller has two-factor authentication enabled.

```bash
# Pass TOTP via environment variable
UNIFI_TOTP=123456 unifly devices list

# Or with 1Password CLI
UNIFI_TOTP=$(op read "op://Vault/UniFi/one-time password?attribute=otp") unifly devices list

# Or let unifly fetch a fresh code whenever it logs in:
# [profiles.home]
# totp_command = ["op", "item", "get", "UniFi", "--otp"]
```

{% tip() %}
`totp_env` and `totp_command` must be set directly in `config.toml`. Neither is supported by `unifly config set` yet.
{% end %}

### TUI loses events and client details after about an hour

**Cause**: The session cookie expired, and the account uses MFA with only a one-off code (`--totp`, `UNIFI_TOTP`, or `totp_env`). That code is spent, so unifly cannot log in again on its own.

**Fix**: Set `totp_command` in the profile so unifly can fetch a current code for each re-login. The TUI log (`unifly tui -v`) says when a session cannot renew itself.

### Password manager unlock prompt about every 30 seconds

**Cause**: The session expired while the password manager behind `totp_command` is locked. Each re-login runs the command, which asks to unlock; when that gets no answer within 10 seconds the attempt fails, and the next one comes 30 seconds later.

**Fix**: Unlock the password manager. The next attempt gets a code and the session renews.

## Common Gotchas

- **`events watch --types`** takes category names (`Device`, `Client`, `Network`), not `EVT_*` glob patterns
- **`nat policies update`** uses `--name` or `--description` (mutually exclusive) for the display label
- **`firewall policies patch`** is the partial-update path for `logging` and flow reporting, the only fields the controller's PATCH takes. `patch --enabled` works too, but as a full update: unifly fetches the policy and writes it back whole
- **`networks refs <id>`** checks what depends on a network before you delete it. No equivalent exists for other entities yet
- **`admin revoke`** takes a positional admin ID, not a `--email` flag
- **Create commands print the created entity on stdout** in the requested format, so `create -o json | jq -r .id` captures the new ID directly (the human confirmation goes to stderr). `sites create` is the exception: the controller returns no record
- **The TUI reconnects automatically** after a connection drop, with exponential backoff (2s doubling to a 30s cap). Press `Ctrl+r` while disconnected to retry immediately

## Still Stuck?

- Use `-v` on a read command for more context. Debug and trace logs can contain command arguments and request data. Keep them private.
- Check [GitHub Issues](https://github.com/hyperb1iss/unifly/issues) for known problems
- Include the unifly version, controller model, firmware, and relevant error in a new issue. Remove credentials, addresses, and identifying details before sharing any logs.

## Next Steps

- [Configuration](@/guide/configuration.md): check your profile settings
- [Authentication](@/guide/authentication.md): review which auth mode you need
- [CLI Commands](@/reference/cli.md): full command reference
