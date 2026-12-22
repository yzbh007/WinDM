<p align="center">
  <img src="crates/windm-app/assets/windm_256x256.png" alt="WinDM Logo" width="96" height="96" />
</p>

<h1 align="center">WinDM</h1>

---

<p align="center">
  <strong>高效能 Windows 桌面端多協定下載管理器 — 支援 HTTP/HTTPS/HTTP3、FTP/FTPS 與 BitTorrent，多執行緒分段加速、斷點續傳、五語原生介面</strong>
</p>

<p align="center">
  <a href="https://github.com/yzbh007/WinDM/releases"><img src="https://img.shields.io/badge/version-v0.1.0-0ea5e9?style=flat-square" alt="version" /></a>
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
  <a href="README.md">简体中文</a> | <strong>繁體中文</strong> | <a href="README.en.md">English</a> | <a href="README.ja.md">日本語</a> | <a href="README.ko.md">한국어</a>
</p>

## 功能特色

- **多協定統一引擎**
  - 原生支援 **HTTP/1.1、HTTP/2、HTTP/3 (QUIC)**、**FTP/FTPS** 與 **BitTorrent / Magnet**，內建 `.torrent` 預覽與中繼資料快取。
- **多執行緒分段加速與安全斷點續傳**
  - 可設定 `1..32` 執行緒並行分段、寫入快取（16 / 64 / 128 MB）、稀疏/完整預配置模式，以及下載/上傳雙向限速。
  - 定時將分段點陣圖持久化至 SQLite WAL，當機或斷電後可無縫續傳；內建檔案衝突策略（自動重新命名 / 略過 / 覆寫）。
- **自動化與網路能力**
  - 剪貼簿下載連結智慧監聽（支援副檔名清單與站台排除規則）、批次規則 URL 產生。
  - 支援無代理 / 系統代理 / HTTP / FTP / SOCKS5 代理，內建離線 DB-IP GeoIP 資料庫（編譯期靜態內嵌）。
- **一鍵應用程式內更新與單執行個體保護**
  - 內建 GitHub Releases 更新檢查，自動識別可攜版 / 安裝版，支援 SHA-256 驗證、原地原子替換與平滑重啟。
  - 單執行個體命名互斥鎖保護，重複雙擊自動喚醒並前置既有視窗。
- **原生桌面體驗與五語支援**
  - 原生支援 **简体中文 / 繁體中文 / English / 日本語 / 한국어** 即時切換與深淺雙主題；`wgpu` 硬體加速優先（Windows 預設 OpenGL / DX12）。
  - 使用 `mimalloc` 全域配置器與 `+crt-static` 靜態連結 CRT，無需額外安裝 VC++ 執行階段。

---

## 安裝與使用

前往 [Releases](https://github.com/yzbh007/WinDM/releases/latest) 下載：

- **安裝程式版**：`WinDM-Setup-<version>-windows-x64.exe`（五語安裝精靈，覆蓋升級完整保留設定與紀錄）
- **綠色可攜版**：`WinDM-<version>-windows-x64-portable.zip`（解壓後直接執行 `windm.exe`）

---

## 技術堆疊總覽

| 模組 | 核心技術 / Crate | 用途說明 |
| :--- | :--- | :--- |
| 桌面 GUI | `eframe 0.38`, `egui 0.38`, `lucide-icons` | `wgpu` 硬體加速介面、側邊欄與檢查器 |
| 非同步執行環境 | `tokio 1`, `mimalloc 0.1` | 多任務排程與高效記憶體配置 |
| HTTP 引擎 | `hyper 1`, `rustls 0.23`, `quinn 0.11`, `h3` | HTTP/1.1, HTTP/2, HTTP/3 (QUIC) 分段下載 |
| FTP / BT 引擎 | `suppaftp 13`, `librqbit 9.1` | FTP/FTPS 與 BitTorrent / Magnet |
| 持久化與驗證 | `rusqlite 0.44` (`bundled`), `sha2 0.11`, `serde` | SQLite WAL 佇列與設定、更新包 SHA-256 驗證 |
| 平台與在地化 | `windows 0.61`, `rust-i18n 4`, `maxminddb 0.34` | 單執行個體、剪貼簿、系統代理、離線 GeoIP、五語切換 |

---

## 從原始碼建置與發佈

### 本機開發與測試

```powershell
# 程式碼格式化（遵循 rustfmt.toml 中的 max_width = 120）
cargo fmt --all
cargo fmt --all -- --check

# 靜態程式碼檢查（Clippy）
cargo clippy --workspace --all-targets -- -D warnings

# 執行全部單元測試
cargo test --workspace --locked

# 安全漏洞稽核（與 GitHub Actions audit.yml 一致，會自動讀取 .cargo/audit.toml）
cargo install --locked cargo-audit   # 首次執行安裝一次即可
cargo audit

# 建置 Release 版本
cargo build --release --locked

# 啟動桌面 GUI（Debug / Release）
cargo run
cargo run --release
```

### 自動化發佈（GitHub Actions）

推送以 `v` 開頭的版本標籤（如 `v0.1.0`）時，[.github/workflows/release.yml](.github/workflows/release.yml) 會自動在 `windows-latest` 上完成測試、建置、編譯 [installer/WinDM.iss](installer/WinDM.iss) 安裝程式、打包可攜版 `.zip` 與 `SHA256SUMS.txt`，並發佈至 **GitHub Releases**。

---

## 授權條款

採用 [MIT License](LICENSE) 授權。
