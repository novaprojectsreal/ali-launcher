# Archived: Ali Launcher Fabric 1.21.11

This describes the earlier Java/Fabric launcher path. The current launcher uses Horizon's native Rust client for Minecraft 26.3 instead; see [horizon-native-client.md](horizon-native-client.md). Fabric mods are not supported by the current client.

## Mods

On first launch the launcher creates a `mods` directory in the game folder shown under Settings. Place client-side Fabric mods built for Minecraft 1.21.11 into that directory. Mods must match this Minecraft version and Fabric Loader; this launcher does not install modpacks or resolve mod dependencies.

## Game menu and authentication

Minecraft opens to its main menu; no server address is forced through Quick Play. The server-account login continues to use the configured HTTPS authentication service.

## Account requirement

Server-account session validation is separate from Mojang game authentication. Fabric launch requires a still-valid official Minecraft game session in the OS secure credential store. Server credentials alone do not provide a game token. If no valid game session exists, the launcher refuses to start the game rather than fabricating a Minecraft identity or passing a server token as a game access token.

Java 21 or newer is required. Set the Java executable path in Settings if Java is not available as `java.exe` through PATH.
