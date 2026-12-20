# LavukAuth

LavukAuth is a Java 21 Velocity plugin targeting Velocity API 4.0.0. It exposes a loopback-only HTTPS-proxied API for the Lavuk Launcher and delegates password checks to LimboAuth. It does not read LimboAuth tables, implement a hash format, or contain database credentials.

## Build

From this directory, run:

```powershell
mvn clean verify
```

The shaded plugin is produced at `target\LavukAuth.jar`. The Maven tests cover one-use challenge expiry/replay behavior, session expiration/revocation, and rate-limit boundaries. A live LimboAuth account test needs the target Velocity installation.

## Runtime compatibility

The deployed LimboAuth version was not supplied. At startup and login time, LavukAuth checks for LimboAuth's public `LimboAuth.getPlayerDao()`, `AuthSessionHandler.fetchInfo(...)`, and `AuthSessionHandler.checkPassword(...)` APIs. It denies authentication if the plugin is missing or these public methods cannot be invoked. It does not fall back to SQL or guessed hash formats. Check Velocity logs for an explicit unsupported/missing API warning.

The launcher protocol is:

* `POST /api/v1/auth/challenge` — JSON `{ "username": "..." }`; returns a short-lived, one-use nonce.
* `POST /api/v1/auth/login` — JSON `{ "username": "...", "password": "...", "nonce": "..." }`; returns `success`, `username`, a short-lived bearer `token`, and `expires_at` (Unix seconds).
* `GET /api/v1/auth/session` — bearer token check.
* `POST /api/v1/auth/logout` — revokes the bearer token.

Passwords and bearer tokens are not logged. Tokens and challenges are random, held only in memory on Velocity, and disappear when the proxy stops. Login challenges are bound to the username and client IP and consumed before password verification.

## Configure and deploy

1. Copy `target\LavukAuth.jar` into the Velocity `plugins` directory and start the proxy once to create `plugins\lavukauth\config.yml`.
2. Keep the listener bound to loopback (`127.0.0.1:8765`). Do not expose this port or the database port to the internet.
3. Configure either `nginx.conf` or `Caddyfile` for HTTPS and install a valid certificate for `oyna.ejdermc.com.tr`.
4. Configure the launcher API and the public Minecraft server DNS/routing as described in `..\docs\lavuk-auth-deployment.md`.
5. Test the deployed LimboAuth API compatibility and login with a disposable account before opening the endpoint to users.

The launcher refuses TLS certificate errors and does not follow redirects. Reverse-proxy/TLS deployment and live LimboAuth compatibility were not testable in this workspace.
