# Desktop update — 0.3.29

Base: frank-vpl/Veloce-Desktop, main commit
`10f57ddbcdae19b854535bdb266338128e028e30`.

## Changes

- Edit forms (Aether, Psiphon, Tor, Manual, VPN) start the Name
  field from the config's own saved name, never the subscription
  or local-group name; a local subscription keeps its own name
  when one of its configs is edited.

- Tor ↔ Psiphon chain modes in both profile forms (Psiphon after
  Tor, Tor after Psiphon, plus Aether after Tor in the Tor form),
  and every profile — Psiphon and Tor included, chained ones labeled
  as a single alone hop — in the universal Chain partner picker.
  See [Chaining](Chaining.md).

- Separate remote, bootstrap and direct DNS in the real core configuration.
- Native FakeDNS with a real-DNS fallback for other record types, before/after
  routing rules as appropriate. See [DNS](DNS.md).
- Double-click the Veloce name or app logo to open the core logs screen. The
  Back control returns to the previous screen. Keyboard users can focus the logo
  and press Enter or Space. A narrow desktop window also exposes a logo on Home.
- The core's configured logging level is applied on reconnect. The log page
  reads stdout and stderr through the already authenticated worker channel,
  not a fabricated application event log. Retains the latest 400 bounded lines
  in RAM, with Copy/Clear controls. Previous session tail remains until the
  next connect or process exit. Logs can reveal destinations; copy only when
  you intentionally choose to share them. Probe sessions collect their bounded tail too, so a failed delay test can show the core's own reason; only interactive sessions become the previous-session tail.
- Manual add/edit: JSON label; ordered ALPN presets with custom values; transport
  header name/value editor with common name suggestions, repeated values and
  raw JSON mode; TLS `allowInsecure` maps to the native `insecure` boolean and
  defaults to off. Switching JSON/Form reparses valid supported profile JSON.
  Unsupported full documents remain in JSON mode; opaque/unknown options are
  preserved when editing known fields.
- Existing animations, MTU, platform TUN policy, Aether, Psiphon, Tor,
  build workflows and other desktop functionality are retained. No Android or
  Xiaomi lifecycle/performance changes have been ported.

## Verification

Run the following on a native development machine with the original prerequisites:

    npm ci
    npm test
    npm run build
    python3 scripts/core.py
    cd src-tauri
    cargo fmt --all
    cargo test --locked
    cargo build --release --features custom-protocol --locked

Then run the original `scripts/smoke.py` against the release executable and
the GitHub Actions build for Windows, Linux and macOS.

Manual regression checks:

1. In TUN mode, enable FakeDNS. Query an ordinary domain's A and AAAA
   records through the OS DNS path: expect a fake mapping within the configured
   IPv4/IPv6 pool, subject to the selected IP family; open that host to verify
   end-to-end mapping. Query a real TXT/MX record: expect a real response.
2. Enable Direct DNS, set a known direct resolver and add a domain-only direct
   routing rule. Query that domain: verify real response and physical resolver
   traffic. Query a proxied domain with FakeDNS off: verify its resolver traffic
   is sent through the selected server instead, not into the direct resolver.
   Repeat with FakeDNS on. Test blocked and regional domain rules and LAN bypass.
3. Switch between TUN, System Proxy and Proxy, connect/disconnect and reconnect.
   Check logs by double-clicking the logo or name. Select Info/Debug, reconnect,
   generate traffic, then select Warning/Off and reconnect. Verify actual output
   follows the level, Copy/Clear works, and Back returns to the previous page.
4. Add and edit TLS/WebSocket and other supported transport profiles with ALPN,
   custom headers including names containing dots and arrays of values. Confirm
   JSON output contains native values, including the TLS insecure boolean.
   Invalid headers must prevent saving. Switch between Form and JSON and check
   unrelated profile properties stay unchanged.

The source-delivery environment ran the 44 Node regression tests successfully.
The Rust compiler, rustfmt, installed frontend dependencies and native Tauri
runtime were not available there, so the added Rust tests, native build and
real network/OS tests require execution on the target systems; no native build
or leak-free certification is claimed. Native core binary archives remain
downloaded by the existing verified core installation script rather than
checked into the source archive, as in the original repository.
