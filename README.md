<p align="center">
  <img src="crates/windm-app/assets/windm_256x256.png" alt="WinDM Logo" width="96" height="96" />
</p>

<h1 align="center">WinDM</h1>

---

<p align="center">
  <strong>高性能 Windows 桌面端多协议下载管理器 — 支持 HTTP/HTTPS/HTTP3、FTP/FTPS 与 BitTorrent，多线程分段加速、断点续传、五语原生界面</strong>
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
  <strong>简体中文</strong> | <a href="README.zh-TW.md">繁體中文</a> | <a href="README.en.md">English</a> | <a href="README.ja.md">日本語</a> | <a href="README.ko.md">한국어</a>
</p>

## 界面预览

<p align="center">
  <img src="assets/screenshots/zh-CN-new-task.png" alt="WinDM 新建下载弹窗" width="100%" />
</p>
<p align="center">
  <img src="assets/screenshots/zh-CN-downloading.png" alt="WinDM 下载主界面" width="100%" />
</p>

## 功能特性

- **多协议统一引擎**
  - 原生支持 **HTTP/1.1、HTTP/2、HTTP/3 (QUIC)**、**FTP/FTPS** 与 **BitTorrent / Magnet**，内置 `.torrent` 预览与元数据缓存。
- **多线程分段加速与安全断点续传**
  - 可配置 `1..32` 线程并发分段、写入缓存（16 / 64 / 128 MB）、稀疏/完整预分配模式，以及下载/上传双通道限速。
  - 定时将分段位图持久化至 SQLite WAL，断电或崩溃后可无缝续传；内置文件冲突策略（自动重命名 / 跳过 / 覆盖）。
- **省心的自动化与网络能力**
  - 剪贴板下载链接智能监听（支持扩展名白名单与站点排除规则）、批量规则 URL 生成（序号通配）。
  - 支持无代理 / 系统代理 / HTTP / SOCKS5 代理，内置离线 DB-IP 国家/地区 GeoIP 数据库（编译期静态内嵌）。
- **一键应用内更新与单实例保护**
  - 内置 GitHub Releases 更新检查，自动识别便携版 / 安装版，支持 SHA-256 校验、原地原子替换与平滑重启。
  - 单实例命名互斥量保护，重复双击自动唤醒并前置已有窗口。
- **原生桌面体验与五语支持**
  - 原生支持 **简体中文 / 繁體中文 / English / 日本語 / 한국어** 热切换与深浅双主题；`wgpu` 硬件加速优先（Windows 默认 OpenGL / DX12），异常环境自动降级。
  - 使用 `mimalloc` 全局分配器与 `+crt-static` 静态链接 CRT，无需额外安装 VC++ 运行库。

---

## 安装与使用

### 直接下载使用（推荐）

