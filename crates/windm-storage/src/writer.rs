use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use windm_core::{FileConflictPolicy, PreallocMode, TEMP_DIR_NAME};

/// High-throughput random-access file writer with Write Coalescing buffer and Windows sparse/full preallocation.
pub struct CoalescedFileWriter {
    part_path: PathBuf,
    file: Arc<File>,
    buffer: Mutex<CoalesceBuffer>,
    max_buffer_bytes: usize,
    /// Sorted, merged half-open byte intervals `[start, end)` known to be written to OS via `write_all_at`.
    durable_ranges: Arc<StdMutex<Vec<(u64, u64)>>>,
    last_flush: Arc<StdMutex<Instant>>,
    last_sync: Arc<StdMutex<Instant>>,
    dirty_since_sync: Arc<AtomicBool>,
}

struct CoalesceBuffer {
    chunks: Vec<(u64, Bytes)>,
    buffered_bytes: usize,
}

impl CoalescedFileWriter {
    pub fn open(
        part_path: impl AsRef<Path>,
        total_size: Option<u64>,
        prealloc: PreallocMode,
        write_cache_mb: u32,
    ) -> io::Result<Self> {
        let part_path = part_path.as_ref().to_path_buf();
        if let Some(parent) = part_path.parent()
            && !parent.as_os_str().is_empty()
        {
            ensure_temp_dir(parent)?;
        }

        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&part_path)?;

        if let Some(size) = total_size
            && size > 0
        {
            let cur_len = file.metadata().map(|m| m.len()).unwrap_or(0);
            if cur_len < size {
                if prealloc == PreallocMode::Sparse {
                    let _ = enable_windows_sparse(&file);
                }
                file.set_len(size)?;
            }
        }

        // Clamp per-file coalescing buffer between 2 MB and 128 MB
        let max_buffer_bytes = (write_cache_mb as usize).clamp(2, 128) * 1024 * 1024;

