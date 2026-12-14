<div align="center">
    <img src="assets/images/logo-transparent.png" width="80"/>
</div>

## Rustrest API Testing Platform

Rustrest is an open-source, cross-platform native API testing platform written in Rust.

Rustrest is native, with fastest boot times. It consumes less memory and CPU resources than any other API testing platform out there.

Rustrest provides storage and collboration via Local, Git And Cloud. It supports Postman compatible JSON collections. And supports many other formats using Rustrest's plugins.
You can use Git or any version control system to manage your collections.

[Download Rustrest](https://github.com/SojebSikder/rustrest/releases)

![Rustrest](screenshots/Screenshot1.png)

## Why Rustrest?

Modern API clients like Postman or Insomnia carry massive resource overhead. Rustrest is designed for developers who prefer speed and simplicity:

- **Zero Bloat**: Built natively without heavy web-browser runtimes.
- **Resource Efficient**: Low memory footprint and instant startup times.
- **Focused**: Just what you need to test APIs, nothing you don't.
- **Postman Compatible**: You can import Postman collections (including scripts) directly into Rustrest.

## Features

- Fast, Native, Lightweight, and instant startup time.
- **HTTP Methods**: GET, POST, PUT, DELETE, PATCH, HEAD, OPTIONS and CUSTOM
- Supports WebSocket, gRPC, GraphQL, Server-side events
- **Test APIs** using test suites
- **Local Vault**: Local storage for collections and other resources
- **Git-native**: Collaborate via Git or any other version control system
- **Self-hosted Cloud**: Self-hosted cloud for team collaboration
- **Docs Publishing**: Docs generation and publishing for your APIs
- **Postman Compatible**: Import Postman collections, environments and scripts
- **Remote Development over SSH**: Remote development using SSH for accessing collections on remote servers.
- **AI Agent**: AI agent for AI backed API testing, can be installed as plugin, No AI bloat.
- **Plugins**: Extend functionality with plugins
- **Themes**: Supports Zed code editor compatible themes in rustrest
- And many more...

## Installation

### Linux / macOS

Run the install script to download the latest release, verify its checksum, and install the `rustrest` binary to `~/.local/bin`:

```bash
curl --proto '=https' --tlsv1.2 -LsSf https://raw.githubusercontent.com/SojebSikder/rustrest/main/install.sh | sh
```

Make sure `~/.local/bin` is on your `PATH`, then run:

```bash
rustrest
```

You can pin a specific version or change the install directory via environment variables:

```bash
VERSION=v0.2.6 INSTALL_DIR="$HOME/bin" curl --proto '=https' --tlsv1.2 -LsSf https://raw.githubusercontent.com/SojebSikder/rustrest/main/install.sh | sh
```

To uninstall, run the uninstall script (add `PURGE=1` to also delete workspaces, sessions and plugins):

```bash
curl --proto '=https' --tlsv1.2 -LsSf https://raw.githubusercontent.com/SojebSikder/rustrest/main/uninstall.sh | PURGE=1 sh
```

### Windows

Download the `.zip` from the [Releases page](https://github.com/SojebSikder/rustrest/releases), extract it, and run `rustrest.exe`.

### Build from source

```bash
git clone https://github.com/SojebSikder/rustrest.git
cd rustrest
cargo run --release
```

## Documentation

- [Plugin Development Guide](docs/plugin-development.md) - installing plugins, and building your own.
- [Cloud Setup Guide](docs/cloud-setup.md) - setting up Rustrest cloud server.

## Trademark

### Name

`Rustrest` is a trademark of [Sojeb Sikder](https://sojebsikder.me).

### Logo

This logo is sourced from [OpenMoji](https://openmoji.org/library/emoji-1F680/). License: [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

## Contribute

See [CONTRIBUTING.md](CONTRIBUTING.md) for details on how to contribute to Rustrest.
