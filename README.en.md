# Wormland

[Русский](README.md)

Wormland is a turn-based 3D game set on destructible islands. Play against bots or join an online match with up to ten players. The game features seven biomes, six modes, 18 weapons and gadgets, and a wardrobe with skins purchased using W-Coins. The client is built with Rust, Bevy, and Egui.

## Install and build

Download packages from a successful [Client bundles](https://github.com/Sharzhukov/wormland/actions/workflows/client-bundles.yml) run. Pull request artifacts are for testing. Use [GitHub Releases](https://github.com/Sharzhukov/wormland/releases) for installation, or artifacts from a successful `main` run if no suitable release exists. To build locally, clone the repository and run the command for your OS from the repository root.

| OS | Command | Output in `dist/` |
| --- | --- | --- |
| macOS (CI: Apple Silicon) | `bash scripts/package.sh` | `Wormland.app` and ZIP |
| Windows x64 | `powershell -ExecutionPolicy Bypass -File scripts/package.ps1` | `Wormland.exe` and ZIP |
| Ubuntu / Debian | `bash scripts/package.sh` | `.deb` package |

See the [build guide (Russian)](deploy/RELEASE-BUILDS.md) for dependencies and macOS signing requirements.

To run the client from source:

```sh
cargo run --locked --release -p worms3d-client
```

## Multiplayer

- **Public lobbies.** Open “Публичные лобби” in the client and join a room or select “Создать на VPS” to create one. Active rooms also appear in the [Wormland directory](https://wormland.clashcloud.dev/).
- **LAN or Radmin VPN.** On the host computer, choose “Создать локальный сервер (LAN / Radmin)”. Other players can select “Подключиться по имени / адресу” from the public lobby screen and enter the host address and game port.

## VPS deployment

The [HestiaCP deployment guide (Russian)](deploy/Hestia-Registry.md) covers DNS, Nginx, systemd, TCP game ports, and SSH access to the admin panel. The Nginx templates and systemd unit are in [deploy/hestia-registry](deploy/hestia-registry/).

```sh
cargo build --locked --release -p worms3d-directory -p worms3d-server
```

`worms3d-directory` lists public sessions and manages VPS lobbies. `worms3d-server` runs a standalone game server. To start a dedicated server with a local admin panel:

```sh
./target/release/worms3d-server --mode web --port 7777 --web-bind 127.0.0.1:7780
```

Use `WORMS3D_ADMIN_PASSWORD` to set a persistent password as described in the deployment guide.

## Controls

| Input | Action |
| --- | --- |
| WASD, Space, Backspace | Move, jump, backflip |
| Right mouse + mouse movement, mouse wheel | Aim and zoom |
| 1 / 2 / 3 | Over-the-shoulder view, tactical orbit, island overview |
| Left mouse / Enter | Fire or hold to charge |
| Tab / Esc | Arsenal or match menu |
