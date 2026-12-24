<p align="center">
  <img src="crates/windm-app/assets/windm_256x256.png" alt="WinDM Logo" width="96" height="96" />
</p>

<h1 align="center">WinDM</h1>

---

<p align="center">
  <strong>High-performance Windows desktop multi-protocol download manager — HTTP/HTTPS/HTTP3, FTP/FTPS, and BitTorrent with segmented acceleration, crash-safe resume, and native 5-language UI</strong>
</p>

<p align="center">
  <a href="https://github.com/yzbh007/WinDM/releases"><img src="https://img.shields.io/badge/version-v0.2.0-0ea5e9?style=flat-square" alt="version" /></a>
  <a href="https://www.rust-lang.org/"><img src="https://img.shields.io/badge/rust-1.95%2B%20%7C%202024-f97316?style=flat-square&logo=rust&logoColor=white" alt="rust" /></a>
  <a href="https://github.com/yzbh007/WinDM/releases"><img src="https://img.shields.io/badge/platform-Windows%2010%2F11%20(x64)-2563eb?style=flat-square&logo=windows11&logoColor=white" alt="platform" /></a>
  <a href=".cargo/config.toml"><img src="https://img.shields.io/badge/linking-CRT%20Static-0ea5e9?style=flat-square" alt="crt-static" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-22c55e?style=flat-square" alt="license" /></a>
</p>

<p align="center">
  <a href="https://github.com/emilk/egui"><img src="https://img.shields.io/badge/GUI-eframe%20%2F%20egui%200.38-6366f1?style=flat-square&logo=rust&logoColor=white" alt="egui" /></a>
  <a href="https://tokio.rs/"><img src="https://img.shields.io/badge/Async-Tokio-0284c7?style=flat-square&logo=rust&logoColor=white" alt="tokio" /></a>
  <a href="https://github.com/rusqlite/rusqlite"><img src="https://img.shields.io/badge/Storage-rusqlite%200.44%20(SQLite%20WAL)-0f766e?style=flat-square&logo=sqlite&logoColor=white" alt="rusqlite" /></a>
  <a href="https://hyper.rs/"><img src="https://img.shields.io/badge/HTTP-hyper%20%2F%20h3%20%2F%20quinn-0891b2?style=flat-square" alt="hyper" /></a>
  <a href="https://github.com/ikatson/rqbit"><img src="https://img.shields.io/badge/BT-librqbit%209.1-dc2626?style=flat-square" alt="librqbit" /></a>
  <a href="installer/WinDM.iss"><img src="https://img.shields.io/badge/Installer-Inno%20Setup%206.7.4-475569?style=flat-square" alt="inno-setup" /></a>
</p>

<p align="center">
  <a href="README.md">简体中文</a> | <a href="README.zh-TW.md">繁體中文</a> | <strong>English</strong> | <a href="README.ja.md">日本語</a> | <a href="README.ko.md">한국어</a>
</p>

## Screenshots

<p align="center">
  <img src="assets/screenshots/en-new-task.png" alt="WinDM New Download Dialog" width="100%" />
</p>
<p align="center">
  <img src="assets/screenshots/en-downloading.png" alt="WinDM Downloading View" width="100%" />
</p>

## Features

- **Unified Multi-Protocol Engine**
  - Native support for **HTTP/1.1, HTTP/2, HTTP/3 (QUIC)**, **FTP/FTPS**, and **BitTorrent / Magnet**, with `.torrent` preview and metadata caching.
- **Segmented Acceleration & Crash-Safe Resume**
  - Configurable `1..32` concurrent segments, write cache (16 / 64 / 128 MB), sparse/full preallocation, and independent download/upload rate limits.
  - Periodic segment bitmap checkpoints in SQLite WAL for seamless crash-safe resume; built-in file conflict policies (auto-rename / skip / overwrite).
- **Smart Automation & Networking**
  - Clipboard URL monitoring (configurable file extension allowlist and excluded sites) and wildcard batch URL generation.
  - None / System / HTTP / SOCKS5 proxy support and embedded offline DB-IP GeoIP lookup.
- **One-Click Auto Update & Single-Instance Guard**
  - Checks GitHub Releases, detects Portable vs. Installer layout, verifies SHA-256 checksums, and performs atomic in-place replacement with smooth restart.
  - Named-mutex single-instance guard brings the existing window to the foreground when launched again.
- **Native Desktop Experience**
  - Hot-switchable **Simplified Chinese / Traditional Chinese / English / Japanese / Korean** UI with Dark & Light themes.
  - `wgpu` GPU-accelerated rendering (OpenGL / DX12 on Windows), `mimalloc` allocator, and `+crt-static` linking (no VC++ Redistributable required).

---

## Installation