        Ok(Self {
            part_path,
            file: Arc::new(file),
            buffer: Mutex::new(CoalesceBuffer {
                chunks: Vec::with_capacity(256),
                buffered_bytes: 0,
            }),
            max_buffer_bytes,
            durable_ranges: Arc::new(StdMutex::new(Vec::new())),
            last_flush: Arc::new(StdMutex::new(Instant::now())),
            last_sync: Arc::new(StdMutex::new(Instant::now())),
            dirty_since_sync: Arc::new(AtomicBool::new(false)),
        })
    }

    /// Record a half-open byte interval `[start, end)` as already durable on disk (e.g. from prior resumed state).
    pub fn mark_durable(&self, start: u64, end_exclusive: u64) {
        if end_exclusive <= start {
            return;
        }
        if let Ok(mut ranges) = self.durable_ranges.lock() {
            merge_interval(&mut ranges, start, end_exclusive);
        }
    }

    /// Return the length of the contiguous durable byte prefix starting at `seg_start`
    /// up to `seg_end_inclusive` (inclusive; `u64::MAX` means unbounded).
    pub fn durable_prefix_len(&self, seg_start: u64, seg_end_inclusive: u64) -> u64 {
        let Ok(ranges) = self.durable_ranges.lock() else {
            return 0;
        };
        let limit = if seg_end_inclusive == u64::MAX {
            u64::MAX
        } else {
            seg_end_inclusive.saturating_add(1)
        };
        for &(s, e) in ranges.iter() {
            if e <= seg_start {
                continue;
            }
            if s > seg_start {
                return 0;
            }
            // s <= seg_start < e
            return e.min(limit).saturating_sub(seg_start);
        }
        0
    }

    /// Flush buffered chunks only if non-empty and `max_age` has elapsed since the last flush.
    /// Returns `Ok(true)` if a flush was executed.
    pub async fn flush_if_stale(&self, max_age: Duration) -> io::Result<bool> {
        let stale = self.last_flush.lock().map(|t| t.elapsed() >= max_age).unwrap_or(false);
        if !stale {
            return Ok(false);
        }
        let chunks = {
            let mut guard = self.buffer.lock().await;
            if guard.chunks.is_empty() {
                if let Ok(mut t) = self.last_flush.lock() {
                    *t = Instant::now();
                }
                return Ok(false);
            }
            guard.buffered_bytes = 0;
            std::mem::take(&mut guard.chunks)
        };
        self.flush_chunks(chunks).await?;
        Ok(true)
    }

    /// Queue a zero-copy `Bytes` chunk at `offset`. Automatically flushes coalesced runs when buffer fills.
    pub async fn write_at(&self, offset: u64, data: Bytes) -> io::Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        let batch_to_flush = {
            let mut guard = self.buffer.lock().await;
            guard.buffered_bytes += data.len();
            guard.chunks.push((offset, data));
            if guard.buffered_bytes >= self.max_buffer_bytes {
                guard.buffered_bytes = 0;
                Some(std::mem::take(&mut guard.chunks))
            } else {
                None
            }
        };

        if let Some(chunks) = batch_to_flush {
            self.flush_chunks(chunks).await?;
        }
        Ok(())
    }

    /// Flush all buffered chunks to disk in sorted, coalesced contiguous runs.
    pub async fn flush(&self) -> io::Result<()> {
        let chunks = {
            let mut guard = self.buffer.lock().await;
            if guard.chunks.is_empty() {
                return Ok(());
            }
            guard.buffered_bytes = 0;
            std::mem::take(&mut guard.chunks)
        };
        self.flush_chunks(chunks).await
    }

    async fn flush_chunks(&self, mut chunks: Vec<(u64, Bytes)>) -> io::Result<()> {
        let file = Arc::clone(&self.file);
        let durable_ranges = Arc::clone(&self.durable_ranges);
        let last_flush = Arc::clone(&self.last_flush);
        let dirty_since_sync = Arc::clone(&self.dirty_since_sync);
        tokio::task::spawn_blocking(move || {
            // Sort by file offset so sequential disk writes coalesce into large contiguous I/O ops
            chunks.sort_by_key(|(off, _)| *off);

            let mut run_offset: Option<u64> = None;
            let mut run_buf: Vec<u8> = Vec::new();
            let mut written_intervals: Vec<(u64, u64)> = Vec::new();
            const MAX_COALESCED_RUN: usize = 4 * 1024 * 1024; // 4 MB per syscall write

            for (off, data) in chunks {
                match run_offset {
                    Some(start)
                        if start + (run_buf.len() as u64) == off && run_buf.len() + data.len() <= MAX_COALESCED_RUN =>
                    {
                        run_buf.extend_from_slice(&data);
                    }
                    Some(start) => {
                        write_all_at(&file, start, &run_buf)?;
                        written_intervals.push((start, start.saturating_add(run_buf.len() as u64)));
                        run_buf.clear();
                        run_offset = Some(off);
                        run_buf.extend_from_slice(&data);
                    }
                    None => {
                        run_offset = Some(off);
                        run_buf.extend_from_slice(&data);
                    }
                }
            }
            if let Some(start) = run_offset
                && !run_buf.is_empty()
            {
                write_all_at(&file, start, &run_buf)?;
                written_intervals.push((start, start.saturating_add(run_buf.len() as u64)));
            }

            if !written_intervals.is_empty() {
                if let Ok(mut ranges) = durable_ranges.lock() {
                    for (s, e) in written_intervals {
                        merge_interval(&mut ranges, s, e);
                    }
                }
                dirty_since_sync.store(true, Ordering::Release);
            }
            if let Ok(mut t) = last_flush.lock() {
                *t = Instant::now();
            }
            Ok(())
        })
        .await
        .map_err(io::Error::other)?
    }

    /// Sync flushed data to disk (called on pause/exit so power loss cannot leave zeroed holes).
    pub async fn sync_data(&self) -> io::Result<()> {
        let file = Arc::clone(&self.file);
        let last_sync = Arc::clone(&self.last_sync);
        let dirty = Arc::clone(&self.dirty_since_sync);
        tokio::task::spawn_blocking(move || {
            // Clear dirty flag BEFORE syncing so a concurrent flush sets it back to true.
            dirty.swap(false, Ordering::AcqRel);
            if let Err(e) = file.sync_data() {
                dirty.store(true, Ordering::Release);
                return Err(e);
            }
            if let Ok(mut t) = last_sync.lock() {
                *t = Instant::now();
            }
            Ok(())
        })
        .await
        .map_err(io::Error::other)?
    }

    /// Periodically sync flushed data to disk if dirty and `max_age` has elapsed (e.g. 30s).
    /// Zero overhead when clean or called more frequently than `max_age`.
    pub async fn sync_if_stale(&self, max_age: Duration) -> io::Result<bool> {
        if !self.dirty_since_sync.load(Ordering::Acquire) {
            return Ok(false);
        }
        let stale = self.last_sync.lock().map(|t| t.elapsed() >= max_age).unwrap_or(false);
        if !stale {
            return Ok(false);
        }
        self.sync_data().await?;
        Ok(true)
    }

    /// Flush, sync, close, and rename `.part` to final destination.
    pub async fn finalize(self, final_path: impl AsRef<Path>) -> io::Result<()> {
        self.flush().await?;
        let part_path = self.part_path;
        let final_path = final_path.as_ref().to_path_buf();
        let file = self.file;

        tokio::task::spawn_blocking(move || {
            file.sync_data()?;
            drop(file);

            if let Some(parent) = final_path.parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent)?;
            }
            // Atomic replacement via `rename` (uses MoveFileExW + MOVEFILE_REPLACE_EXISTING on Windows)
            std::fs::rename(&part_path, &final_path)?;
            write_mark_of_the_web(&final_path);
            prune_empty_temp_dir(&part_path);
            Ok(())
        })
        .await
        .map_err(io::Error::other)?
    }
}

