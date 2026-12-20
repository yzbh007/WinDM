use crate::batch::detect_protocol;
use crate::model::{BucketState, ConnectionInfo, FileEntry, Protocol, Task, TaskStatus};
use crate::queue::schedule_queue;
use crate::settings::AppSettings;

/// Commands sent from UI to the download engine (Phase 1 MockEngine; Phase 2/3 real async engines).
#[derive(Debug, Clone)]
pub enum EngineCommand {
    AddUrls {
        urls: Vec<String>,
        save_dir: String,
        use_auth: bool,
        username: String,
        password: String,
    },
    Pause(String),
    Resume(String),
    Prioritize(String),
    RemoveIncomplete(String),
    ToggleSeed(String),
    PauseAll,
    ResumeAll,
    RetryAll,
}

/// Events emitted by the engine back to UI.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    TaskCompleted { task_id: String, name: String },
}

/// Deterministic lightweight PRNG (xorshift64) so `windm-core` stays zero-dep.
struct FastRng(u64);

impl FastRng {
    fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64)
    }
}

impl Task {
    pub fn new_queued_from_url(
        id: String,
        raw_url: &str,
        save_dir: &str,
        settings: &AppSettings,
        use_auth: bool,
        auth_user: String,
        auth_pass: String,
    ) -> Self {
        let proto = detect_protocol(raw_url).unwrap_or(Protocol::Http);
        let threads = if proto.is_p2p() { 0 } else { settings.default_threads };

        let name = if proto == Protocol::Magnet {
            extract_magnet_dn(raw_url).unwrap_or_else(|| format!("Magnet_{id}"))
        } else if proto == Protocol::Bt && !raw_url.contains("://") {
            std::path::Path::new(raw_url.trim())
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .unwrap_or_else(|| format!("Torrent_{id}"))
        } else {
            raw_url
                .split(['/', '\\'])
                .filter(|s| !s.is_empty())
                .next_back()
                .map(|s| s.split(['?', '#']).next().unwrap_or(s).to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| format!("download_{id}.bin"))
        };

        let sanitized_name: String = name
            .chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                _ => c,
            })
            .collect();

        let total_pieces = if proto.is_p2p() { 96 } else { u32::from(threads.max(1)) };
        let base_proto = match proto {
            Protocol::Http => "HTTP (等待连接协商)",
            Protocol::Ftp => "FTP (suppaftp)",
            Protocol::Bt | Protocol::Magnet => "BitTorrent v1/v2 (librqbit · uTP + DHT)",
        };
        let negotiated_proto = if use_auth {
            format!("{base_proto} · 已授权")
        } else {
            base_proto.to_string()
        };

        let dir = save_dir.trim_end_matches(['\\', '/']);
        Self {
            id,
            url: raw_url.trim().to_string(),
            name: sanitized_name.clone(),
            proto,
            negotiated_proto,
            status: TaskStatus::Queued,
            total_bytes: 0,
            downloaded_bytes: 0,
            total_mb: 0.0,
            downloaded_mb: 0.0,
            down_speed: 0.0,
            up_speed: 0.0,
            avg_speed: 0.0,
            peak_speed: 0.0,
            threads,
            peers: 0,
            total_pieces,
            piece_size_label: "探测中".to_string(),
            path: format!("{dir}\\{sanitized_name}"),
            hash_algo: "SHA-256 (SHA-NI/AVX2)".to_string(),
            sha256_hex: None,
            use_auth,
            auth_user,
            auth_pass,
            segments: Vec::new(),
            file_missing: false,
            missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
            seeding: false,
            share_ratio: 0.0,
            error_msg: String::new(),
            buckets: vec![BucketState::Pending; (total_pieces as usize).clamp(1, 96)],
            speed_history: vec![0.0; 30],
            files: vec![FileEntry {
                name: sanitized_name,
                size_mb: 0.0,
                progress: 0.0,
                checked: true,
            }],
            connections: Vec::new(),
            ..Task::default()
        }
    }
}

pub struct MockEngine {
    pub tasks: Vec<Task>,
    pub dht_nodes: u32,
    rng: FastRng,
    next_id_seq: u64,
}