Download from [Releases](https://github.com/yzbh007/WinDM/releases/latest):

- **Installer**: `WinDM-Setup-<version>-windows-x64.exe` (5-language wizard, per-user install supported, upgrades preserve settings and history)
- **Portable**: `WinDM-<version>-windows-x64-portable.zip` (extract and run `windm.exe`)

---

## Tech Stack

| Component | Crates / Technology | Purpose |
| :--- | :--- | :--- |
| Desktop GUI | `eframe 0.38`, `egui 0.38`, `lucide-icons` | `wgpu`-accelerated UI, sidebar & inspector |
| Async Runtime | `tokio 1`, `mimalloc 0.1` | Task scheduling & high-throughput allocation |
| HTTP Engine | `hyper 1`, `rustls 0.23`, `quinn 0.11`, `h3` | HTTP/1.1, HTTP/2, HTTP/3 (QUIC) downloads |
| FTP / BT Engines | `suppaftp 13`, `librqbit 9.1` | FTP/FTPS and BitTorrent / Magnet |
| Storage & Verify | `rusqlite 0.44` (`bundled`), `sha2 0.11`, `serde` | SQLite WAL queue/settings, SHA-256 verification |
| Platform & i18n | `windows 0.61`, `rust-i18n 4`, `maxminddb 0.34` | Single-instance, clipboard, proxy, GeoIP, 5 locales |

---

## Build & Release

### Local Development & Testing

```powershell
# Format code (follows max_width = 120 in rustfmt.toml)
cargo fmt --all
cargo fmt --all -- --check

# Static analysis (Clippy)
cargo clippy --workspace --all-targets -- -D warnings

# Run all unit tests
cargo test --workspace --locked

# Security advisory audit (matches audit.yml, reads .cargo/audit.toml)
cargo install --locked cargo-audit   # install once
cargo audit

# Build Release binary
cargo build --release --locked

# Launch desktop GUI (Debug / Release)
cargo run
cargo run --release
```

### Automated Release (GitHub Actions)

Pushing a `v*` tag (e.g. `v0.2.0`) triggers [.github/workflows/release.yml](.github/workflows/release.yml) on `windows-latest` to run tests, build the release binary, compile [installer/WinDM.iss](installer/WinDM.iss), package the portable `.zip` and `SHA256SUMS.txt`, and publish to **GitHub Releases**.

---

## FAQ

<details>
<summary><strong>1. How do I change language, theme, or UI scale?</strong></summary>

On first launch, WinDM follows the system locale (falling back to English for locales outside Chinese / Japanese / Korean) and defaults to the Light theme. You can hot-switch language and UI scale in **Settings**, and toggle Dark / Light theme from the top-right button with immediate effect.

</details>

<details>
<summary><strong>2. How do I configure WinDM with proxy tools like v2rayN or Clash?</strong></summary>

- If your proxy tool enables **System Proxy**, select **System** under **Settings → Network Proxy**.
- If **TUN mode** is active, keep WinDM on **None (Direct)** since traffic is already captured at the virtual adapter level.
- To configure manually, choose **SOCKS5** (recommended) or **HTTP**, enter `127.0.0.1` and the tool's listening port (e.g. `10808` for v2rayN / `7890` for Clash), and click **Test Proxy**.

</details>

<details>
<summary><strong>3. How do I download password-protected FTP or HTTP resources?</strong></summary>

Check **Use authorization (HTTP / non-anonymous FTP login)** in the **New Download** dialog and enter your credentials. If a URL contains `user:pass@`, WinDM automatically strips and encrypts the credentials via Windows DPAPI.

</details>

<details>
<summary><strong>4. Why don't BitTorrent / Magnet tasks follow the File Conflict Policy?</strong></summary>

Auto-rename / Skip / Overwrite policies currently apply only to **HTTP / HTTPS / FTP** tasks. BitTorrent and Magnet downloads rely on the torrent metadata's fixed directory layout and piece hashes (SHA-1/SHA-256), so `librqbit` handles existing files directly to support resume verification and seeding.

</details>

<details>
<summary><strong>5. Why isn't eD2k (eMule / eDonkey) supported?</strong></summary>

The eD2k ecosystem has largely declined, with very few active servers/peers and no actively maintained modern Rust implementation. Most P2P sharing has moved to **BitTorrent / Magnet**, while direct downloads rely on **HTTP/HTTPS/HTTP3** and **FTP/FTPS**, so WinDM focuses on keeping those three protocols fast and reliable.

</details>

<details>
<summary><strong>6. Do I need the VC++ Redistributable? What's the difference between Installer and Portable?</strong></summary>

No extra runtime is needed — release builds link the CRT statically (`+crt-static`). The Installer provides a 5-language wizard and preserves settings/history on upgrade; the Portable zip runs anywhere and in-app updates automatically detect the matching package.

</details>

---

## License

Released under the [MIT License](LICENSE).