/// Write Windows Mark-of-the-Web (`Zone.Identifier` ADS) so downloaded executables/documents
/// trigger SmartScreen / Protected View. Silently ignored on non-NTFS filesystems.
#[cfg(windows)]
fn write_mark_of_the_web(path: &Path) {
    let mut ads = path.as_os_str().to_os_string();
    ads.push(":Zone.Identifier");
    let _ = std::fs::write(ads, b"[ZoneTransfer]\r\nZoneId=3\r\n");
}

#[cfg(not(windows))]
fn write_mark_of_the_web(_path: &Path) {}

fn mark_motw_recursive(path: &Path) {
    if path.is_file() {
        write_mark_of_the_web(path);
    } else if path.is_dir()
        && let Ok(entries) = std::fs::read_dir(path)
    {
        for entry in entries.flatten() {
            mark_motw_recursive(&entry.path());
        }
    }
}

/// Insert and coalesce half-open interval `[start, end)` into a sorted, non-overlapping slice.
fn merge_interval(ranges: &mut Vec<(u64, u64)>, start: u64, end: u64) {
    if end <= start {
        return;
    }
    let idx = ranges.partition_point(|&(s, _)| s <= start);
    let mut new_start = start;
    let mut new_end = end;
    let mut merge_from = idx;

    if idx > 0 && ranges[idx - 1].1 >= start {
        merge_from = idx - 1;
        new_start = ranges[idx - 1].0;
        new_end = new_end.max(ranges[idx - 1].1);
    }

    let mut merge_to = idx;
    while merge_to < ranges.len() && ranges[merge_to].0 <= new_end {
        new_end = new_end.max(ranges[merge_to].1);
        merge_to += 1;
    }

    ranges.splice(merge_from..merge_to, std::iter::once((new_start, new_end)));
}

pub async fn compute_sha256_file(path: PathBuf) -> io::Result<String> {
    tokio::task::spawn_blocking(move || compute_sha256_file_sync(&path))
        .await
        .map_err(io::Error::other)?
}

fn compute_sha256_file_sync(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

pub async fn remove_file_if_exists(path: PathBuf) {
    let _ = tokio::task::spawn_blocking(move || {
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
    })
    .await;
}

/// Move a completed `.part` file to `final_path`, falling back to copy+delete ONLY across drives.
pub fn move_part_to_final(part_path: &Path, final_path: &Path) -> io::Result<()> {
    if let Some(parent) = final_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::rename(part_path, final_path) {
        Ok(()) => {
            write_mark_of_the_web(final_path);
            prune_empty_temp_dir(part_path);
            Ok(())
        }
        Err(e) if is_cross_device_error(&e) => {
            std::fs::copy(part_path, final_path)?;
            write_mark_of_the_web(final_path);
            let _ = std::fs::remove_file(part_path);
            prune_empty_temp_dir(part_path);
            Ok(())
        }
        Err(e) => Err(e),
    }
}

fn is_cross_device_error(e: &io::Error) -> bool {
    #[cfg(windows)]
    {
        e.raw_os_error() == Some(17) // ERROR_NOT_SAME_DEVICE
    }
    #[cfg(not(windows))]
    {
        e.raw_os_error() == Some(18) // EXDEV
    }
}

/// Create `dir` (and parents), marking any `.windm_tmp` directory component as hidden on Windows.
pub fn ensure_temp_dir(dir: &Path) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    if let Some(tmp_root) = find_temp_root(dir) {
        hide_dir_if_windows(&tmp_root);
    }
    Ok(())
}

