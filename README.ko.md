<p align="center">
  <img src="crates/windm-app/assets/windm_256x256.png" alt="WinDM Logo" width="96" height="96" />
</p>

<h1 align="center">WinDM</h1>

---

<p align="center">
  <strong>고성능 Windows 데스크톱 멀티 프로토콜 다운로더 — HTTP/HTTPS/HTTP3, FTP/FTPS, BitTorrent 지원, 멀티스레드 분할 가속·이어받기·5개 언어 네이티브 UI</strong>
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
  <a href="README.md">简体中文</a> | <a href="README.zh-TW.md">繁體中文</a> | <a href="README.en.md">English</a> | <a href="README.ja.md">日本語</a> | <strong>한국어</strong>
</p>

## 주요 기능

- **멀티 프로토콜 통합 엔진**
  - **HTTP/1.1, HTTP/2, HTTP/3 (QUIC)**, **FTP/FTPS**, **BitTorrent / Magnet** 네이티브 지원 및 `.torrent` 미리보기/캐시 기능.
- **멀티스레드 분할 가속 및 안전한 이어받기**
  - `1..32` 병렬 세그먼트, 쓰기 캐시(16 / 64 / 128 MB), 희소/전체 사전 할당, 다운로드/업로드 속도 제한 지원.
  - SQLite WAL 기반 주기적 체크포인트로 비정상 종료 후에도 안전하게 이어받기 가능.
- **자동화 및 네트워크 기능**
  - 클립보드 URL 감지(확장자 허용 목록 및 제외 사이트) 및 일괄 URL 생성.
  - 없음 / 시스템 / HTTP / FTP / SOCKS5 프록시 및 내장 오프라인 GeoIP(DB-IP) 지원.
- **원클릭 자동 업데이트 및 중복 실행 방지**
  - GitHub Releases 기반 업데이트 확인, 포터블/설치형 자동 판별, SHA-256 무결성 검증 및 안전한 제자리 교체 재시작.
  - 명명된 뮤텍스로 중복 실행을 방지하고 기존 창을 전면으로 활성화합니다.
- **네이티브 데스크톱 경험**
  - **중국어(간체/번체) / 영어 / 일본어 / 한국어** 실시간 전환, 다크/라이트 테마 지원, `+crt-static` 정적 링크로 VC++ 런타임 불필요.

---

## 설치

[Releases](https://github.com/yzbh007/WinDM/releases/latest)에서 다운로드하세요:

- **설치형**: `WinDM-Setup-<version>-windows-x64.exe` (5개 언어 마법사, 설정 및 기록을 유지하며 업그레이드)
- **포터블**: `WinDM-<version>-windows-x64-portable.zip` (압축 해제 후 `windm.exe` 실행)

---

## 빌드 및 릴리스

### 로컬 개발 및 테스트

```powershell
# 코드 포맷 (rustfmt.toml의 max_width = 120 준수)
cargo fmt --all
cargo fmt --all -- --check

# 정적 분석 (Clippy)
cargo clippy --workspace --all-targets -- -D warnings

# 전체 단위 테스트 실행
cargo test --workspace --locked

# 보안 취약점 감사 (audit.yml과 동일, .cargo/audit.toml 자동 참조)
cargo install --locked cargo-audit   # 최초 1회 설치
cargo audit

# Release 빌드
cargo build --release --locked

# 데스크톱 GUI 실행 (Debug / Release)
cargo run
cargo run --release
```

### 자동 릴리스 (GitHub Actions)

`v*` 태그(예: `v0.1.0`)를 푸시하면 [.github/workflows/release.yml](.github/workflows/release.yml)이 `windows-latest`에서 테스트, Release 빌드, [installer/WinDM.iss](installer/WinDM.iss) 컴파일, 포터블 `.zip` 및 `SHA256SUMS.txt` 생성, **GitHub Releases** 게시를 자동으로 수행합니다.

---

## 라이선스

[MIT License](LICENSE)로 배포됩니다.
