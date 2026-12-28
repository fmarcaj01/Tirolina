# Tirolina

**English** | [Español](README.es.md)

Send files and folders straight from one PC to another. No cloud: transfers are direct and encrypted.
The app is available in Spanish, English, French, German, Chinese and Russian.

![Receiving a file](docs/transferencia.png)

| Request from someone new | Settings: themes and fonts | Neon theme |
|---|---|---|
| ![Request](docs/peticion.png) | ![Settings](docs/ajustes.png) | ![Neon](docs/neon.png) |

## Download

Get `Tirolina_x.y.z_x64-setup.exe` from the [latest release](https://github.com/fmarcaj01/Tirolina/releases/latest). 64-bit Windows 10 or 11.
The installer has no Windows code-signing certificate, so SmartScreen may warn you.

## How to use it

1. Install it on both PCs. When Windows Firewall asks, allow access.
2. Exchange IDs and add each other as contacts.
3. Drop files or folders, use the buttons, or copy them in Explorer and press Ctrl+V.

Both sides need Tirolina open; closing the window keeps it in the tray.
If the connection drops it retries and resumes where it left off.

## Features

- Files and folders of practically any size, verified block by block (BLAKE3).
- Each install has its own ID (Ed25519 key); contacts can be auto-accepted, or you can receive from contacts only.
- Works on the local network without internet (mDNS), and across the internet through [iroh](https://www.iroh.computer).
  If a direct connection is not possible, traffic goes encrypted through a shared relay, which is slow.
- Elapsed time, speed, ETA and whether the disk or the network is the bottleneck.
- Five themes, three fonts, six languages.
- “Send with Tirolina” in the Explorer right-click menu (under “Show more options” on Windows 11).
- Optional start with Windows, straight to the tray.
- The installed version updates itself from GitHub releases, checking the signature.

## Speed

The slowest link sets the pace: either disk, the network, or the sender's upload. Gigabit Ethernet gives about
110 MB/s; Wi-Fi is usually well below its advertised figure. Use a cable for big transfers.

## Security

Your identity is `%APPDATA%\\dev.tirolina.desktop\\identity.key`: never share it. Connections are encrypted and
authenticated both ways (QUIC + TLS 1.3). Only accept files from people you trust.

## Build

With Rust and the Visual Studio C++ tools:

```
cargo test -p tirolina-core
cd app
npx @tauri-apps/cli@2 build
```

Signed updater files need `TAURI_SIGNING_PRIVATE_KEY`. To publish a release, bump the version in
`app/src-tauri/tauri.conf.json` and both `Cargo.toml` files and push to `main`; GitHub Actions does the rest.

Screenshots were taken with the Linux build. The Barlow, Outfit and Chakra Petch fonts are under the OFL licence.