/// Validate that a relative path from untrusted torrent/magnet metadata contains
/// only normal path components (no `..`, `.`, root `/`, drive prefix, or UNC).
pub fn is_safe_rel_path(rel: &str) -> bool {
    use std::path::Component;
    let trimmed = rel.trim();
    if trimmed.is_empty() {
        return false;
    }
    let p = Path::new(trimmed);
    let mut has_normal = false;
    for comp in p.components() {
        match comp {
            Component::Normal(s) => {
                if s.is_empty() || s.to_string_lossy().contains(':') {
                    return false;
                }
                has_normal = true;
            }
            _ => return false,
        }
    }
    has_normal
}

/// Remove empty directories walking upward from `path_inside_tmp` up to and including `.windm_tmp`.
/// Never touches the user's download directory above `.windm_tmp`.
pub fn prune_empty_temp_dir(path_inside_tmp: &Path) {
    let Some(tmp_root) = find_temp_root(path_inside_tmp) else {
        return;
    };
    let mut cur = if path_inside_tmp.is_dir() {
        path_inside_tmp.to_path_buf()
    } else {
        match path_inside_tmp.parent() {
            Some(p) => p.to_path_buf(),
            None => return,
        }
    };
    while cur.starts_with(&tmp_root) {
        if std::fs::remove_dir(&cur).is_err() {
            break;
        }
        if cur == tmp_root {
            break;
        }
        match cur.parent() {
            Some(p) => cur = p.to_path_buf(),
            None => break,
        }
    }
}

fn find_temp_root(path: &Path) -> Option<PathBuf> {
    let mut acc = PathBuf::new();
    for comp in path.components() {
        acc.push(comp);
        if comp.as_os_str() == TEMP_DIR_NAME {
            return Some(acc);
        }
    }
    None
}

#[cfg(windows)]
fn hide_dir_if_windows(dir: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_HIDDEN, GetFileAttributesW, INVALID_FILE_ATTRIBUTES, SetFileAttributesW,
    };
    use windows::core::PCWSTR;

    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe {
        let attrs = GetFileAttributesW(PCWSTR(wide.as_ptr()));
        if attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_HIDDEN.0) == 0 {
            let _ = SetFileAttributesW(
                PCWSTR(wide.as_ptr()),
                windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(attrs | FILE_ATTRIBUTE_HIDDEN.0),
            );
        }
    }
}

#[cfg(not(windows))]
fn hide_dir_if_windows(_dir: &Path) {}

#[derive(Debug, Clone)]
pub struct BtMoveOutcome {
    /// Final path of the primary moved file or top-level folder in `final_base_dir`.
    pub final_path: Option<PathBuf>,
    /// Directory to pass to `librqbit` when remounting for seeding (when `can_remount` is true).
    pub remount_dir: PathBuf,
    /// Whether moved layout still matches torrent metadata 1:1 for immediate seeding remount.
    pub can_remount: bool,
    /// True when `FileConflictPolicy::Skip` left one or more pre-existing user files/dirs untouched.
    pub skipped_conflict: bool,
    /// `(old_rel_path, new_rel_path)` pairs for files renamed by `FileConflictPolicy::AutoRename`.
    pub renamed_files: Vec<(String, String)>,
}

