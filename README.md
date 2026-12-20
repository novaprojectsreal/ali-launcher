# Ali Launcher

Windows launcher for Minecraft 26.3 using the bundled Horizon Rust client and
a Tauri-based interface.

## Build on Windows

Install Node.js, Rust with the MSVC toolchain, and the Microsoft C++ Build
Tools. Then run:

```powershell
npm ci
npm run tauri build
```

The NSIS installer is written to
`src-tauri\target\release\bundle\nsis\`.

The bundled Horizon runtime is under
`src-tauri\resources\horizon\horizon-windows-x64`. Its license and third-party
notices are included beside the binaries. The separate `horizon` checkout,
build outputs, and downloaded runtime archive are intentionally not part of
this repository.

## Current limitations

The launcher requires a valid licensed Minecraft account session and a valid
LavukAuth session to start the game. It does not create offline profiles or
bypass online-server authentication. Initial game-resource preparation
requires Java 25.

## Third-party software

Horizon is an unofficial project and is not affiliated with Mojang Studios or
Microsoft. See the bundled Horizon and DirectX Compiler license and notice
files for third-party terms.
