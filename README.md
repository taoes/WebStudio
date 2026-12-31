🇺🇸 **English** | [🇨🇳 中文](README-ZN.md)

# WebStudio

WebStudio is a self-hosted server management panel. The backend is written in Rust with [Axum](https://github.com/tokio-rs/axum) and serves the `/api` endpoints; the frontend is built with React and TDesign. A release is a **single executable** — the web UI is compiled into the binary, so you only need to copy that one file to run it.

## Features

- **Dynamic DNS (DDNS)**: sync A / AAAA records per task. The IP can come from a query URL or from a local network interface. Alibaba Cloud and Cloudflare are supported.
- **Port forwarding**: forward local ports to target addresses, with rate limiting and access logs.
- **Web service (reverse proxy)**: forward HTTP requests to backends by listening port and Host.
- **Wake-on-LAN (WOL)**: send magic packets to wake devices on the LAN.
- **IP access control**: restrict access sources with allow and deny lists.
- **Web terminal**: connect to a local shell, or to SSH and Telnet sessions, from the browser.
- **File service**: shared directories, user management and WebDAV.
- **System status**: an overview of CPU, memory, disk and network.

## Quick start

### Option 1: Release package (recommended)

```bash
# Run from the repository root. This builds the frontend first, then embeds it into the server.
build/package.sh

# Extract the tar.gz from build/output/, then run the webstudio-server binary inside it.
./webstudio-server
```

By default the server listens on `127.0.0.1:9409`. Set `WEBSTUDIO_ADDR=0.0.0.0:9409` to allow access from the LAN. See [build/README.md](build/README.md) for packaging options and notes.

### Option 2: Docker

```bash
build/docker-build.sh   # builds the image webstudio:<version>
build/docker-run.sh     # interactive start; host network mode is recommended
```

### Option 3: From source

```bash
# Backend: listens on 127.0.0.1:9409 by default
cd server && cargo run

# Frontend: the dev server runs on port 3003; the API base URL is VITE_API_BASE_URL in web/.env.development
cd web && npm ci && npm run dev
```

## Configuration

The server is configured with environment variables and TOML files. The full list is in [server/README.md](server/README.md). Common variables:

| Variable | Default | Description |
| --- | --- | --- |
| `WEBSTUDIO_ADDR` | `127.0.0.1:9409` | Listen address |
| `WEBSTUDIO_CONFIG_DIR` | `data/config` next to the binary | TOML config directory (`auth.toml`, `ddns.toml`, ...) |
| `WEBSTUDIO_LOG_DIR` | `data/log` next to the binary | Runtime log directory |

## Project layout

```text
server/   Backend (Rust + Axum). Serves /api and hosts the built frontend
web/      Frontend (Vite + React + TypeScript + TDesign React)
build/    Packaging, Docker build and run scripts
docs/     Design and implementation notes
```

Design notes: [Port forwarding](docs/portforward.md), [Web service (reverse proxy)](docs/webservice.md), [lucky reference](docs/lucky-implementation.md) (Chinese), [Settings backlog](docs/settings-backlog.md) (Chinese).

## Development

- Backend tests: `cd server && cargo test`
- Frontend build and type check: `cd web && npm run build && npx tsc --noEmit`
- After changing frontend code, rebuild the package: the frontend assets are embedded into the binary at build time.

## License

This project is licensed under the [MIT License](LICENSE).