/// Move completed BT/Magnet files from `staging_root` (`<download_dir>/.windm_tmp/<task_id>`)
/// into `final_base_dir` (`<download_dir>`), honoring `FileConflictPolicy`.
///
/// - When `selected_rel_files` is `Some(files)` (partial download): only selected files are moved,
///   then `staging_root` (including all unselected placeholder files) is deleted; `can_remount` is `false`.
/// - When `selected_rel_files` is `None` (full download): all entries are moved with zero-copy same-volume
///   renames (merging directories file-by-file on `Overwrite`), and `can_remount` indicates whether
///   `librqbit` can immediately remount at `remount_dir` to continue seeding.
pub fn move_bt_staging_to_final(
    staging_root: &Path,
    resolved_staging_dir: &Path,
    final_base_dir: &Path,
    selected_rel_files: Option<&[String]>,
    policy: FileConflictPolicy,
) -> io::Result<BtMoveOutcome> {
    std::fs::create_dir_all(final_base_dir)?;

    let wrapper_rel = resolved_staging_dir
        .strip_prefix(staging_root)
        .ok()
        .filter(|rel| !rel.as_os_str().is_empty())
        .map(Path::to_path_buf);

    // Case 1: Partial BT download — move only selected files, wipe unselected placeholders, do not seed.
    if let Some(selected) = selected_rel_files {
        let mut first_moved: Option<PathBuf> = None;
        let mut skipped_conflict = false;
        let mut renamed_files = Vec::new();
        let dst_base = match &wrapper_rel {
            Some(w) => final_base_dir.join(w),
            None => final_base_dir.to_path_buf(),
        };

        for rel in selected {
            if !is_safe_rel_path(rel) {
                continue;
            }
            let src = resolved_staging_dir.join(rel);
            if !src.exists() {
                continue;
            }
            let dst = dst_base.join(rel);
            if policy == FileConflictPolicy::Skip && dst.exists() {
                skipped_conflict = true;
            }
            if let Some(moved) = move_single_file_with_policy(&src, &dst, policy)? {
                if moved != dst
                    && let Ok(new_rel) = moved.strip_prefix(&dst_base)
                {
                    renamed_files.push((rel.clone(), new_rel.to_string_lossy().into_owned()));
                }
                if first_moved.is_none() {
                    first_moved = Some(moved);
                }
            }
        }

        let _ = std::fs::remove_dir_all(staging_root);
        prune_empty_temp_dir(staging_root);

        let final_path = if let Some(w) = &wrapper_rel {
            Some(final_base_dir.join(w))
        } else {
            first_moved
        };

        return Ok(BtMoveOutcome {
            final_path,
            remount_dir: final_base_dir.to_path_buf(),
            can_remount: false,
            skipped_conflict,
            renamed_files,
        });
    }

    // Case 2: Full BT download — move all top-level entries from staging_root into final_base_dir.
    let mut entries = Vec::new();
    if staging_root.exists() {
        for entry in std::fs::read_dir(staging_root)? {
            let entry = entry?;
            entries.push(entry.path());
        }
    }

    let is_wrapped = wrapper_rel.is_some();
    let mut final_path: Option<PathBuf> = None;
    let mut remount_dir = if let Some(w) = &wrapper_rel {
        final_base_dir.join(w)
    } else {
        final_base_dir.to_path_buf()
    };
    let mut can_remount = !entries.is_empty();
    let mut skipped_conflict = false;

    for src in entries {
        let Some(name) = src.file_name() else {
            continue;
        };
        let dst = final_base_dir.join(name);

        if src.is_dir() {
            if !dst.exists() {
                rename_or_fallback(&src, &dst)?;
                mark_motw_recursive(&dst);
                if final_path.is_none() {
                    final_path = Some(dst.clone());
                }
                if is_wrapped {
                    remount_dir = dst;
                }
            } else {
                match policy {
                    FileConflictPolicy::Overwrite => {
                        if dst.is_file() {
                            std::fs::remove_file(&dst)?;
                            rename_or_fallback(&src, &dst)?;
                            mark_motw_recursive(&dst);
                        } else {
                            move_dir_contents_with_policy(&src, &dst, FileConflictPolicy::Overwrite)?;
                        }
                        if final_path.is_none() {
                            final_path = Some(dst.clone());
                        }
                        if is_wrapped {
                            remount_dir = dst;
                        }
                    }
                    FileConflictPolicy::AutoRename => {
                        let unique = pick_unique_path(&dst);
                        rename_or_fallback(&src, &unique)?;
                        mark_motw_recursive(&unique);
                        if final_path.is_none() {
                            final_path = Some(unique.clone());
                        }
                        if is_wrapped {
                            remount_dir = unique;
                        } else {
                            // Top-level folder inside torrent metadata was renamed; cannot seed at old name
                            can_remount = false;
                        }
                    }
                    FileConflictPolicy::Skip => {
                        if dst.is_dir() {
                            move_dir_contents_with_policy(&src, &dst, FileConflictPolicy::Skip)?;
                        }
                        if final_path.is_none() {
                            final_path = Some(dst);
                        }
                        can_remount = false;
                        skipped_conflict = true;
                    }
                }
            }
        } else {
            // Top-level file (single-file torrent or loose file)
            if !dst.exists() {
                rename_or_fallback(&src, &dst)?;
                write_mark_of_the_web(&dst);
                if final_path.is_none() {
                    final_path = Some(dst);
                }
            } else {
                match policy {
                    FileConflictPolicy::Overwrite => {
                        if dst.is_dir() {
                            // Never recursively delete a pre-existing user directory when a single-file
                            // torrent collides with its name; fall back to a unique filename instead.
                            let unique = pick_unique_path(&dst);
                            rename_or_fallback(&src, &unique)?;
                            write_mark_of_the_web(&unique);
                            if final_path.is_none() {
                                final_path = Some(unique);
                            }
                            can_remount = false;
                        } else {
                            std::fs::remove_file(&dst)?;
                            rename_or_fallback(&src, &dst)?;
                            write_mark_of_the_web(&dst);
                            if final_path.is_none() {
                                final_path = Some(dst);
                            }
                        }
                    }
                    FileConflictPolicy::AutoRename => {
                        let unique = pick_unique_path(&dst);
                        rename_or_fallback(&src, &unique)?;
                        write_mark_of_the_web(&unique);
                        if final_path.is_none() {
                            final_path = Some(unique);
                        }
                        can_remount = false;
                    }
                    FileConflictPolicy::Skip => {
                        if final_path.is_none() {
                            final_path = Some(dst);
                        }
                        can_remount = false;
                        skipped_conflict = true;
                    }
                }
            }
        }
    }

    let _ = std::fs::remove_dir_all(staging_root);
    prune_empty_temp_dir(staging_root);

    Ok(BtMoveOutcome {
        final_path,
        remount_dir,
        can_remount,
        skipped_conflict,
        renamed_files: Vec::new(),
    })
}

