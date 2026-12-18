use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bytes::Bytes;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex;
use windm_core::PreallocMode;

/// High-throughput random-access file writer with Write Coalescing buffer and Windows sparse/full preallocation.
pub struct CoalescedFileWriter {
    part_path: PathBuf,
    file: Arc<File>,
    buffer: Mutex<CoalesceBuffer>,
    max_buffer_bytes: usize,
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
            std::fs::create_dir_all(parent)?;
        }

        let file = OpenOptions::new()
            .create(true)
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
        })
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
        tokio::task::spawn_blocking(move || {
            // Sort by file offset so sequential disk writes coalesce into large contiguous I/O ops
            chunks.sort_by_key(|(off, _)| *off);

            let mut run_offset: Option<u64> = None;
            let mut run_buf: Vec<u8> = Vec::new();
            const MAX_COALESCED_RUN: usize = 4 * 1024 * 1024; // 4 MB per syscall write

            for (off, data) in chunks {
                match run_offset {
                    Some(start) if start + (run_buf.len() as u64) == off && run_buf.len() + data.len() <= MAX_COALESCED_RUN => {
                        run_buf.extend_from_slice(&data);
                    }
                    Some(start) => {
                        write_all_at(&file, start, &run_buf)?;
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
            }
            Ok(())
        })
        .await
        .map_err(io::Error::other)?
    }

    /// Flush, close, and rename `.part` to final destination.
    pub async fn finalize(self, final_path: impl AsRef<Path>) -> io::Result<()> {
        self.flush().await?;
        let part_path = self.part_path;
        let final_path = final_path.as_ref().to_path_buf();
        let file = self.file;

        tokio::task::spawn_blocking(move || {
            drop(file);

            if final_path.exists() {
                std::fs::remove_file(&final_path)?;
            }
            std::fs::rename(&part_path, &final_path)?;
            Ok(())
        })
        .await
        .map_err(io::Error::other)?
    }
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

/// Move a completed `.part` file to `final_path`, falling back to copy+delete across drives.
pub fn move_part_to_final(part_path: &Path, final_path: &Path) -> io::Result<()> {
    if final_path.exists() {
        std::fs::remove_file(final_path)?;
    }
    match std::fs::rename(part_path, final_path) {
        Ok(()) => Ok(()),
        Err(_) => {
            std::fs::copy(part_path, final_path)?;
            let _ = std::fs::remove_file(part_path);
            Ok(())
        }
    }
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
        assert_eq!(
            hash,
            "872e4e50ce9990d8b041330c47c9ddd11bec6b503ae9386a99da8584e9bb12c4"
        );
        let _ = std::fs::remove_file(&final_p);
    }
}
