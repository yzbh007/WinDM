use crate::model::{Task, TaskStatus};

/// Format size from MB into B, KB, MB, or GB string.
pub fn format_size_mb(mb: f64) -> String {
    if !mb.is_finite() || mb <= 0.0 {
        return "0 MB".to_string();
    }
    if mb >= 1024.0 {
        format!("{:.2} GB", mb / 1024.0)
    } else if mb >= 1.0 {
        format!("{:.0} MB", mb)
    } else {
        let kb = mb * 1024.0;
        if kb >= 1023.5 {
            "1 MB".to_string()
        } else if kb >= 1.0 {
            format!("{:.0} KB", kb)
        } else {
            let bytes = (kb * 1024.0).round().max(1.0) as u64;
            format!("{bytes} B")
        }
    }
}

/// Format raw byte count into human-readable disk space (MB / GB / TB).
pub fn format_size_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;

    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.0} KB", (b / KB).max(0.0))
    }
}

/// Adaptive speed formatting strictly per UI_SPEC.md §4:
/// - `< 1 MB/s` -> `KB/s` (integer)
/// - `>= 1 MB/s` and `< 1 GB/s` -> `MB/s` (1 decimal)
/// - `>= 1 GB/s` -> `GB/s` (2 decimals)
pub fn format_speed_mbps(mb_per_sec: f64) -> String {
    if mb_per_sec <= 0.0 || !mb_per_sec.is_finite() {
        return "0 KB/s".to_string();
    }
    if mb_per_sec >= 1024.0 {
        format!("{:.2} GB/s", mb_per_sec / 1024.0)
    } else if mb_per_sec >= 1.0 {
        format!("{:.1} MB/s", mb_per_sec)
    } else {
        let kb = (mb_per_sec * 1024.0).round().max(1.0) as u64;
        format!("{kb} KB/s")
    }
}

/// Format remaining time for an active task.
pub fn format_eta(task: &Task) -> String {
    if task.status != TaskStatus::Active || task.down_speed <= 0.001 {
        return "--:--".to_string();
    }
    let remain_mb = (task.total_mb - task.downloaded_mb).max(0.0);
    let sec = (remain_mb / task.down_speed).ceil() as u64;
    if sec > 3600 {
        let h = sec / 3600;
        let m = (sec % 3600) / 60;
        format!("{h}h {m:02}m")
    } else {
        let m = sec / 60;
        let s = sec % 60;
        format!("{m:02}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adaptive_speed_units() {
        assert_eq!(format_speed_mbps(0.0), "0 KB/s");
        assert_eq!(format_speed_mbps(0.78), "799 KB/s");
        assert_eq!(format_speed_mbps(96.2), "96.2 MB/s");
        assert_eq!(format_speed_mbps(1126.4), "1.10 GB/s");
    }

    #[test]
    fn adaptive_size_units_from_mb() {
        assert_eq!(format_size_mb(0.0), "0 MB");
        assert_eq!(format_size_mb(512.0 / (1024.0 * 1024.0)), "512 B");
        assert_eq!(format_size_mb(4.05 / 1024.0), "4 KB");
        assert_eq!(format_size_mb(1023.9 / 1024.0), "1 MB");
        assert_eq!(format_size_mb(12.3), "12 MB");
        assert_eq!(format_size_mb(2048.0), "2.00 GB");
    }
}