fn move_single_file_with_policy(src: &Path, dst: &Path, policy: FileConflictPolicy) -> io::Result<Option<PathBuf>> {
    if let Some(parent) = dst.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    if !dst.exists() {
        rename_or_fallback(src, dst)?;
        write_mark_of_the_web(dst);
        return Ok(Some(dst.to_path_buf()));
    }
    match policy {
        FileConflictPolicy::Overwrite => {
            if dst.is_dir() {
                // Never recursively delete a pre-existing user directory when a file collides with it.
                let unique = pick_unique_path(dst);
                rename_or_fallback(src, &unique)?;
                write_mark_of_the_web(&unique);
                Ok(Some(unique))
            } else {
                std::fs::remove_file(dst)?;
                rename_or_fallback(src, dst)?;
                write_mark_of_the_web(dst);
                Ok(Some(dst.to_path_buf()))
            }
        }
        FileConflictPolicy::AutoRename => {
            let unique = pick_unique_path(dst);
            rename_or_fallback(src, &unique)?;
            write_mark_of_the_web(&unique);
            Ok(Some(unique))
        }
        FileConflictPolicy::Skip => Ok(Some(dst.to_path_buf())),
    }
}

fn move_dir_contents_with_policy(src_dir: &Path, dst_dir: &Path, policy: FileConflictPolicy) -> io::Result<()> {
    std::fs::create_dir_all(dst_dir)?;
    for entry in std::fs::read_dir(src_dir)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst_dir.join(entry.file_name());
        if src_path.is_dir() {
            if !dst_path.exists() {
                rename_or_fallback(&src_path, &dst_path)?;
                mark_motw_recursive(&dst_path);
            } else if dst_path.is_dir() {
                move_dir_contents_with_policy(&src_path, &dst_path, policy)?;
                let _ = std::fs::remove_dir(&src_path);
            } else if policy == FileConflictPolicy::Overwrite {
                std::fs::remove_file(&dst_path)?;
                rename_or_fallback(&src_path, &dst_path)?;
                mark_motw_recursive(&dst_path);
            }
        } else {
            let _ = move_single_file_with_policy(&src_path, &dst_path, policy)?;
        }
    }
    let _ = std::fs::remove_dir(src_dir);
    Ok(())
}