impl MockEngine {
    pub fn new(default_dir: &str) -> Self {
        let mut rng = FastRng::new(0x5749_4E44_4D5F_0001);
        let dir = default_dir.trim_end_matches(['\\', '/']);

        let tasks = vec![
            Task {
                id: "t1".into(),
                url: "https://releases.ubuntu.com/26.04/ubuntu-26.04-desktop-amd64.iso".into(),
                name: "Ubuntu-26.04-Desktop-amd64.iso".into(),
                proto: Protocol::Http,
                negotiated_proto: "HTTP/3 (自动协商 · hyper + quinn)".into(),
                status: TaskStatus::Active,
                total_bytes: 5680 * 1024 * 1024,
                downloaded_bytes: 3420 * 1024 * 1024,
                total_mb: 5680.0,
                downloaded_mb: 3420.0,
                down_speed: 108.4,
                up_speed: 0.0,
                avg_speed: 96.2,
                peak_speed: 118.5,
                threads: 8,
                peers: 0,
                total_pieces: 8,
                piece_size_label: "710 MB/片".into(),
                path: format!("{dir}\\Ubuntu-26.04-Desktop-amd64.iso"),
                hash_algo: "SHA-256 (SHA-NI)".into(),
                sha256_hex: None,
                use_auth: false,
                auth_user: String::new(),
                auth_pass: String::new(),
                server_country_code: None,
                server_latency_ms: None,
                completed_at: None,
                elapsed_ms: None,
                segments: Vec::new(),
                file_missing: false,
                missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
                seeding: false,
                share_ratio: 0.0,
                error_msg: String::new(),
                buckets: generate_buckets(8, 0.60, true, &mut rng),
                speed_history: (0..30).map(|_| 90.0 + rng.next_f64() * 24.0).collect(),
                files: vec![FileEntry {
                    name: "Ubuntu-26.04-Desktop-amd64.iso".into(),
                    size_mb: 5680.0,
                    progress: 60.2,
                    checked: true,
                }],
                connections: vec![
                    ConnectionInfo {
                        id: "Worker #01".into(),
                        addr: "104.21.44.12:443".into(),
                        proto: "HTTP/3".into(),
                        speed: "16.2 MB/s".into(),
                        range_or_client: "0x0000 - 0x2C60".into(),
                        state: "Work-Stealing".into(),
                    },
                    ConnectionInfo {
                        id: "Worker #02".into(),
                        addr: "104.21.44.12:443".into(),
                        proto: "HTTP/3".into(),
                        speed: "14.8 MB/s".into(),
                        range_or_client: "0x2C60 - 0x58C0".into(),
                        state: "Active".into(),
                    },
                    ConnectionInfo {
                        id: "Worker #03".into(),
                        addr: "172.67.181.9:443".into(),
                        proto: "HTTP/3".into(),
                        speed: "13.9 MB/s".into(),
                        range_or_client: "0x58C0 - 0x8520".into(),
                        state: "Active".into(),
                    },
                ],
            },
            Task {
                id: "t2".into(),
                name: "Blender_4.5_OpenMovie_4K_Assets.torrent".into(),
                proto: Protocol::Bt,
                negotiated_proto: "BitTorrent v2 (librqbit · uTP + DHT)".into(),
                status: TaskStatus::Active,
                total_mb: 14200.0,
                downloaded_mb: 9810.0,
                down_speed: 42.6,
                up_speed: 0.78,
                avg_speed: 39.4,
                peak_speed: 56.2,
                threads: 0,
                peers: 54,
                total_pieces: 3550,
                piece_size_label: "4 MB/Piece".into(),
                path: format!("{dir}\\Blender_4.5_OpenMovie"),
                hash_algo: "SHA-256 (BT v2)".into(),
                file_missing: false,
                missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
                seeding: false,
                share_ratio: 0.18,
                error_msg: String::new(),
                buckets: generate_buckets(96, 0.69, true, &mut rng),
                speed_history: (0..30).map(|_| 34.0 + rng.next_f64() * 16.0).collect(),
                files: vec![
                    FileEntry {
                        name: "scenes/main_city_4k.blend".into(),
                        size_mb: 6420.0,
                        progress: 84.5,
                        checked: true,
                    },
                    FileEntry {
                        name: "textures/pbr_pack_8k.tar".into(),
                        size_mb: 5180.0,
                        progress: 61.2,
                        checked: true,
                    },
                    FileEntry {
                        name: "renders/preview_hdr.mkv".into(),
                        size_mb: 2100.0,
                        progress: 48.0,
                        checked: true,
                    },
                    FileEntry {
                        name: "extras/behind_the_scenes.mp4".into(),
                        size_mb: 500.0,
                        progress: 0.0,
                        checked: false,
                    },
                ],
                connections: vec![
                    ConnectionInfo {
                        id: "Peer #1".into(),
                        addr: "185.220.101.4:51413".into(),
                        proto: "uTP".into(),
                        speed: "11.4 MB/s".into(),
                        range_or_client: "qBittorrent 5.0".into(),
                        state: "88% 完成".into(),
                    },
                    ConnectionInfo {
                        id: "Peer #2".into(),
                        addr: "45.83.220.19:6881".into(),
                        proto: "TCP".into(),
                        speed: "8.9 MB/s".into(),
                        range_or_client: "librqbit 9.0".into(),
                        state: "100% 做种".into(),
                    },
                    ConnectionInfo {
                        id: "Peer #3".into(),
                        addr: "203.0.113.77:55210".into(),
                        proto: "uTP".into(),
                        speed: "7.1 MB/s".into(),
                        range_or_client: "Transmission 4.0".into(),
                        state: "100% 做种".into(),
                    },
                ],
                ..Task::default()
            },
            Task {
                id: "t3".into(),
                name: "Fedora-Workstation-43-x86_64.iso".into(),
                proto: Protocol::Http,
                negotiated_proto: "HTTP/2 (自动协商 · hyper)".into(),
                status: TaskStatus::Active,
                total_mb: 2480.0,
                downloaded_mb: 890.0,
                down_speed: 31.5,
                up_speed: 0.0,
                avg_speed: 29.8,
                peak_speed: 44.0,
                threads: 8,
                peers: 0,
                total_pieces: 8,
                piece_size_label: "310 MB/片".into(),
                path: format!("{dir}\\Fedora-Workstation-43-x86_64.iso"),
                hash_algo: "SHA-256 (SHA-NI)".into(),
                file_missing: false,
                missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
                seeding: false,
                share_ratio: 0.0,
                error_msg: String::new(),
                buckets: generate_buckets(8, 0.36, true, &mut rng),
                speed_history: (0..30).map(|_| 25.0 + rng.next_f64() * 14.0).collect(),
                files: vec![FileEntry {
                    name: "Fedora-Workstation-43-x86_64.iso".into(),
                    size_mb: 2480.0,
                    progress: 35.9,
                    checked: true,
                }],
                connections: vec![ConnectionInfo {
                    id: "Worker #01".into(),
                    addr: "152.19.134.142:443".into(),
                    proto: "HTTP/2".into(),
                    speed: "9.4 MB/s".into(),
                    range_or_client: "0x0000 - 0x1360".into(),
                    state: "Active".into(),
                }],
                ..Task::default()
            },
            Task {
                id: "t4".into(),
                name: "CUDA_Toolkit_13.1_win64_local.exe".into(),
                proto: Protocol::Http,
                negotiated_proto: "HTTP/2 (等待队列调度)".into(),
                status: TaskStatus::Queued,
                total_mb: 3480.0,
                downloaded_mb: 0.0,
                down_speed: 0.0,
                up_speed: 0.0,
                avg_speed: 0.0,
                peak_speed: 0.0,
                threads: 8,
                peers: 0,
                total_pieces: 8,
                piece_size_label: "435 MB/片".into(),
                path: format!("{dir}\\CUDA_Toolkit_13.1_win64_local.exe"),
                hash_algo: "SHA-256 (SHA-NI)".into(),
                file_missing: false,
                missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
                seeding: false,
                share_ratio: 0.0,
                error_msg: String::new(),
                buckets: generate_buckets(8, 0.0, false, &mut rng),
                speed_history: vec![0.0; 30],
                files: vec![FileEntry {
                    name: "CUDA_Toolkit_13.1_win64_local.exe".into(),
                    size_mb: 3480.0,
                    progress: 0.0,
                    checked: true,
                }],
                connections: Vec::new(),
                ..Task::default()
            },
            Task {
                id: "t5".into(),
                name: "apache-age-1.1.0-src.tar.gz".into(),
                proto: Protocol::Ftp,
                negotiated_proto: "FTP (等待队列调度)".into(),
                status: TaskStatus::Queued,
                total_mb: 640.0,
                downloaded_mb: 0.0,
                down_speed: 0.0,
                up_speed: 0.0,
                avg_speed: 0.0,
                peak_speed: 0.0,
                threads: 8,
                peers: 0,
                total_pieces: 8,
                piece_size_label: "80 MB/片".into(),
                path: format!("{dir}\\apache-age-1.1.0-src.tar.gz"),
                hash_algo: "CRC32C".into(),
                file_missing: false,
                missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
                seeding: false,
                share_ratio: 0.0,
                error_msg: String::new(),
                buckets: generate_buckets(8, 0.0, false, &mut rng),
                speed_history: vec![0.0; 30],
                files: vec![FileEntry {
                    name: "apache-age-1.1.0-src.tar.gz".into(),
                    size_mb: 640.0,
                    progress: 0.0,
                    checked: true,
                }],
                connections: Vec::new(),
                ..Task::default()
            },
            Task {
                id: "t6".into(),
                name: "Rust_Compiler_Nightly_Dataset_2026 [Magnet]".into(),
                proto: Protocol::Magnet,
                negotiated_proto: "Magnet + DHT (librqbit)".into(),
                status: TaskStatus::Paused,
                total_mb: 3150.0,
                downloaded_mb: 1240.0,
                down_speed: 0.0,
                up_speed: 0.0,
                avg_speed: 28.1,
                peak_speed: 41.3,
                threads: 0,
                peers: 18,
                total_pieces: 1575,
                piece_size_label: "2 MB/Piece".into(),
                path: format!("{dir}\\Rust_Dataset"),
                hash_algo: "SHA-1 (SIMD)".into(),
                file_missing: false,
                missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
                seeding: false,
                share_ratio: 0.05,
                error_msg: String::new(),
                buckets: generate_buckets(96, 0.39, false, &mut rng),
                speed_history: vec![0.0; 30],
                files: vec![
                    FileEntry {
                        name: "crates_snapshot_2026.zst".into(),
                        size_mb: 2800.0,
                        progress: 44.2,
                        checked: true,
                    },
                    FileEntry {
                        name: "checksums.sha256".into(),
                        size_mb: 350.0,
                        progress: 100.0,
                        checked: true,
                    },
                ],
                connections: Vec::new(),
                ..Task::default()
            },
            Task {
                id: "t7".into(),
                name: "Internal_Mirror_Build_20261214.tar.gz".into(),
                proto: Protocol::Ftp,
                negotiated_proto: "FTPS (TLS 1.3 · suppaftp)".into(),
                status: TaskStatus::Failed,
                total_mb: 890.0,
                downloaded_mb: 142.0,
                down_speed: 0.0,
                up_speed: 0.0,
                avg_speed: 0.84,
                peak_speed: 1.9,
                threads: 8,
                peers: 0,
                total_pieces: 8,
                piece_size_label: "111.2 MB/片".into(),
                path: format!("{dir}\\Internal_Mirror_Build_20261214.tar.gz"),
                hash_algo: "CRC32C".into(),
                file_missing: false,
                missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
                seeding: false,
                share_ratio: 0.0,
                error_msg: "连接超时 (530 / ETIMEDOUT)".into(),
                buckets: generate_buckets(8, 0.16, false, &mut rng),
                speed_history: vec![0.0; 30],
                files: vec![FileEntry {
                    name: "Internal_Mirror_Build_20261214.tar.gz".into(),
                    size_mb: 890.0,
                    progress: 16.0,
                    checked: true,
                }],
                connections: Vec::new(),
                ..Task::default()
            },
            Task {
                id: "t8".into(),
                name: "Debian-13.2-Live-Standard.torrent".into(),
                proto: Protocol::Bt,
                negotiated_proto: "BitTorrent v1/v2 (librqbit)".into(),
                status: TaskStatus::Completed,
                total_mb: 2840.0,
                downloaded_mb: 2840.0,
                down_speed: 0.0,
                up_speed: 4.6,
                avg_speed: 64.8,
                peak_speed: 1126.4,
                threads: 0,
                peers: 19,
                total_pieces: 1420,
                piece_size_label: "2 MB/Piece".into(),
                path: format!("{dir}\\Debian-13.2-Live-Standard.iso"),
                hash_algo: "SHA-256 (校验通过)".into(),
                file_missing: false,
                seeding: true,
                share_ratio: 1.48,
                error_msg: String::new(),
                buckets: generate_buckets(96, 1.0, false, &mut rng),
                speed_history: vec![0.0; 30],
                files: vec![FileEntry {
                    name: "Debian-13.2-Live-Standard.iso".into(),
                    size_mb: 2840.0,
                    progress: 100.0,
                    checked: true,
                }],
                connections: vec![
                    ConnectionInfo {
                        id: "Peer #1".into(),
                        addr: "91.198.174.192:6881".into(),
                        proto: "uTP".into(),
                        speed: "↑ 2.8 MB/s".into(),
                        range_or_client: "qBittorrent 5.0".into(),
                        state: "做种上传中".into(),
                    },
                    ConnectionInfo {
                        id: "Peer #2".into(),
                        addr: "176.9.24.11:51413".into(),
                        proto: "TCP".into(),
                        speed: "↑ 1.8 MB/s".into(),
                        range_or_client: "librqbit 9.0".into(),
                        state: "做种上传中".into(),
                    },
                ],
                ..Task::default()
            },
            Task {
                id: "t9".into(),
                name: "LLVM-21.0.0-win64-toolchain.7z".into(),
                proto: Protocol::Http,
                negotiated_proto: "HTTP/2 (自动协商 · hyper)".into(),
                status: TaskStatus::Completed,
                total_mb: 1120.0,
                downloaded_mb: 1120.0,
                down_speed: 0.0,
                up_speed: 0.0,
                avg_speed: 92.4,
                peak_speed: 114.8,
                threads: 8,
                peers: 0,
                total_pieces: 8,
                piece_size_label: "140 MB/片".into(),
                path: format!("{dir}\\LLVM-21.0.0-win64-toolchain.7z"),
                hash_algo: "SHA-256 (校验通过)".into(),
                file_missing: false,
                missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
                seeding: false,
                share_ratio: 0.0,
                error_msg: String::new(),
                buckets: generate_buckets(8, 1.0, false, &mut rng),
                speed_history: vec![0.0; 30],
                files: vec![FileEntry {
                    name: "LLVM-21.0.0-win64-toolchain.7z".into(),
                    size_mb: 1120.0,
                    progress: 100.0,
                    checked: true,
                }],
                connections: Vec::new(),
                ..Task::default()
            },
            Task {
                id: "t10".into(),
                name: "Archive_FTP_Logs_2026Q3.tar.xz".into(),
                proto: Protocol::Ftp,
                negotiated_proto: "FTP (suppaftp)".into(),
                status: TaskStatus::Completed,
                total_mb: 186.0,
                downloaded_mb: 186.0,
                down_speed: 0.0,
                up_speed: 0.0,
                avg_speed: 0.83,
                peak_speed: 3.4,
                threads: 8,
                peers: 0,
                total_pieces: 8,
                piece_size_label: "23.2 MB/片".into(),
                path: format!("{dir}\\Archive_FTP_Logs_2026Q3.tar.xz"),
                hash_algo: "CRC32C".into(),
                file_missing: false,
                missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
                seeding: false,
                share_ratio: 0.0,
                error_msg: String::new(),
                buckets: generate_buckets(8, 1.0, false, &mut rng),
                speed_history: vec![0.0; 30],
                files: vec![FileEntry {
                    name: "Archive_FTP_Logs_2026Q3.tar.xz".into(),
                    size_mb: 186.0,
                    progress: 100.0,
                    checked: true,
                }],
                connections: Vec::new(),
                ..Task::default()
            },
            Task {
                id: "t11".into(),
                name: "Old_Windows_SDK_Preview.iso".into(),
                proto: Protocol::Http,
                negotiated_proto: "HTTP/1.1 (自动协商)".into(),
                status: TaskStatus::Completed,
                total_mb: 2150.0,
                downloaded_mb: 2150.0,
                down_speed: 0.0,
                up_speed: 0.0,
                avg_speed: 54.1,
                peak_speed: 76.5,
                threads: 8,
                peers: 0,
                total_pieces: 8,
                piece_size_label: "268.8 MB/片".into(),
                path: format!("{dir}\\Old_Windows_SDK_Preview.iso"),
                hash_algo: "SHA-256".into(),
                file_missing: true,
                missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
                seeding: false,
                share_ratio: 0.0,
                error_msg: String::new(),
                buckets: generate_buckets(8, 1.0, false, &mut rng),
                speed_history: vec![0.0; 30],
                files: vec![FileEntry {
                    name: "Old_Windows_SDK_Preview.iso".into(),
                    size_mb: 2150.0,
                    progress: 100.0,
                    checked: true,
                }],
                connections: Vec::new(),
                ..Task::default()
            },
        ];

        Self {
            tasks,
            dht_nodes: 418,
            rng,
            next_id_seq: 100,
        }
    }