前往 [Releases](https://github.com/yzbh007/WinDM/releases/latest) 下载适合你的版本：

- **安装程序版**：`WinDM-Setup-<version>-windows-x64.exe`
  - 五语安装向导，支持无需管理员权限的当前用户安装，覆盖升级完整保留配置与下载历史。
- **绿色便携版**：`WinDM-<version>-windows-x64-portable.zip`
  - 解压后直接运行 `windm.exe`。

---

## 技术栈总览

| 模块 | 核心技术 / Crate | 用途说明 |
| :--- | :--- | :--- |
| 桌面 GUI | `eframe 0.38`, `egui 0.38`, `lucide-icons` | `wgpu` 硬件加速界面、现代双栏/侧栏布局与检查器 |
| 异步运行时 | `tokio 1`, `mimalloc 0.1` | 多任务调度、高吞吐内存分配 |
| HTTP 引擎 | `hyper 1`, `rustls 0.23`, `quinn 0.11`, `h3` | HTTP/1.1, HTTP/2, HTTP/3 (QUIC) 多线程分段下载 |
| FTP / BT 引擎 | `suppaftp 13`, `librqbit 9.1` | FTP/FTPS 与 BitTorrent / Magnet 下载做种 |
| 持久化与校验 | `rusqlite 0.44` (`bundled`), `sha2 0.11`, `serde` | SQLite WAL 队列与配置存储、更新包 SHA-256 校验 |
| 平台与本地化 | `windows 0.61`, `rust-i18n 4`, `maxminddb 0.34` | 单实例、剪贴板、系统代理、离线 GeoIP、五语热切换 |

---

## 工作区结构

```text
crates/
  windm-core/         # 数据模型、队列策略、限速、批处理与设置结构
  windm-platform/     # 单实例、剪贴板、字体、GeoIP、系统代理、对话框与遥测
  windm-storage/      # SQLite WAL 持久化与分片磁盘写入器
  windm-engine-http/  # HTTP/1.1, HTTP/2, HTTP/3 分段下载与传输层
  windm-engine-ftp/   # FTP / FTPS 引擎
  windm-engine-bt/    # BitTorrent / Magnet 引擎
  windm-app/          # eframe/egui 桌面 UI、运行时调度与自动更新
```

---

## 从源码构建与发布

### 本地开发与测试

```powershell
# 代码格式化（遵循 rustfmt.toml 中的 max_width = 120）
cargo fmt --all
cargo fmt --all -- --check

# 静态代码检查（Clippy）
cargo clippy --workspace --all-targets -- -D warnings

# 运行全部单元测试
cargo test --workspace --locked

# 安全漏洞审计（与 GitHub Actions audit.yml 一致，会自动读取 .cargo/audit.toml）
cargo install --locked cargo-audit   # 首次运行安装一次即可
cargo audit

# 构建 Release 版本
cargo build --release --locked

# 启动桌面 GUI（Debug / Release）
cargo run
cargo run --release
```

### 自动化发布（GitHub Actions）

推送以 `v` 开头的版本标签（如 `v0.2.0`）时，[.github/workflows/release.yml](.github/workflows/release.yml) 会自动在 `windows-latest` 上完成以下流程：
1. 运行 `cargo test --workspace --locked` 与 `cargo build --release --locked -p windm-app`；
2. 校验 Git Tag 与根 `Cargo.toml` 的 `[workspace.package].version` 一致；
3. 编译 [installer/WinDM.iss](installer/WinDM.iss) 生成 `.exe` 安装程序，同时打出便携版 `.zip` 与 `SHA256SUMS.txt`；
4. 自动发布到 **GitHub Releases**。

---

## 常见问题（FAQ）

<details>
<summary><strong>1. 如何切换界面语言、主题与界面缩放？</strong></summary>

首次启动会自动跟随系统语言（中 / 日 / 韩以外默认使用 English），默认浅色主题。随时可在 **全局设置** 中热切换语言与 UI 缩放比例，点击窗口右上角按钮可切换深 / 浅色主题，更改即时生效。

</details>

<details>
<summary><strong>2. 使用 v2rayN / Clash 等代理工具时如何配置？</strong></summary>

- 开启「自动配置系统代理」时，在 **全局设置 → 网络代理** 中选择 **系统** 即可自动跟随。
- 开启 **TUN 模式** 时，流量已在虚拟网卡层接管，保持 **无（直连）** 即可。
- 如需手动指定，选择 **SOCKS5**（推荐）或 **HTTP**，主机填 `127.0.0.1`，端口填代理软件实际监听端口（常见如 v2rayN `10808` / Clash `7890`），点击 **测试代理** 验证连通性。

</details>

<details>
<summary><strong>3. 如何下载需要用户名和密码的 FTP / HTTP 资源？</strong></summary>

在 **新建下载** 弹窗中勾选 **使用授权（HTTP / 非匿名 FTP 登录）** 并填写账号和密码即可。若 URL 中已包含 `user:pass@`，WinDM 会自动剥离凭据并使用 Windows DPAPI 加密保存。

</details>

<details>
<summary><strong>4. 为什么 BitTorrent / 磁力下载不遵循「文件冲突策略」？</strong></summary>

自动重命名 / 跳过 / 覆盖策略目前仅对 **HTTP / HTTPS / FTP** 任务生效。BitTorrent 与磁力任务依赖种子元数据定义的固定目录结构与分片校验（SHA-1/SHA-256），因此交由 `librqbit` 引擎直接校验复用已有文件并支持断点续传与做种。

</details>

<details>
<summary><strong>5. 为什么不支持 eD2k（电驴 / eMule）下载协议？</strong></summary>

eD2k 协议生态已逐渐老化，活跃服务器与节点极少，也缺乏维护完善的现代 Rust 实现。目前主流 P2P 资源已基本迁移至 **BitTorrent / Magnet**，直链资源则以 **HTTP/HTTPS/HTTP3** 与 **FTP/FTPS** 为主，因此 WinDM 聚焦于这三大主流协议，避免引入低收益的历史协议包袱。

</details>

<details>
<summary><strong>6. 需要额外安装 VC++ 运行库吗？便携版和安装版有什么区别？</strong></summary>

不需要。Release 构建采用 `+crt-static` 静态链接 CRT，开箱即用。安装版提供五语向导并保留配置与历史进行覆盖升级；便携版解压即用，应用内更新会自动识别对应版本。

</details>

---

## 许可证

基于 [MIT License](LICENSE) 开源。
