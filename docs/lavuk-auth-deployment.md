# LavukAuth deployment and Windows build

## VDS / Velocity

LavukAuth targets Java 21 and Velocity API 4.0.0; it is not a Paper plugin. Install it only on a Velocity proxy running Java 21 or later. Keep Velocity and LimboAuth's existing database configuration unchanged.

1. Build the jar from `LavukAuth` with `mvn clean verify`, then copy `LavukAuth\target\LavukAuth.jar` into the proxy's `plugins` directory.
2. Start Velocity once. Review `plugins\lavukauth\config.yml`. Keep `http.host` at `127.0.0.1` and select an unused local port. The plugin refuses non-loopback bind addresses.
3. Point the DNS A/AAAA record for `oyna.ejdermc.com.tr` at the VDS public IP and install a valid TLS certificate for that hostname. Configure either `LavukAuth\nginx.conf` or `LavukAuth\Caddyfile`. Do not expose port 8765 or the database listener publicly. The proxy config rate-limits requests and overwrites `X-Forwarded-For`; the plugin additionally limits attempts by address and account.
4. Permit inbound TCP 443 only as needed. Keep database access restricted to the database host and the existing LimboAuth process.
5. Restart Velocity, then confirm the listener is loopback-only and review logs for the LimboAuth API compatibility warning. LavukAuth denies all passwords if the expected public LimboAuth methods are unavailable; it never queries the DB directly.
6. Test certificate validation and the API over HTTPS from a separate client. A valid certificate must chain to a trusted root and match `oyna.ejdermc.com.tr`.

The plugin has no API secret embedded in the launcher. There are no public management endpoints. Session records are in-memory, short-lived, revocable, and lost on a proxy restart. The reverse proxy is the only internet-facing API hop.

### LimboAuth compatibility boundary

The installed LimboAuth version was not provided. The plugin dynamically looks for `net.elytrium.limboauth.LimboAuth#getPlayerDao`, `net.elytrium.limboauth.handler.AuthSessionHandler#fetchInfo`, and `#checkPassword` and uses LimboAuth's own password verification path. It does not infer a table schema, query a hash, or substitute BCrypt/Argon2 logic. A missing plugin, incompatible class loader, or different public API fails closed. Confirm the methods against the exact deployed LimboAuth build and run a test account before production.

The LavukAuth web session is not a Mojang game session, does not authenticate a Velocity player connection, and is not passed to Minecraft as a game access token. The launcher continues to require a valid pre-existing official game session before launching; without that session it blocks the launch by design.

## HTTPS proxy files

Use the supplied `LavukAuth\nginx.conf` or `LavukAuth\Caddyfile` as a starting point. For Nginx, put the `limit_req_zone` directive in the `http` block and the `server` block in the TLS-enabled site configuration. Replace certificate paths with the actual certificate paths. Do not enable HTTP-to-HTTPS redirects for the API endpoint: the launcher intentionally refuses redirects, so publish the API directly at `https://oyna.ejdermc.com.tr`.

## Windows launcher build

Requirements: Windows 10/11 x64, Node.js/npm, Rust stable with the MSVC toolchain and `x86_64-pc-windows-msvc`, Visual Studio Build Tools C++ workload, WebView2 Runtime, and Java 25 for Horizon's first-time 26.3 resource preparation. Horizon's game client itself is native Rust.

From the launcher root:

```powershell
npm.cmd ci
cargo test --manifest-path .\src-tauri\Cargo.toml
npm.cmd run tauri build
```

The NSIS installer is written under `src-tauri\target\release\bundle\nsis`. Build the Velocity jar separately from `LavukAuth`:

```powershell
mvn clean verify
```

No launcher build step reads VDS credentials or connects to the database.

Minecraft and Fabric files are installed under the launcher game directory shown in Settings. Put client-side Fabric mods built for Minecraft 1.21.11 into that directory's `mods` folder; use only mods compatible with the target version and Fabric Loader.