    pub fn create_task_from_url(&mut self, raw: &str, save_dir: &str, settings: &AppSettings, use_auth: bool) -> Task {
        self.next_id_seq += 1;
        let proto = detect_protocol(raw).unwrap_or(Protocol::Http);
        let threads = settings.default_threads;

        let name = if proto == Protocol::Magnet {
            extract_magnet_dn(raw).unwrap_or_else(|| format!("Magnet_Resource_{}", 1000 + (self.rng.next_u64() % 9000)))
        } else {
            raw.split('/')
                .filter(|s| !s.is_empty())
                .next_back()
                .map(|s| s.split('?').next().unwrap_or(s).to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Download_Asset.bin".to_string())
        };

        let total_mb = if proto == Protocol::Magnet { 1850.0 } else { 960.0 };
        let total_pieces = if proto.is_p2p() { 1200 } else { u32::from(threads) };
        let piece_size_label = if proto.is_p2p() {
            "2 MB/Piece".to_string()
        } else {
            format!("{:.1} MB/片", total_mb / f64::from(threads.max(1)))
        };

        let base_proto = match proto {
            Protocol::Http => "HTTP/2 (自动协商)",
            Protocol::Ftp => "FTP (suppaftp)",
            Protocol::Bt | Protocol::Magnet => "BitTorrent (librqbit)",
        };
        let negotiated_proto = if use_auth {
            format!("{base_proto} · 已授权")
        } else {
            base_proto.to_string()
        };

        let dir = save_dir.trim_end_matches(['\\', '/']);
        Task {
            id: format!("t{}", self.next_id_seq),
            name: name.clone(),
            proto,
            negotiated_proto,
            status: TaskStatus::Queued,
            total_mb,
            downloaded_mb: 0.0,
            down_speed: 0.0,
            up_speed: 0.0,
            avg_speed: 0.0,
            peak_speed: 0.0,
            threads: if proto.is_p2p() { 0 } else { threads },
            peers: if proto.is_p2p() { 24 } else { 0 },
            total_pieces,
            piece_size_label,
            path: format!("{dir}\\{name}"),
            hash_algo: "SHA-256 (SHA-NI)".into(),
            file_missing: false,
            missing_files: Vec::new(),
            bt_selected_files: None,
            torrent_cache_path: None,
            bt_info_hash: None,
            seeding: false,
            share_ratio: 0.0,
            error_msg: String::new(),
            buckets: generate_buckets(total_pieces as usize, 0.0, false, &mut self.rng),
            speed_history: vec![0.0; 30],
            files: vec![FileEntry {
                name,
                size_mb: total_mb,
                progress: 0.0,
                checked: true,
            }],
            connections: Vec::new(),
            ..Task::default()
        }
    }

    /// Advance simulation by 1 second, returning any completed task events.
    pub fn tick_1s(&mut self, settings: &AppSettings) -> Vec<EngineEvent> {
        let mut events = Vec::new();
        schedule_queue(&mut self.tasks, settings.max_down_tasks);

        let active_count = self.tasks.iter().filter(|t| t.status == TaskStatus::Active).count();
        let per_task_cap = if settings.down_limit_on && active_count > 0 {
            (f64::from(settings.down_limit_kb) / 1024.0) / active_count as f64
        } else {
            9999.0
        };

        let mut any_completed = false;
        for task in &mut self.tasks {
            if task.status == TaskStatus::Active {
                let base = match task.proto {
                    Protocol::Http => 88.0,
                    Protocol::Ftp => 54.0,
                    Protocol::Bt | Protocol::Magnet => 43.0,
                };
                let raw_speed = (base + (self.rng.next_f64() - 0.5) * 18.0).max(4.0);
                task.down_speed = raw_speed.min(per_task_cap);
                if task.down_speed > task.peak_speed {
                    task.peak_speed = task.down_speed;
                }
                task.avg_speed = if task.avg_speed > 0.0 {
                    task.avg_speed * 0.85 + task.down_speed * 0.15
                } else {
                    task.down_speed
                };
                task.downloaded_mb = (task.downloaded_mb + task.down_speed * 0.65).min(task.total_mb);
                task.speed_history.push(task.down_speed);
                if task.speed_history.len() > 30 {
                    task.speed_history.remove(0);
                }

                // Update file progress proportionally for single/multi-file mock tasks
                let pct = task.progress_pct();
                for f in &mut task.files {
                    if f.checked {
                        f.progress = (f.progress + 0.8).min(pct.max(f.progress)).min(100.0);
                    }
                }

                // Advance piece/chunk buckets
                if let Some(idx) = task.buckets.iter().position(|b| *b != BucketState::Done)
                    && self.rng.next_f64() < 0.45
                {
                    task.buckets[idx] = BucketState::Done;
                    if let Some(next_zero) = task.buckets.iter().position(|b| *b == BucketState::Pending) {
                        task.buckets[next_zero] = BucketState::Writing;
                    }
                }

                if task.downloaded_mb >= task.total_mb {
                    task.downloaded_mb = task.total_mb;
                    task.down_speed = 0.0;
                    for b in &mut task.buckets {
                        *b = BucketState::Done;
                    }
                    for f in &mut task.files {
                        if f.checked {
                            f.progress = 100.0;
                        }
                    }
                    task.status = TaskStatus::Completed;
                    if task.proto.is_p2p() {
                        task.seeding = true;
                        task.up_speed = 4.4;
                    }
                    any_completed = true;
                    events.push(EngineEvent::TaskCompleted {
                        task_id: task.id.clone(),
                        name: task.name.clone(),
                    });
                }
            } else if task.status == TaskStatus::Completed && task.seeding {
                let cap_up = if settings.up_limit_on {
                    f64::from(settings.up_limit_kb) / 1024.0
                } else {
                    999.0
                };
                let raw_up = (4.2 + (self.rng.next_f64() - 0.5) * 1.4).max(0.4);
                task.up_speed = raw_up.min(cap_up);
                task.share_ratio += 0.001;
            }
        }

        if any_completed {
            schedule_queue(&mut self.tasks, settings.max_down_tasks);
        }

        events
    }

    pub fn total_down_speed(&self) -> f64 {
        self.tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Active)
            .map(|t| t.down_speed)
            .sum()
    }

