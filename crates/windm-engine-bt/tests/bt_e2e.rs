use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, CreateTorrentOptions, ListenerMode, ListenerOptions, Session,
    SessionOptions,
};
use windm_engine_bt::{
    BtEngineError, BtManager, TorrentPreviewFile, normalize_info_hash, parse_torrent_bytes, sanitize_folder_name,
    validate_torrent_rel_path,
};

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let unique = format!(
            "windm_bt_test_{prefix}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).expect("create temp test dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn local_session_opts() -> SessionOptions {
    SessionOptions {
        dht: None,
        disable_trackers: true,
        disable_local_service_discovery: true,
        persistence: None,
        listen: Some(ListenerOptions {
            mode: ListenerMode::TcpOnly,
            listen_addr: (Ipv4Addr::LOCALHOST, 0).into(),
            enable_upnp_port_forwarding: false,
            ipv4_only: true,
            ..Default::default()
        }),
        ipv4_only: true,
        ..Default::default()
    }
}

fn make_deterministic_bytes(seed: u8, len: usize) -> Vec<u8> {
    (0..len)
        .map(|i| seed.wrapping_add((i.wrapping_mul(31) ^ (i >> 5)) as u8))
        .collect()
}

async fn wait_for_bt_finished(bt: &BtManager, task_id: &str, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(snap) = bt.snapshot_task(task_id) {
            if let Some(err) = snap.error {
                panic!("task {task_id} failed with error: {err}");
            }
            if snap.finished {
                return;
            }
        }
        assert!(Instant::now() < deadline, "timed out waiting for {task_id} to finish");
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

#[test]
fn test_unit_rules_infohash_sanitize_and_paths() {
    // 1. InfoHash normalization (Hex uppercase, Base32, v2 Hex)
    let hex_upper = "0123456789ABCDEF0123456789ABCDEF01234567";
    assert_eq!(
        normalize_info_hash(hex_upper).as_deref(),
        Some("0123456789abcdef0123456789abcdef01234567")
    );
    // Base32 of 20 zero bytes is 32 'A's
    assert_eq!(
        normalize_info_hash("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA").as_deref(),
        Some("0000000000000000000000000000000000000000")
    );
    assert!(normalize_info_hash("not-a-valid-hash").is_none());

    // 2. Folder name sanitization (illegal chars, trimming, UTF-8 boundary, Windows reserved names, fallback)
    assert_eq!(
        sanitize_folder_name("  My<Show>:S01/E01*?.  ", "abcdef1234567890"),
        "My_Show__S01_E01__"
    );
    assert_eq!(sanitize_folder_name("CON", "abcdef1234567890"), "_CON");
    assert_eq!(sanitize_folder_name("con.txt", "abcdef1234567890"), "_con.txt");
    assert_eq!(sanitize_folder_name("LPT1.part", "abcdef1234567890"), "_LPT1.part");
    assert_eq!(sanitize_folder_name("...", "ABCDEF1234567890"), "torrent_abcdef12");
    assert_eq!(sanitize_folder_name("   ", "ABCDEF1234567890"), "torrent_abcdef12");

    // UTF-8 truncation at 80 chars + second trailing dot/space trim
    let long_name = format!("{}.   extra", "测".repeat(79));
    let sanitized_long = sanitize_folder_name(&long_name, "1234567890");
    assert_eq!(sanitized_long, "测".repeat(79));
    assert!(sanitized_long.chars().count() <= 80);

    // 3. Path traversal rejection
    assert!(validate_torrent_rel_path("../evil.txt").is_err());
    assert!(validate_torrent_rel_path("a/../b.txt").is_err());
    assert!(validate_torrent_rel_path("/abs/file.bin").is_err());
    assert!(validate_torrent_rel_path("C:\\windows\\system32").is_err());
    assert!(validate_torrent_rel_path("folder/sub/file.mkv").is_ok());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_e2e_direct_download_and_real_seeding_upload_rate() {
    let root = TempDirGuard::new("seeding");
    let seeder_dir = root.path().join("seeder");
    let bt_dir = root.path().join("bt_client");
    let leecher_dir = root.path().join("leecher");
    std::fs::create_dir_all(&seeder_dir).unwrap();
    std::fs::create_dir_all(&bt_dir).unwrap();
    std::fs::create_dir_all(&leecher_dir).unwrap();

    // Create a 512 KB single-file payload on Seeder A
    let payload_path = seeder_dir.join("movie_sample.bin");
    let payload_bytes = make_deterministic_bytes(0x5A, 512 * 1024);
    std::fs::write(&payload_path, &payload_bytes).unwrap();

    let seeder_session = Session::new_with_opts(seeder_dir.clone(), local_session_opts())
        .await
        .expect("seeder session");
    let (created, _seeder_handle) = seeder_session
        .create_and_serve_torrent(
            &payload_path,
            CreateTorrentOptions {
                piece_length: Some(16 * 1024),
                ..Default::default()
            },
        )
        .await
        .expect("create_and_serve_torrent");
    let seeder_addr = seeder_session.listen_addr().expect("seeder listen addr");

    let torrent_file = root.path().join("single.torrent");
    std::fs::write(&torrent_file, created.as_bytes().unwrap()).unwrap();

    // Start BtManager B (our production manager with local opts)
    let bt = BtManager::new_with_opts(bt_dir.clone(), local_session_opts())
        .await
        .expect("bt manager");
    let bt_addr = bt.listen_addr().expect("BtManager must have an active listen_addr");

    let resolved = bt
        .start_or_resume(
            "task-single",
            torrent_file.to_str().unwrap(),
            bt_dir.clone(),
            None,
            false,
            false,
            Some(vec![seeder_addr]),
        )
        .await
        .expect("start single-file torrent");

    assert!(!resolved.is_multi_file);
    assert_eq!(resolved.output_folder, bt_dir);
    assert_eq!(resolved.display_path, bt_dir.join("movie_sample.bin"));

    wait_for_bt_finished(&bt, "task-single", Duration::from_secs(20)).await;
    assert_eq!(
        std::fs::read(&resolved.display_path).unwrap(),
        payload_bytes,
        "downloaded single file bytes must match source"
    );

    // Duplicate InfoHash check must be blocked
    let dup = bt
        .start_or_resume(
            "task-single-dup",
            torrent_file.to_str().unwrap(),
            root.path().join("other_dir"),
            None,
            false,
            false,
            Some(vec![seeder_addr]),
        )
        .await;
    assert!(
        matches!(dup, Err(BtEngineError::DuplicateTorrent)),
        "duplicate InfoHash must return DuplicateTorrent, got: {dup:?}"
    );

    // Now start Leecher C connecting ONLY to BtManager B to verify real seeding upload!
    let leecher_session = Session::new_with_opts(leecher_dir.clone(), local_session_opts())
        .await
        .expect("leecher session");
    let resp = leecher_session
        .add_torrent(
            AddTorrent::from_local_filename(torrent_file.to_str().unwrap()).unwrap(),
            Some(AddTorrentOptions {
                output_folder: Some(leecher_dir.to_string_lossy().into_owned()),
                overwrite: true,
                initial_peers: Some(vec![bt_addr]),
                ..Default::default()
            }),
        )
        .await
        .expect("leecher add_torrent");
    let leecher_handle = match resp {
        AddTorrentResponse::Added(_, h) => h,
        _ => panic!("expected Added for leecher"),
    };

    let mut observed_up_speed = 0.0f64;
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(snap) = bt.snapshot_task("task-single")
            && snap.up_speed_mbps > observed_up_speed
        {
            observed_up_speed = snap.up_speed_mbps;
        }
        if leecher_handle.stats().finished {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for leecher to download from BtManager"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    assert_eq!(
        std::fs::read(leecher_dir.join("movie_sample.bin")).unwrap(),
        payload_bytes,
        "leecher downloaded bytes from BtManager must match"
    );

    let final_snap = bt.snapshot_task("task-single").expect("snapshot");
    assert!(
        final_snap.uploaded_bytes >= payload_bytes.len() as u64,
        "expected BtManager uploaded_bytes >= {}, got {}",
        payload_bytes.len(),
        final_snap.uploaded_bytes
    );
    assert!(
        final_snap.share_ratio > 0.0,
        "expected positive share_ratio, got {}",
        final_snap.share_ratio
    );
    println!(
        "[E2E Seeding Verified] uploaded_bytes={}, share_ratio={:.2}, peak_up_mbps={:.3}",
        final_snap.uploaded_bytes, final_snap.share_ratio, observed_up_speed
    );

    // Delete task + files and verify Windows file handle is released immediately
    bt.remove("task-single", true).await.expect("remove task");
    assert!(!resolved.display_path.exists(), "deleted single file must be removed");
    std::fs::write(&resolved.display_path, b"recreated").expect("handle must be released on Windows");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_e2e_multifile_partial_then_append_and_restart_remount() {
    let root = TempDirGuard::new("multifile");
    let seeder_src = root.path().join("MySeries");
    let bt_dir = root.path().join("bt_downloads");
    std::fs::create_dir_all(&seeder_src).unwrap();
    std::fs::create_dir_all(&bt_dir).unwrap();

    let ep1 = make_deterministic_bytes(0x11, 128 * 1024);
    let ep2 = make_deterministic_bytes(0x22, 128 * 1024);
    let ep3 = make_deterministic_bytes(0x33, 128 * 1024);
    std::fs::write(seeder_src.join("ep01.bin"), &ep1).unwrap();
    std::fs::write(seeder_src.join("ep02.bin"), &ep2).unwrap();
    std::fs::write(seeder_src.join("ep03.bin"), &ep3).unwrap();

    let seeder_session = Session::new_with_opts(root.path().to_path_buf(), local_session_opts())
        .await
        .expect("seeder session");
    let (created, _h) = seeder_session
        .create_and_serve_torrent(
            &seeder_src,
            CreateTorrentOptions {
                name: Some("MySeries"),
                piece_length: Some(16 * 1024),
                ..Default::default()
            },
        )
        .await
        .expect("create multi-file torrent");
    let seeder_addr = seeder_session.listen_addr().expect("seeder addr");

    let torrent_bytes = created.as_bytes().unwrap();
    let torrent_file = root.path().join("series.torrent");
    std::fs::write(&torrent_file, &torrent_bytes).unwrap();
    let preview = parse_torrent_bytes(&torrent_bytes).expect("parse multi-file torrent");
    assert_eq!(preview.files.len(), 3);

    // Find exact indices by filename (order in torrent metadata)
    let idx_of = |name: &str| preview.files.iter().find(|f| f.path.ends_with(name)).unwrap().index;
    let idx1 = idx_of("ep01.bin");
    let idx2 = idx_of("ep02.bin");
    let idx3 = idx_of("ep03.bin");

    // 1. First download ONLY ep01.bin
    let bt = BtManager::new_with_opts(bt_dir.clone(), local_session_opts())
        .await
        .expect("bt manager");
    let resolved = bt
        .start_or_resume(
            "task-series",
            torrent_file.to_str().unwrap(),
            bt_dir.clone(),
            Some(vec![idx1]),
            false,
            false,
            Some(vec![seeder_addr]),
        )
        .await
        .expect("start partial multi-file");

    assert!(resolved.is_multi_file);
    assert_eq!(resolved.output_folder, bt_dir.join("MySeries"));

    wait_for_bt_finished(&bt, "task-series", Duration::from_secs(20)).await;
    assert_eq!(std::fs::read(resolved.output_folder.join("ep01.bin")).unwrap(), ep1);

    // 2. Reject empty selection and overlapping selection
    let empty_err = bt
        .append_only_files(
            "task-series",
            &[],
            torrent_file.to_str().unwrap(),
            resolved.output_folder.clone(),
            Some(&[idx1]),
            3,
            true,
            Some(vec![seeder_addr]),
        )
        .await;
    assert!(matches!(empty_err, Err(BtEngineError::InvalidSelection(_))));

    let overlap_err = bt
        .append_only_files(
            "task-series",
            &[idx1, idx2],
            torrent_file.to_str().unwrap(),
            resolved.output_folder.clone(),
            Some(&[idx1]),
            3,
            true,
            Some(vec![seeder_addr]),
        )
        .await;
    assert!(matches!(overlap_err, Err(BtEngineError::InvalidSelection(_))));

    // 3. Pause the completed handle (simulate non-seeding completed task), then append ep02.bin
    bt.set_seeding("task-series", false).await.expect("pause seeding");
    let merged = bt
        .append_only_files(
            "task-series",
            &[idx2],
            torrent_file.to_str().unwrap(),
            resolved.output_folder.clone(),
            Some(&[idx1]),
            3,
            true,
            Some(vec![seeder_addr]),
        )
        .await
        .expect("append ep02");
    let mut expected_12 = vec![idx1, idx2];
    expected_12.sort_unstable();
    assert_eq!(merged, expected_12);

    wait_for_bt_finished(&bt, "task-series", Duration::from_secs(20)).await;
    assert_eq!(std::fs::read(resolved.output_folder.join("ep01.bin")).unwrap(), ep1);
    assert_eq!(std::fs::read(resolved.output_folder.join("ep02.bin")).unwrap(), ep2);

    // 4. Simulate full app restart (new BtManager with empty in-memory handles) and append ep03.bin
    drop(bt);
    tokio::time::sleep(Duration::from_millis(150)).await;

    let bt_restarted = BtManager::new_with_opts(bt_dir.clone(), local_session_opts())
        .await
        .expect("restarted bt manager");
    let merged_all = bt_restarted
        .append_only_files(
            "task-series",
            &[idx3],
            torrent_file.to_str().unwrap(),
            resolved.output_folder.clone(),
            Some(&expected_12),
            3,
            true,
            Some(vec![seeder_addr]),
        )
        .await
        .expect("append ep03 after restart");
    assert_eq!(merged_all, vec![0, 1, 2]);

    wait_for_bt_finished(&bt_restarted, "task-series", Duration::from_secs(20)).await;
    assert_eq!(std::fs::read(resolved.output_folder.join("ep01.bin")).unwrap(), ep1);
    assert_eq!(std::fs::read(resolved.output_folder.join("ep02.bin")).unwrap(), ep2);
    assert_eq!(std::fs::read(resolved.output_folder.join("ep03.bin")).unwrap(), ep3);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_e2e_list_only_no_disk_writes_and_path_conflicts() {
    let root = TempDirGuard::new("conflicts");
    let seeder_dir = root.path().join("seeder");
    let probe_dir = root.path().join("probe_empty");
    let target_dir = root.path().join("downloads");
    std::fs::create_dir_all(&seeder_dir).unwrap();
    std::fs::create_dir_all(&probe_dir).unwrap();
    std::fs::create_dir_all(&target_dir).unwrap();

    let payload = seeder_dir.join("conflict_file.bin");
    std::fs::write(&payload, make_deterministic_bytes(0x77, 64 * 1024)).unwrap();

    let seeder_session = Session::new_with_opts(seeder_dir.clone(), local_session_opts())
        .await
        .expect("seeder");
    let (created, _h) = seeder_session
        .create_and_serve_torrent(&payload, CreateTorrentOptions::default())
        .await
        .expect("create");
    let seeder_addr = seeder_session.listen_addr().expect("addr");
    let info_hash = created.info_hash().as_string();
    let magnet_uri = format!("magnet:?xt=urn:btih:{info_hash}");

    // 1. `list_only: true` magnet probe must resolve metadata WITHOUT creating any disk files/folders
    let bt = BtManager::new_with_opts(probe_dir.clone(), local_session_opts())
        .await
        .expect("bt");
    let preview = bt
        .probe_magnet_metadata_with_peers(&magnet_uri, Duration::from_secs(15), Some(vec![seeder_addr]))
        .await
        .expect("magnet list_only probe");
    assert_eq!(preview.info_hash, info_hash);
    assert_eq!(preview.files.len(), 1);
    assert_eq!(
        std::fs::read_dir(&probe_dir).unwrap().count(),
        0,
        "list_only probe must not create any files or directories on disk"
    );

    // 2. Single-file conflict on disk must error and NOT overwrite
    let existing_file = target_dir.join("conflict_file.bin");
    std::fs::write(&existing_file, b"original-user-data").unwrap();
    let single_err = bt.resolve_target_path("", &target_dir, &info_hash, "conflict_file.bin", &preview.files, &[]);
    assert!(matches!(single_err, Err(BtEngineError::PathConflict(_))));
    assert_eq!(std::fs::read(&existing_file).unwrap(), b"original-user-data");

    // 3. Multi-file conflict auto-increments across BOTH disk and in-memory Path Reservation Map
    std::fs::create_dir_all(target_dir.join("Album")).unwrap();
    std::fs::create_dir_all(target_dir.join("Album (1)")).unwrap();
    let multi_files = vec![
        TorrentPreviewFile {
            index: 0,
            path: "01.flac".into(),
            len: 100,
            selected: true,
        },
        TorrentPreviewFile {
            index: 1,
            path: "02.flac".into(),
            len: 200,
            selected: true,
        },
    ];
    let r2 = bt
        .resolve_target_path("t2", &target_dir, "deadbeef1234", "Album", &multi_files, &[])
        .expect("should auto-increment to (2)");
    assert_eq!(r2.output_folder, target_dir.join("Album (2)"));

    // Reserve Album (2) in memory (without creating it on disk) -> next task must get Album (3)
    bt.reserve_path("t2", &r2.display_path);
    let r3 = bt
        .resolve_target_path("t3", &target_dir, "feedface5678", "Album", &multi_files, &[])
        .expect("should auto-increment to (3) via reservation map");
    assert_eq!(r3.output_folder, target_dir.join("Album (3)"));
}
