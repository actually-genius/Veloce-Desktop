# DNS

DNS settings live under **Settings** → **Network** and take effect on reconnect.

| Setting | Default | Notes |
| --- | --- | --- |
| Remote DNS | `tcp://8.8.8.8` | Always uses the selected outbound |
| Bootstrap DNS | `1.1.1.1` | Resolves infrastructure hostnames, including proxy/resolver hosts before the tunnel is usable |
| IP strategy | `prefer_ipv6` | IPv6 preferred; can be changed in Settings |
| FakeDNS | Off | Native fake-IP mappings in TUN mode |
| Direct DNS | Off | Use a separate configured resolver for direct-domain routes and direct outbound resolution |
| Direct DNS address | Blank | IP, DNS URL or `local`; when enabled and blank, use the configured remote resolver address as the separate direct resolver |
| No cache | Off | Disables ordinary DNS caching |

Remote queries remain on the selected outbound even when Direct DNS is enabled.
WireGuard/AmneziaWG/OpenVPN DNS from the profile remains on the tunnel and is
never used as the separate direct resolver. With Direct DNS disabled, direct routes
use the bootstrap IP. Domain-only custom rules are mirrored to DNS (direct,
proxy or reject), and regional domain rules use direct DNS. Rules requiring
ports, IP addresses, networks or process identities cannot be evaluated reliably
against a desktop OS DNS query; the connection routing rules still apply.

FakeDNS uses the native Hiddify Core v6.2.1 fake-IP server and its legacy DNS
fallback action: ordinary address queries receive mapped IPv4/IPv6 addresses;
non-address queries fall through to real remote DNS. Direct-domain queries
precede FakeDNS. The fake ranges are excluded from LAN bypass, and resolution for
GeoIP routing uses real remote DNS. Fake mappings are in-memory only, with
short (30-second) DNS TTLs to reduce stale OS cache entries on reconnect.
This is not a copy of the full Hiddify multi-resolver selection algorithm.

Also configurable: MTU (default 9000), TUN stack (default `mixed`), multiplexing, TLS
fragmentation and its delay, and the delay-test URL (default
`http://captive.apple.com/hotspot-detect.html`, the same default as the Android app; a
stored copy of the previous `https://www.gstatic.com/generate_204` default is migrated
automatically, while a custom URL you typed is kept).

In System Proxy/Proxy mode, apps or OS DNS clients that never use the proxy are
not captured. TUN is required for system-wide DNS interception and FakeDNS.
If sites do not load, check DNS, MTU, multiplexing, fragment delay, the test URL
and per-process selection. Verify using your own DNS leak test on each platform
before relying on the connection.