    pub fn total_up_speed(&self) -> f64 {
        self.tasks
            .iter()
            .filter(|t| t.status == TaskStatus::Active || (t.status == TaskStatus::Completed && t.seeding))
            .map(|t| t.up_speed)
            .sum()
    }
}

fn generate_buckets(count: usize, ratio: f64, is_active: bool, rng: &mut FastRng) -> Vec<BucketState> {
    let slots = count.clamp(1, 96);
    let done_count = (slots as f64 * ratio).floor() as usize;
    let mut arr = Vec::with_capacity(slots);
    for i in 0..slots {
        if i < done_count {
            arr.push(BucketState::Done);
        } else if is_active && i < done_count + (slots - done_count).min(4) {
            arr.push(BucketState::Writing);
        } else if ratio > 0.0 && ratio < 1.0 && i < done_count + 8 && rng.next_f64() < 0.35 {
            arr.push(BucketState::Partial);
        } else {
            arr.push(BucketState::Pending);
        }
    }
    if ratio > 0.0 && ratio < 1.0 && slots > 16 {
        for i in (1..arr.len()).rev() {
            if rng.next_f64() < 0.14 {
                let j = (rng.next_u64() as usize) % (i + 1);
                arr.swap(i, j);
            }
        }
    }
    arr
}

fn extract_magnet_dn(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    let idx = lower.find("dn=")?;
    let rest = &raw[idx + 3..];
    let val = rest.split('&').next()?;
    if val.is_empty() {
        return None;
    }
    Some(percent_decode_simple(val))
}

fn percent_decode_simple(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                && let Ok(v) = u8::from_str_radix(hex, 16)
            {
                out.push(v);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