fn rename_or_fallback(src: &Path, dst: &Path) -> io::Result<()> {
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(rename_err) => {
            // Cross-device fallback for files only; re-raise lock/sharing errors directly
            if src.is_file() {
                let raw = rename_err.raw_os_error();
                // Windows ERROR_NOT_SAME_DEVICE (17) / Unix EXDEV (18)
                if raw == Some(17) || raw == Some(18) {
                    std::fs::copy(src, dst)?;
                    let _ = std::fs::remove_file(src);
                    return Ok(());
                }
            }
            Err(rename_err)
        }
    }
}

fn pick_unique_path(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("download");
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");

    for idx in 1u32..=9999 {
        let name = if ext.is_empty() {
            format!("{stem}({idx})")
        } else {
            format!("{stem}({idx}).{ext}")
        };
        let candidate = parent.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    parent.join(format!("{stem}_new"))
}

#[cfg(windows)]
fn write_all_at(file: &File, mut offset: u64, mut data: &[u8]) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !data.is_empty() {
        let written = file.seek_write(data, offset)?;
        if written == 0 {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "seek_write returned 0"));
        }
        offset += written as u64;
        data = &data[written..];
    }
    Ok(())
}

#[cfg(not(windows))]
fn write_all_at(file: &File, mut offset: u64, mut data: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    while !data.is_empty() {
        let written = file.write_at(data, offset)?;
        if written == 0 {
            return Err(io::Error::new(io::ErrorKind::WriteZero, "write_at returned 0"));
        }
        offset += written as u64;
        data = &data[written..];
    }
    Ok(())
}

#[cfg(windows)]
fn enable_windows_sparse(file: &File) -> io::Result<()> {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::FSCTL_SET_SPARSE;

    let handle = HANDLE(file.as_raw_handle());
    let mut bytes_returned = 0u32;
    unsafe {
        DeviceIoControl(
            handle,
            FSCTL_SET_SPARSE,
            None,
            0,
            None,
            0,
            Some(&mut bytes_returned),
            None,
        )
        .map_err(|e| io::Error::other(e.to_string()))
    }
}

