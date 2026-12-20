# Ali Launcher: Horizon Rust client, Minecraft 26.3

The launcher bundles Horizon's native Rust client for Minecraft 26.3. It does not start Mojang's Java client. Horizon's own mod system is not Fabric-compatible; Fabric and other Java mods do not run in this client.

## First launch

The launcher requires a valid, unexpired Minecraft: Java Edition account session from the operating system's secure credential store. It will not fabricate an offline identity or treat the server-account token as a Mojang game token. The current launcher build does not provide Microsoft account sign-in, so a valid session must already be present before launching.

After the session check, the launcher downloads the official 26.3 version metadata, client/server jars, libraries and assets over HTTPS and verifies published SHA-1 hashes. Horizon's preparer builds its local runtime resources from those official files. Java 25 is used for this preparation step; once prepared, the game itself runs as a native Rust process.

Minecraft files and prepared resources stay in the user's application-data directory and are not included in the installer. To play online, the signed-in account must own Minecraft: Java Edition and the server must accept that account.

## Build and licensing

The Windows NSIS installer includes the Horizon client and preparer executables, required runtime files and their license notices. Horizon is licensed under LGPL-3.0-or-later; its source and license are at [horizon-rust/horizon](https://github.com/horizon-rust/horizon). The bundled client's launch metadata identifies build `7ec3f5b`. Do not redistribute Minecraft jars, assets, or decompiled game sources.

Build the installer from this project with `npm.cmd run tauri build`. The package is larger than the prior launcher because it includes Horizon's native game client.
