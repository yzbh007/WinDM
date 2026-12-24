<p align="center">
  <img src="crates/windm-app/assets/windm_256x256.png" alt="WinDM Logo" width="96" height="96" />
</p>

<h1 align="center">WinDM</h1>

---

<p align="center">
  <strong>고성능 Windows 데스크톱 멀티 프로토콜 다운로더 — HTTP/HTTPS/HTTP3, FTP/FTPS, BitTorrent 지원, 멀티스레드 분할 가속·이어받기·5개 언어 네이티브 UI</strong>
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
  <a href="README.md">简体中文</a> | <a href="README.zh-TW.md">繁體中文</a> | <a href="README.en.md">English</a> | <a href="README.ja.md">日本語</a> | <strong>한국어</strong>
</p>

## 스크린샷

<p align="center">
  <img src="assets/screenshots/ko-new-task.png" alt="WinDM 새 다운로드 대화 상자" width="100%" />
</p>
<p align="center">
  <img src="assets/screenshots/ko-downloading.png" alt="WinDM 다운로드 화면" width="100%" />
</p>

## 주요 기능

- **멀티 프로토콜 통합 엔진**
  - **HTTP/1.1, HTTP/2, HTTP/3 (QUIC)**, **FTP/FTPS**, **BitTorrent / Magnet** 네이티브 지원 및 `.torrent` 미리보기/캐시 기능.
- **멀티스레드 분할 가속 및 안전한 이어받기**
  - `1..32` 병렬 세그먼트, 쓰기 캐시(16 / 64 / 128 MB), 희소/전체 사전 할당, 다운로드/업로드 속도 제한 지원.
  - SQLite WAL 기반 주기적 체크포인트로 비정상 종료 후에도 안전하게 이어받기 가능.
- **자동화 및 네트워크 기능**
  - 클립보드 URL 감지(확장자 허용 목록 및 제외 사이트) 및 일괄 URL 생성.
  - 없음 / 시스템 / HTTP / SOCKS5 프록시 및 내장 오프라인 GeoIP(DB-IP) 지원.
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

`v*` 태그(예: `v0.2.0`)를 푸시하면 [.github/workflows/release.yml](.github/workflows/release.yml)이 `windows-latest`에서 테스트, Release 빌드, [installer/WinDM.iss](installer/WinDM.iss) 컴파일, 포터블 `.zip` 및 `SHA256SUMS.txt` 생성, **GitHub Releases** 게시를 자동으로 수행합니다.

---

## 자주 묻는 질문 (FAQ)

<details>
<summary><strong>1. 언어, 테마, UI 배율은 어떻게 변경하나요?</strong></summary>

최초 실행 시 시스템 언어를 자동으로 따르며(중국어/일본어/한국어 외에는 English 기본), 기본 테마는 라이트입니다. **전역 설정**에서 언어와 UI 배율을 즉시 변경할 수 있고, 우측 상단 버튼으로 다크/라이트 테마를 전환할 수 있습니다.

</details>

<details>
<summary><strong>2. v2rayN이나 Clash 같은 프록시 도구와 함께 사용하려면?</strong></summary>

- 프록시 도구에서 '시스템 프록시'를 켠 경우 **전역 설정 → 네트워크 프록시**에서 **시스템**을 선택하세요.
- **TUN 모드**를 사용 중이면 가상 네트워크 어댑터에서 처리되므로 **없음(직접 연결)**으로 두면 됩니다.
- 수동으로 지정하려면 **SOCKS5**(권장) 또는 **HTTP**를 선택하고 `127.0.0.1`과 실제 포트(예: v2rayN `10808` / Clash `7890`)를 입력한 뒤 **프록시 테스트**를 클릭하세요.

</details>

<details>
<summary><strong>3. 사용자 이름과 비밀번호가 필요한 FTP / HTTP 파일을 받으려면?</strong></summary>

**새 다운로드** 대화 상자에서 **인증 사용 (HTTP / 비익명 FTP)**을 체크하고 계정 정보를 입력하세요. URL에 `user:pass@`가 포함된 경우 자동으로 분리하여 Windows DPAPI로 암호화해 저장합니다.

</details>

<details>
<summary><strong>4. BitTorrent / Magnet 작업에 '파일 충돌 정책'이 적용되지 않는 이유는?</strong></summary>

자동 이름 변경 / 건너뛰기 / 덮어쓰기 정책은 현재 **HTTP / HTTPS / FTP** 작업에만 적용됩니다. BitTorrent와 Magnet은 토렌트 메타데이터의 고정된 디렉터리 구조와 피스 검증(SHA-1/SHA-256)에 의존하므로, 이어받기 검증과 시딩을 위해 `librqbit` 엔진이 기존 파일을 직접 처리합니다.

</details>

<details>
<summary><strong>5. eD2k(eMule) 프로토콜은 왜 지원하지 않나요?</strong></summary>

eD2k 생태계는 크게 축소되어 활성 서버와 피어가 적고, 꾸준히 유지보수되는 최신 Rust 구현체도 부족합니다. 현재 P2P 배포는 대부분 **BitTorrent / Magnet**으로, 직접 다운로드는 **HTTP/HTTPS/HTTP3**와 **FTP/FTPS**로 자리 잡았기 때문에 WinDM은 이 세 가지 핵심 프로토콜에 집중합니다.

</details>

<details>
<summary><strong>6. VC++ 재배포 가능 패키지를 따로 설치해야 하나요? 포터블과 설치형의 차이는?</strong></summary>

아니요. Release 빌드는 `+crt-static`으로 정적 링크되어 별도 런타임이 필요 없습니다. 설치형은 5개 언어 마법사를 제공하며 업그레이드 시 설정과 기록을 유지하고, 포터블은 압축 해제 후 바로 실행 가능하며 앱 내 업데이트가 자동으로 알맞은 패키지를 판별합니다.

</details>

---

## 라이선스

[MIT License](LICENSE)로 배포됩니다.