#[cfg(not(windows))]
fn enable_windows_sparse(_file: &File) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn coalesced_out_of_order_writes_and_sha256() {
        let dir = std::env::temp_dir().join("windm_storage_test");
        let _ = std::fs::create_dir_all(&dir);
        let part = dir.join("sample.bin.part");
        let final_p = dir.join("sample.bin");
        let _ = std::fs::remove_file(&part);
        let _ = std::fs::remove_file(&final_p);

        let writer = CoalescedFileWriter::open(&part, Some(10), PreallocMode::Sparse, 16).unwrap();
        writer.write_at(5, Bytes::from_static(b"World")).await.unwrap();
        writer.write_at(0, Bytes::from_static(b"Hello")).await.unwrap();
        writer.finalize(&final_p).await.unwrap();

        let content = std::fs::read(&final_p).unwrap();
        assert_eq!(content, b"HelloWorld");
        let hash = compute_sha256_file(final_p.clone()).await.unwrap();
        assert_eq!(hash, "872e4e50ce9990d8b041330c47c9ddd11bec6b503ae9386a99da8584e9bb12c4");
        let _ = std::fs::remove_file(&final_p);
    }

    #[test]
    fn bt_staging_move_overwrite_dir_and_partial_cleanup() {
        let base = std::env::temp_dir().join("windm_bt_staging_test");
        let _ = std::fs::remove_dir_all(&base);
        let tmp_root = base.join(TEMP_DIR_NAME);

        // 1. Overwrite existing directory merges/overwrites conflicting files without deleting unrelated files
        let existing_dir = base.join("Album");
        std::fs::create_dir_all(&existing_dir).unwrap();
        std::fs::write(existing_dir.join("01.mp3"), b"old").unwrap();
        std::fs::write(existing_dir.join("keep.txt"), b"unrelated").unwrap();

        let staging1 = tmp_root.join("task_1");
        let staged_album = staging1.join("Album");
        std::fs::create_dir_all(&staged_album).unwrap();
        std::fs::write(staged_album.join("01.mp3"), b"new_data").unwrap();
        std::fs::write(staged_album.join("02.mp3"), b"track2").unwrap();

        let out1 = move_bt_staging_to_final(&staging1, &staging1, &base, None, FileConflictPolicy::Overwrite).unwrap();
        assert!(out1.can_remount);
        assert_eq!(out1.remount_dir, base);
        assert_eq!(std::fs::read(existing_dir.join("01.mp3")).unwrap(), b"new_data");
        assert_eq!(std::fs::read(existing_dir.join("02.mp3")).unwrap(), b"track2");
        assert_eq!(std::fs::read(existing_dir.join("keep.txt")).unwrap(), b"unrelated");
        assert!(!staging1.exists());
        assert!(!tmp_root.exists());

        // 2. Partial download moves only selected files and deletes unselected placeholders
        let staging2 = tmp_root.join("task_2");
        let wrapped = staging2.join("Bundle");
        std::fs::create_dir_all(&wrapped).unwrap();
        std::fs::write(wrapped.join("wanted.mkv"), b"video").unwrap();
        std::fs::write(wrapped.join("unwanted.nfo"), b"junk").unwrap();

        let selected = vec!["wanted.mkv".to_string()];
        let out2 = move_bt_staging_to_final(
            &staging2,
            &wrapped,
            &base,
            Some(&selected),
            FileConflictPolicy::Overwrite,
        )
        .unwrap();
        assert!(!out2.can_remount);
        assert_eq!(std::fs::read(base.join("Bundle").join("wanted.mkv")).unwrap(), b"video");
        assert!(!base.join("Bundle").join("unwanted.nfo").exists());
        assert!(!staging2.exists());
        assert!(!tmp_root.exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn durable_intervals_merge_and_prefix_detects_gaps() {
        let mut ranges = Vec::new();
        merge_interval(&mut ranges, 0, 100);
        merge_interval(&mut ranges, 200, 300);
        assert_eq!(ranges, vec![(0, 100), (200, 300)]);

        // Bridging the gap coalesces all three into one interval
        merge_interval(&mut ranges, 100, 200);
        assert_eq!(ranges, vec![(0, 300)]);

        // Overlapping insert
        merge_interval(&mut ranges, 50, 400);
        assert_eq!(ranges, vec![(0, 400)]);

        // Disjoint tail
        merge_interval(&mut ranges, 500, 600);
        assert_eq!(ranges, vec![(0, 400), (500, 600)]);

        // Test durable_prefix_len through writer
        let dir = std::env::temp_dir().join(format!("windm_dur_test_{}", std::process::id()));
        let part = dir.join("file.part");
        let w = CoalescedFileWriter::open(&part, Some(1000), PreallocMode::Sparse, 2).unwrap();
        w.mark_durable(0, 100);
        w.mark_durable(200, 300);
        // Contiguous prefix stops at the gap [100, 200)
        assert_eq!(w.durable_prefix_len(0, 999), 100);
        // Unbounded single-stream query also stops at gap
        assert_eq!(w.durable_prefix_len(0, u64::MAX), 100);
        // Segment starting inside second interval
        assert_eq!(w.durable_prefix_len(200, 249), 50);
        assert_eq!(w.durable_prefix_len(200, 500), 100);
        // Filling the gap advances contiguous prefix to 300
        w.mark_durable(100, 200);
        assert_eq!(w.durable_prefix_len(0, 999), 300);
        drop(w);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn safe_rel_path_rejects_traversal_and_absolute() {
        assert!(is_safe_rel_path("movie.mkv"));
        assert!(is_safe_rel_path("Album/01.flac"));
        assert!(is_safe_rel_path("a\\b\\c.bin"));
        assert!(!is_safe_rel_path(""));
        assert!(!is_safe_rel_path("."));
        assert!(!is_safe_rel_path(".."));
        assert!(!is_safe_rel_path("../secret.txt"));
        assert!(!is_safe_rel_path("a/../b.txt"));
        assert!(!is_safe_rel_path("/etc/passwd"));
        assert!(!is_safe_rel_path("C:\\Windows\\System32\\cmd.exe"));
        assert!(!is_safe_rel_path("\\\\server\\share\\file"));
    }
}
