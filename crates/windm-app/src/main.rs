#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use mimalloc::MiMalloc;

#[global_allocator]
static GLOBAL: MiMalloc = MiMalloc;

rust_i18n::i18n!("../../locales", fallback = "zh-CN");

mod app;
mod i18n;
mod icons;
mod runtime;
mod theme;
mod ui;
mod updater;

use app::{RenderBackendInfo, WinDmApp};

fn is_software_adapter(info: &eframe::wgpu::AdapterInfo) -> bool {
    if info.device_type == eframe::wgpu::DeviceType::Cpu {
        return true;
    }
    if info.device_type == eframe::wgpu::DeviceType::Other {
        let lower = info.name.to_ascii_lowercase();
        return lower.contains("llvmpipe")
            || lower.contains("swiftshader")
            || lower.contains("basic render")
            || lower.contains("gdi generic")
            || lower.contains("software");
    }
    false
}

fn detect_render_backend(cc: &eframe::CreationContext<'_>) -> RenderBackendInfo {
    if let Some(render_state) = &cc.wgpu_render_state {
        let info = render_state.adapter.get_info();
        let backend_name = format!("{:?}", info.backend);
        if is_software_adapter(&info) {
            return RenderBackendInfo {
                is_gpu: false,
                detail_label: format!("CPU 软件光栅化 · {} ({})", backend_name, info.name),
            };
        }
        let short_api = match info.backend {
            eframe::wgpu::Backend::Dx12 => "DX12",
            eframe::wgpu::Backend::Vulkan => "Vulkan",
            eframe::wgpu::Backend::Gl => "OpenGL",
            eframe::wgpu::Backend::Metal => "Metal",
            _ => "GPU",
        };
        return RenderBackendInfo {
            is_gpu: true,
            detail_label: format!("GPU 硬件加速 · {short_api}"),
        };
    }

    RenderBackendInfo {
        is_gpu: false,
        detail_label: "CPU 软件光栅化 (自动降级)".to_string(),
    }
}

fn adapter_priority(adapter: &eframe::wgpu::Adapter) -> (u8, u8, u8) {
    let info = adapter.get_info();
    // Always prefer hardware GPUs over software/virtual rasterizers.
    let is_hw = u8::from(!is_software_adapter(&info));
    // Prefer stable OpenGL on Windows to avoid DX12 swapchain 1-frame line glitches,
    // falling back to DX12 when hardware OpenGL is unavailable.
    let backend_rank = match info.backend {
        eframe::wgpu::Backend::Gl | eframe::wgpu::Backend::Metal => 4,
        eframe::wgpu::Backend::Dx12 => 3,
        eframe::wgpu::Backend::Vulkan => 2,
        _ => 1,
    };
    let device_rank = match info.device_type {
        eframe::wgpu::DeviceType::DiscreteGpu => 4,
        eframe::wgpu::DeviceType::IntegratedGpu => 3,
        eframe::wgpu::DeviceType::Other => 2,
        eframe::wgpu::DeviceType::VirtualGpu => 1,
        eframe::wgpu::DeviceType::Cpu => 0,
    };
    (is_hw, backend_rank, device_rank)
}

fn build_wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    // On Windows, avoid Vulkan by default because some Intel Vulkan drivers (igvk64.dll)
    // crash with STATUS_ACCESS_VIOLATION during descriptor pool creation.
    if cfg!(target_os = "windows") && eframe::wgpu::Backends::from_env().is_none() {
        setup.instance_descriptor.backends = eframe::wgpu::Backends::DX12 | eframe::wgpu::Backends::GL;
    }
    setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, surface| {
        adapters
            .iter()
            .filter(|a| surface.is_none_or(|s| a.is_surface_supported(s)))
            .max_by_key(|a| adapter_priority(a))
            .cloned()
            .ok_or_else(|| "no suitable wgpu adapter found".to_string())
    }));

    eframe::egui_wgpu::WgpuConfiguration {
        wgpu_setup: eframe::egui_wgpu::WgpuSetup::CreateNew(setup),
        ..Default::default()
    }
}

fn cleanup_old_binary_if_present() {
    if let Ok(exe) = std::env::current_exe() {
        let old = updater::old_exe_path(&exe);
        if old.exists() {
            let _ = std::fs::remove_file(&old);
        }
        let staged = updater::staged_exe_path(&exe);
        if staged.exists() {
            let _ = std::fs::remove_file(&staged);
        }
    }
}

fn parse_wait_pid(args: &[String]) -> Option<u32> {
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        if arg == "--wait-pid"
            && let Some(val) = iter.next()
            && let Ok(pid) = val.parse::<u32>()
        {
            return Some(pid);
        }
    }
    None
}

fn first_url_arg(args: &[String]) -> Option<&str> {
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        if arg == "--wait-pid" {
            let _ = iter.next();
            continue;
        }
        if arg == "--cleanup-old" {
            continue;
        }
        let trimmed = arg.trim();
        if !trimmed.is_empty() && windm_core::detect_protocol(trimmed).is_some() {
            return Some(trimmed);
        }
    }
    None
}

fn peek_saved_ui_scale_percent() -> u16 {
    let db_path = windm_storage::default_db_path();
    if !db_path.exists() {
        return 0;
    }
    windm_storage::StorageDb::open(&db_path)
        .ok()
        .and_then(|db| db.load_settings().ok().flatten())
        .map(|s| s.ui_scale_percent)
        .unwrap_or(0)
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().collect();
    let wait_pid = parse_wait_pid(&args);
    if let Some(pid) = wait_pid {
        windm_platform::wait_for_process_exit(pid, 15_000);
    }

    let instance_guard = if wait_pid.is_some() {
        windm_platform::acquire_single_instance_with_wait("Local\\WinDM_SingleInstance", 10_000)
    } else {
        windm_platform::acquire_single_instance("Local\\WinDM_SingleInstance")
    };
    let Some(_instance_guard) = instance_guard else {
        let _ = windm_platform::activate_existing_window("WinDM — 高性能桌面下载器", "WinDM");
        eprintln!("[WinDM] Another instance is already running.");
        return Ok(());
    };

    cleanup_old_binary_if_present();

    let initial_url = first_url_arg(&args).map(str::to_string);

    theme::set_ui_scale_percent(peek_saved_ui_scale_percent());
    let max_inner = windm_platform::primary_work_area_logical().map(theme::layout::max_inner_from_work_area);
    let initial_size = theme::layout::default_window_size(max_inner);
    let min_size = theme::layout::min_window_size(max_inner);

    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: build_wgpu_options(),
        centered: true,
        viewport: egui::ViewportBuilder::default()
            .with_title("WinDM — 高性能桌面下载器")
            .with_icon(std::sync::Arc::new(icons::build_app_icon()))
            .with_inner_size(initial_size)
            .with_min_inner_size(min_size),
        ..Default::default()
    };

    eframe::run_native(
        "WinDM",
        options,
        Box::new(move |cc| {
            let backend_info = detect_render_backend(cc);
            let mut app = WinDmApp::new(cc, backend_info);
            if let Some(url) = initial_url {
                app.open_new_task_modal_with_url(url);
            }
            Ok(Box::new(app))
        }),
    )
}
