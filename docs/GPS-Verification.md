# GPS verification report

The source is based on [Veloce Desktop 0.3.30 at 32a27f4](https://github.com/frank-vpl/Veloce-Desktop/tree/32a27f4e2e22552776bc1ae3fd6d5900f79fec37). The behavior reference was [Android GPS Spoofing at 046498a](https://github.com/frank-vpl/Veloce/blob/046498a061de4949763bca43e31d4bb0da3d52ec/docs/GPS-Spoofing.md). The desktop outputs and the optional GeoClue setup are described in [the guide](GPS-Spoofing.md).

**Coverage is partial.** No production VPN endpoint was used. The testing host was Debian 13 x86_64 with Rust 1.101.0, Node 24.24.0 and Chromium Headless Shell 156.0.8078.79. No release or CI run was published.

| Check | Observed outcome |
| --- | --- |
| Original source inventory | 415 upstream files matched their Git blob hashes before applying changes |
| Frontend | 52 Node tests passed. TypeScript and the production Vite build passed |
| Linux backend | Rust formatting and optimized Tauri build with the custom protocol passed. Existing warnings and the Vite large-chunk notice remain |
| Native tests | 57 tests passed in the run including the real Chromium test and excluding the separately attempted Unix pathname test |
| Real browser | In a disposable headless profile, two tabs each returned latitude −33.875, longitude 151.2 and 5,000 m accuracy through both getCurrentPosition and watchPosition. This used a fixed test coordinate and a permission grant restricted to the test's loopback origin. The test switched GPS off and checked profile removal |
| GPS and exit pipeline | Local SOCKS5 handshake and HTTP fixture responses exercised remote DNS, coordinate fallback and genuine TCP reads. Two readers, checksums, malformed samples, disconnect, same-port reconnect, opt-out, vault reload and core loss were tested |
| Linux GeoClue | A real Unix socket pair passed. GeoClue 2.7.2's own NMEA parser decoded −33.875 and 151.2 from the generated stream. Binding a Unix socket to a pathname returned EPERM in the test environment. A running system GeoClue service was not verified |
| Settings | Playwright drove the built interface at 820 × 640 in all seven languages with fixture Tauri IPC. It verified the default, on/off actions, browser controls, RTL, missing coordinates, waiting, proxy, disconnect and Routing reset |
| Hiddify | The project's checksum-verified Linux library parsed a SOCKS link. The full core smoke test stopped at Netlink socket creation with EPERM. The actual VPN, public exit lookup and complete VPN-to-browser flow remain unverified |
| Windows x64, macOS Intel and Apple Silicon | Rust type checks for the GPS module and its tests passed for x86_64-pc-windows-msvc, x86_64-apple-darwin and aarch64-apple-darwin in an isolated Cargo harness. No native desktop build, OS execution or installer test was run there |

## Reproduce the checks

Use the [build requirements](Building.md). For the browser integration test set VELOCE_GPS_TEST_BROWSER to the absolute path of a compatible local Chrome, Chromium or Edge executable. The environment variable is used only by tests. The UI test requires Python Playwright.

```sh
npm ci
npm test
npm run build
python3 -m pip install playwright
python3 scripts/gps_ui.py
cargo fmt --all --manifest-path src-tauri/Cargo.toml -- --check
cargo test --locked --manifest-path src-tauri/Cargo.toml -- --include-ignored
python3 scripts/core.py
cargo build --manifest-path src-tauri/Cargo.toml --release --features custom-protocol --locked
```

On Linux run `python3 scripts/smoke.py src-tauri/target/release/veloce` in a normal network namespace. The manual **GPS verification** workflow includes these test categories for two Windows Server images, two Ubuntu images and macOS Intel and Arm runners. It does not publish binaries. Hosted images do not certify every supported end-user OS version.

## Remaining real-device checks

Before a release, run the product on Windows 10 and 11 x64, Ubuntu 22.04 and compatible Linux x86_64 distributions, macOS 11 and later on Intel and Apple Silicon. Use compatible installed browsers for the OS under test. Exercise each installer and portable format.

1. Verify upgrade and fresh-install defaults, then import profiles with similarly named fields. Confirm no listener, browser or GPS opt-in appears.
2. Connect a real TUN profile. Verify current exit coordinates in Settings. Check a client reading both NMEA sentences. Compare the first browser page with Settings after allowing location, then check a second site. Deny a permission and verify it stays denied.
3. Exercise proxy modes, network loss, core failure, tray-only operation, an unavailable provider, same-port reconnect, server switch during lookup, unavailable browser and profile cleanup. Confirm previous readers close and the old location is never reused on the new tunnel.
4. Switch GPS off while traffic is flowing. Check that the VPN remains up. Verify reset from General and Routing, persistence after restart, and that your ordinary browser profile was unchanged.
5. For configured Linux machines, verify the Unix socket, service selection, permission prompts, a fresh GeoClue client sample and restoration. Check the behavior of other configured location providers and cached positions.
