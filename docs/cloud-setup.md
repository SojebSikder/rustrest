# Rustrest Cloud

Rustrest supports self-hosted cloud team synchronization.

## Setup using Docker

Rustrest cloud image can be pulled from GitHub Container Registry:

```bash
docker pull ghcr.io/sojebsikder/rustrest-cloud:latest
```

We can run migrate db using this command:

```bash
sudo docker run --rm --add-host=host.docker.internal:host-gateway --env-file .env -p 4001:4000 ghcr.io/sojebsikder/rustrest-cloud:latest migrate up
```

And run using this command:

```bash
sudo docker run -d --add-host=host.docker.internal:host-gateway --env-file .env -p 4001:4000 ghcr.io/sojebsikder/rustrest-cloud:latest server
```

Note: ensure .env file is present in the current directory.

.env file content:

```bash
APP_NAME=go-boilerplate
APP_URL=http://localhost:4000
PORT=4000

JWT_SECRET=secret123
JWT_EXPIRY=86400000

DATABASE_URL=postgres://postgres:root@postgres:5432/testdemo?sslmode=disable
REDIS_URL="rediss://user:password@host:6379"

# general per-IP limit across the API (/health and /metrics are exempt)
RATE_LIMIT_MAX_REQUESTS=300
RATE_LIMIT_DURATION=1m
# login attempts per IP+email (an IP gets 5x across all emails), and registrations per IP
AUTH_RATE_LIMIT_MAX_ATTEMPTS=10
AUTH_RATE_LIMIT_DURATION=15m
# Comma-separated proxy IPs/CIDRs allowed to set X-Forwarded-For (e.g. nginx). Empty = trust none.
TRUSTED_PROXIES=

ACCESS_TOKEN_TTL=1h
REFRESH_TOKEN_TTL=720h
REFRESH_REUSE_GRACE=30s
```

## Switching servers

The server dropdown in the Cloud dialog lists every server you've used. Pick
**Add server...** to add another (e.g. a self-hosted one), and **Remove** to forget one.
Switching keeps your sign-in for the server you leave, so switching back needs no password.

Cloud collections and environments stay tied to the server they came from. While
another server is active they keep working as local copies, and their right-click menu
offers **Switch to Its Cloud Server**.

## Published docs

Any cloud collection can be published as a hosted documentation site: right-click
the collection and pick **Publish Docs...**, or press **Publish...** on its Docs tab.
Publishing needs the editor role in the collection's team.

- **Access**: public, or protected by a password (visitors unlock it once per browser for 7 days).
- **Content**: built from the collection as shown in the app, unsaved edits included.
  Example responses, scripts and collection variables can each be toggled. Press
  **Update Published Docs** to push changes; the site doesn't follow sync automatically.
- **White-labeling**: site title, logo, favicon, accent color, light/dark/auto theme,
  header links, footer text, custom CSS.
- **Custom domain**: enter e.g. `docs.example.com` and save. The app shows a CNAME
  (pointing at your docs host) and a `_rustrest-docs.` TXT record proving ownership;
  press **Verify Domain** once both exist. Terminate TLS for the domain at your proxy
  and forward it to the server with its original `Host` header.

Sites are served at `{DOCS_PUBLIC_URL}/docs/{slug}`. Server settings:

```env
# public origin for docs links (empty = APP_URL)
DOCS_PUBLIC_URL=
# hostname custom domains CNAME to (empty = the host of DOCS_PUBLIC_URL)
DOCS_CNAME_TARGET=
```
