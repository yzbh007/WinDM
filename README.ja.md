<p align="center">
  <img src="crates/windm-app/assets/windm_256x256.png" alt="WinDM Logo" width="96" height="96" />
</p>

<h1 align="center">WinDM</h1>

---

<p align="center">
  <strong>高性能 Windows デスクトップ向けマルチプロトコルダウンローダー — HTTP/HTTPS/HTTP3、FTP/FTPS、BitTorrent 対応、マルチスレッド分割加速・レジューム・5言語ネイティブ UI</strong>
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
  <a href="README.md">简体中文</a> | <a href="README.zh-TW.md">繁體中文</a> | <a href="README.en.md">English</a> | <strong>日本語</strong> | <a href="README.ko.md">한국어</a>
</p>

## スクリーンショット

<p align="center">
  <img src="assets/screenshots/ja-new-task.png" alt="WinDM 新規ダウンロードダイアログ" width="100%" />
</p>
<p align="center">
  <img src="assets/screenshots/ja-downloading.png" alt="WinDM ダウンロード画面" width="100%" />
</p>

## 主な機能

- **マルチプロトコル統合エンジン**
  - **HTTP/1.1、HTTP/2、HTTP/3 (QUIC)**、**FTP/FTPS**、**BitTorrent / Magnet** をネイティブサポート。`.torrent` プレビューとメタデータキャッシュを内蔵。
- **マルチスレッド分割加速＆安全なレジューム**
  - `1..32` 並列セグメント、書き込みキャッシュ（16 / 64 / 128 MB）、スパース/フル事前確保、上下別々の帯域制限に対応。
  - SQLite WAL への定期チェックポイントによりクラッシュ後も安全に再開可能。
- **自動化＆ネットワーク機能**
  - クリップボード URL 監視（拡張子フィルタ・除外サイト設定）と連番バッチ URL 生成。
  - なし / システム / HTTP / SOCKS5 プロキシおよび埋め込みオフライン GeoIP（DB-IP）に対応。
- **ワンクリック自動更新＆多重起動防止**
  - GitHub Releases から更新を確認し、ポータブル版／インストーラー版を自動判別。SHA-256 検証後に安全に差し替えて再起動します。
  - 名前付きミューテックスで多重起動を防ぎ、再起動時は既存ウィンドウを前面に表示します。
- **ネイティブデスクトップ体験**
  - **簡体字中国語 / 繁体字中国語 / 英語 / 日本語 / 韓国語** の即時切替、ダーク/ライトテーマ対応、`+crt-static` 静的リンクで VC++ ランタイム不要。

---

## インストール

[Releases](https://github.com/yzbh007/WinDM/releases/latest) からダウンロード：

- **インストーラー版**：`WinDM-Setup-<version>-windows-x64.exe`（5言語ウィザード、設定・履歴を保持して上書き更新）
- **ポータブル版**：`WinDM-<version>-windows-x64-portable.zip`（展開して `windm.exe` を実行）

---

## ビルドとリリース

### ローカル開発とテスト

```powershell
# コードフォーマット（rustfmt.toml の max_width = 120 に準拠）
cargo fmt --all
cargo fmt --all -- --check

# 静的解析（Clippy）
cargo clippy --workspace --all-targets -- -D warnings

# ユニットテスト実行
cargo test --workspace --locked

# セキュリティ監査（audit.yml と同様、.cargo/audit.toml を自動参照）
cargo install --locked cargo-audit   # 初回のみ
cargo audit

# Release ビルド
cargo build --release --locked

# デスクトップ GUI を起動（Debug / Release）
cargo run
cargo run --release
```

### 自動リリース（GitHub Actions）

`v*` タグ（例：`v0.2.0`）をプッシュすると、[.github/workflows/release.yml](.github/workflows/release.yml) が `windows-latest` 上でテスト・ビルド・[installer/WinDM.iss](installer/WinDM.iss) のコンパイル・ポータブル版 `.zip` と `SHA256SUMS.txt` の生成・**GitHub Releases** への公開を自動実行します。

---

## よくある質問（FAQ）

<details>
<summary><strong>1. 言語・テーマ・UI スケールの切り替え方法は？</strong></summary>

初回起動時はシステム言語に自動追従します（中国語・日本語・韓国語以外は English がデフォルト）。デフォルトはライトテーマです。**全体設定** から言語と UI スケールを即時切り替えでき、右上のボタンでダーク / ライトテーマを切り替えられます。

</details>

<details>
<summary><strong>2. v2rayN や Clash などのプロキシツールと併用するには？</strong></summary>

- プロキシツール側で「システムプロキシ」を有効にしている場合は、**全体設定 → ネットワークプロキシ** で **システム** を選択してください。
- **TUN モード** を使用している場合は仮想アダプターで処理されるため、WinDM 側は **なし（直接接続）** のままで問題ありません。
- 手動設定する場合は **SOCKS5**（推奨）または **HTTP** を選び、`127.0.0.1` と実際のポート（例：v2rayN `10808` / Clash `7890`）を入力して **プロキシテスト** を実行してください。

</details>

<details>
<summary><strong>3. ユーザー名・パスワードが必要な FTP / HTTP リソースをダウンロードするには？</strong></summary>

**新規ダウンロード** ダイアログで **認証を使用（HTTP / FTP ログイン）** をチェックし、アカウント情報を入力してください。URL に `user:pass@` が含まれている場合も自動的に分離し、Windows DPAPI で暗号化して保存します。

</details>

<details>
<summary><strong>4. BitTorrent / Magnet で「ファイル重複時の動作」が適用されないのはなぜ？</strong></summary>

自動リネーム / スキップ / 上書きの各ポリシーは現在 **HTTP / HTTPS / FTP** タスクのみに適用されます。BitTorrent と Magnet はトレントメタデータの固定ディレクトリ構成とピース検証（SHA-1/SHA-256）に依存するため、レジューム検証やシーディングのために `librqbit` エンジンが直接既存ファイルを扱います。

</details>

<details>
<summary><strong>5. eD2k（eMule）プロトコルに対応していないのはなぜですか？</strong></summary>

eD2k のエコシステムは縮小しており、稼働中のサーバーやピアが非常に少なく、保守されたモダンな Rust 実装もありません。現在の主流は P2P が **BitTorrent / Magnet**、直接ダウンロードが **HTTP/HTTPS/HTTP3** と **FTP/FTPS** であるため、WinDM はこれら主要 3 プロトコルの品質と性能に注力しています。

</details>

<details>
<summary><strong>6. VC++ ランタイムのインストールは必要ですか？ポータブル版とインストーラー版の違いは？</strong></summary>

不要です。Release ビルドは `+crt-static` で静的リンクされています。インストーラー版は 5 言語ウィザード付きで設定や履歴を保持して上書き更新でき、ポータブル版は展開するだけですぐ使え、アプリ内更新も自動で対応形式を判別します。

</details>

---

## ライセンス

[MIT License](LICENSE) の下で公開されています。
