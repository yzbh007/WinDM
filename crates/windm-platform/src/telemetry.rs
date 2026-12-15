use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct TelemetrySample {
    pub memory_mb: f64,
    pub cpu_percent: f64,
}

pub struct ProcessTelemetry {
    last_sample_time: Instant,
    last_proc_time_100ns: u64,
    cpu_cores: f64,
    cached: TelemetrySample,
}

impl Default for ProcessTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl ProcessTelemetry {
    pub fn new() -> Self {
        let cores = std::thread::available_parallelism()
            .map(|n| n.get() as f64)
            .unwrap_or(1.0);
        let initial_proc_time = read_process_cpu_time_100ns().unwrap_or(0);
        let initial_mem = read_process_memory_mb().unwrap_or(28.0);

        Self {
            last_sample_time: Instant::now(),
            last_proc_time_100ns: initial_proc_time,
            cpu_cores: cores.max(1.0),
            cached: TelemetrySample {
                memory_mb: initial_mem,
                cpu_percent: 0.4,
            },
        }
    }

    /// Low-overhead polling (refreshes at most once every `interval`, e.g. 1.5s).
    pub fn sample_if_due(&mut self, interval: Duration) -> TelemetrySample {
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(self.last_sample_time);
        if elapsed < interval {
            return self.cached;
        }

        if let Some(mem) = read_process_memory_mb() {
            self.cached.memory_mb = mem;
        }

        if let Some(proc_time) = read_process_cpu_time_100ns() {
            let delta_proc = proc_time.saturating_sub(self.last_proc_time_100ns) as f64;
            let elapsed_100ns = elapsed.as_secs_f64() * 10_000_000.0;
            if elapsed_100ns > 0.0 {
                let pct = (delta_proc / (elapsed_100ns * self.cpu_cores)) * 100.0;
                self.cached.cpu_percent = pct.clamp(0.0, 100.0);
            }
            self.last_proc_time_100ns = proc_time;
        }

        self.last_sample_time = now;
        self.cached
    }

    pub fn current(&self) -> TelemetrySample {
        self.cached
    }
}

#[cfg(windows)]
fn read_process_memory_mb() -> Option<f64> {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::GetCurrentProcess;

    unsafe {
        let mut counters = PROCESS_MEMORY_COUNTERS::default();
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, size).is_ok() {
            return Some(counters.WorkingSetSize as f64 / (1024.0 * 1024.0));
        }
    }
    None
}

#[cfg(not(windows))]
fn read_process_memory_mb() -> Option<f64> {
    None
}

#[cfg(windows)]
fn read_process_cpu_time_100ns() -> Option<u64> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    unsafe {
        let mut creation = FILETIME::default();
        let mut exit = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        if GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
        .is_ok()
        {
            let k = (u64::from(kernel.dwHighDateTime) << 32) | u64::from(kernel.dwLowDateTime);
            let u = (u64::from(user.dwHighDateTime) << 32) | u64::from(user.dwLowDateTime);
            return Some(k.saturating_add(u));
        }
    }
    None
}

#[cfg(not(windows))]
fn read_process_cpu_time_100ns() -> Option<u64> {
    None
}
