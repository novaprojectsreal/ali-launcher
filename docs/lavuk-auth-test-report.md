# LavukAuth test report

## Executed in this workspace

| Check | Result | Evidence |
|---|---|---|
| Launcher frontend production build | Passed for Horizon Rust / Minecraft 26.3 | `npm.cmd run build` |
| Rust launcher unit tests | Passed: 4 tests; game launch not exercised without an official account session and prepared game resources | `cargo test --manifest-path .\src-tauri\Cargo.toml` |
| Launcher Rust formatting | Passed for the Horizon integration | `cargo fmt --manifest-path .\src-tauri\Cargo.toml -- --check` |
| Maven / Velocity plugin build | Passed | `mvn -q -f .\LavukAuth\pom.xml clean verify`; shaded jar and `velocity-plugin.json` descriptor produced |
| Windows NSIS installer | Passed; created `Ali Launcher_0.1.0_x64-setup.exe` (51.80 MiB) with the bundled Horizon 26.3 Rust client | `npm.cmd run tauri build` |
| Horizon Launch API | Passed: bundled client and preparer report Minecraft 26.3; preparer requires Java 25 | `horizon-client.exe --launch-api`; `horizon-prepare.exe --launch-api` |
| Horizon resources | Not prepared or game-launched | Requires a valid official Minecraft session and the corresponding official game files |
| Live API / TLS / LimboAuth check | Not run | No VDS endpoint, certificate deployment, or installed LimboAuth version was provided |

## Requested authentication scenarios

| Scenario | Local verification | Deployment verification |
|---|---|---|
| Correct username/password | Cannot verify without LimboAuth account/backend | Required against a disposable VDS account |
| Wrong password | Launcher maps HTTP 401 to the generic Turkish error; plugin delegates verification to LimboAuth | Required |
| Non-existent user | Plugin uses LimboAuth's user lookup and denies missing records | Required |
| Empty fields | Frontend required fields and Rust input checks reject them before sending | Required |
| Server offline | Rust maps connection failures to the requested unavailable message | Requires a live offline/online endpoint check |
| Invalid HTTPS certificate | Reqwest certificate verification remains enabled; redirects are disabled | Required with a staging certificate |
| Expired token | Velocity session registry removes expired tokens; Rust also expires locally stored tokens | Maven unit test covers expiry; live API check remains required |
| Repeated failed login | Velocity has per-IP/account limits; supplied Nginx example adds an edge limit | Maven unit tests cover rate-limit boundary; proxy load test remains required |
| Launcher restart | Token uses the OS keyring; behavior depends on Windows Credential Manager | Requires Windows GUI restart test |
| Logout | Local keyring token is deleted; API revocation removes the in-memory token | Maven unit test covers token revocation; Windows keyring/live API test remains required |

## Known blockers / limits

The plugin artifact is `LavukAuth\target\LavukAuth.jar`; Maven verification passed, including four focused unit tests. LimboAuth's deployed version is unknown, so reflection compatibility and real password verification remain unverified. If its public API differs, the plugin denies logins rather than accessing its tables or guessing its hash format.

The launcher has no new official Minecraft account sign-in or refresh mechanism. It only reuses an existing non-expired official game session from the OS keyring. LavukAuth credentials alone do not satisfy the official game session requirement; launch remains blocked otherwise.
