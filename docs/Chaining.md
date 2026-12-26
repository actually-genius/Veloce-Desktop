# Chaining

Every profile can chain with another profile in two hops, in either
direction. Chaining is chosen only in the add/edit form — connecting
never asks. The default is always **Alone (no chain)**.

## Universal Chain (Manual, VPN, Aether, Psiphon, Tor forms)

Every Manual, VPN, Aether, Psiphon and Tor profile form has a
**Chain** select:

- **Alone (no chain)** — direct connection (the default).
- **After partner** — partner first, this profile is the exit.
- **Before partner** — this profile first, the partner is the exit.

The **Chain partner** picker lists **every** other profile: any
generic outbound or VPN endpoint protocol (VLESS, Trojan, WireGuard,
OpenVPN, …), Aether, Psiphon and Tor. In a v2ray/Aether/etc. form you
will see your Psiphon and Tor profiles in this list.

A partner that carries its own chain (a universal chain, or a
Psiphon/Tor built-in chain mode) is **not hidden**: it is labeled
**alone hop (its own chain is not used)** and contributes exactly
one hop — its core alone, keeping its Psiphon exit region or Tor
exit country and bridges. Its saved chain is neither used nor
changed, so chains stay exactly two hops with no cycles. The partner
is resolved by id at connect time, so editing it updates the chain;
if it is deleted, connecting fails with a clear message instead of
silently connecting alone.

## Tor profile chain modes

Add profile → Tor, **Chain mode** select:

- **Tor alone**
- **Server after Tor** (Tor → server) and **Tor after server**
  (server → Tor)
- **Tor after Aether** (Aether WARP → Tor) and **Aether after Tor**
  (Tor → Aether WARP; MASQUE-family Aether only — WireGuard/Gool
  classic cannot ride Tor)
- **Psiphon after Tor** (Tor → Psiphon) and **Tor after Psiphon**
  (Psiphon → Tor); the Psiphon exit region is chosen in the Tor form

## Psiphon profile chain modes

Add profile → Psiphon, **Chain mode** select:

- **Psiphon alone**
- **Server after Psiphon** (Psiphon → server) and **Psiphon after
  server** (server → Psiphon)
- **Aether after Psiphon** (Psiphon → WARP) and **Psiphon after
  Aether** (WARP → Psiphon)
- **Tor after Psiphon** (Psiphon → Tor) and **Psiphon after Tor**
  (Tor → Psiphon); the Tor exit country and bridge lines are set in
  the Psiphon form

A Psiphon/Tor profile uses **either** its built-in chain mode **or**
the universal Chain, not both: picking one in the form visibly
resets the other to Alone. Saved modes from older versions keep
working unchanged.

## How it is wired

- A generic/endpoint exit detours through the first hop in sing-box.
- A child-core exit (Aether/Psiphon after Tor, a server, or any
  partner) dials out through the first hop served on a loopback
  chain inbound, using the child core's `--upstream` SOCKS5 support
  (TCP only).
- Tor after Psiphon/Aether/server detours the Tor outbound through
  that hop's SOCKS listener/outbound.
- Psiphon ↔ Aether runs inside the one bundled core.

## Honest limits

- **Bond cannot chain** (it has no detour field).
- **Two Aether or two Psiphon profiles cannot chain together**
  (one bundled child identity).
- A partner with selector/urltest dependencies or its own detour is
  not offered.
- Aether as the exit needs MASQUE, Gool or MASQUE-in-MASQUE;
  WireGuard/Gool classic cannot ride an upstream proxy, Psiphon or
  Tor.
- Psiphon/Tor as the first hop carry TCP, so UDP-based exit servers
  (WireGuard, Hysteria, TUIC, IKEv2) may not work in that direction.
- Tor hops have no delay test, including a Psiphon profile chained
  with Tor.
