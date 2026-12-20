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
                short_label: "CPU (Software)".to_string(),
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
            short_label: format!("GPU ({short_api})"),
            detail_label: format!("GPU 硬件加速 · {short_api}"),
        };
    }

    RenderBackendInfo {
        is_gpu: false,
        short_label: "CPU (Software)".to_string(),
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

fn build_app_icon() -> egui::IconData {
    // Rasterize a crisp 64x64 rounded sky-blue (#0284C7) badge with white lightning bolt
    const SIZE: usize = 64;
    let mut rgba = vec![0u8; SIZE * SIZE * 4];
    let bg = [0x02u8, 0x84u8, 0xc7u8];
    let fg = [0xffu8, 0xffu8, 0xffu8];
    let radius = 15.0f32;
    let half = SIZE as f32 * 0.5;

    // Normalized lightning polygon matching Icon::Zap
    let poly: [(f32, f32); 6] = [
        (0.56 * SIZE as f32, 0.14 * SIZE as f32),
        (0.22 * SIZE as f32, 0.54 * SIZE as f32),
        (0.50 * SIZE as f32, 0.54 * SIZE as f32),
        (0.42 * SIZE as f32, 0.86 * SIZE as f32),
        (0.78 * SIZE as f32, 0.46 * SIZE as f32),
        (0.48 * SIZE as f32, 0.46 * SIZE as f32),
    ];

    let point_in_poly = |px: f32, py: f32| -> bool {
        let mut inside = false;
        let mut j = poly.len() - 1;
        for i in 0..poly.len() {
            let (xi, yi) = poly[i];
            let (xj, yj) = poly[j];
            let intersect = ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi);
            if intersect {
                inside = !inside;
            }
            j = i;
        }
        inside
    };

    for y in 0..SIZE {
        for x in 0..SIZE {
            // 4x4 supersampling for smooth edges
            let mut alpha_sum = 0.0f32;
            let mut fg_sum = 0.0f32;
            for sy in 0..4 {
                for sx in 0..4 {
                    let px = x as f32 + (sx as f32 + 0.5) * 0.25;
                    let py = y as f32 + (sy as f32 + 0.5) * 0.25;
                    let dx = (px - half).abs() - (half - 2.0 - radius);
                    let dy = (py - half).abs() - (half - 2.0 - radius);
                    let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
                    if dist <= 0.0 {
                        alpha_sum += 1.0;
                        if point_in_poly(px, py) {
                            fg_sum += 1.0;
                        }
                    }
                }
            }
            let cov = alpha_sum / 16.0;
            if cov > 0.0 {
                let t = (fg_sum / alpha_sum.max(1.0)).clamp(0.0, 1.0);
                let idx = (y * SIZE + x) * 4;
                rgba[idx] = ((bg[0] as f32) * (1.0 - t) + (fg[0] as f32) * t).round() as u8;
                rgba[idx + 1] = ((bg[1] as f32) * (1.0 - t) + (fg[1] as f32) * t).round() as u8;
                rgba[idx + 2] = ((bg[2] as f32) * (1.0 - t) + (fg[2] as f32) * t).round() as u8;
                rgba[idx + 3] = (cov * 255.0).round() as u8;
            }
        }
    }

    egui::IconData {
        rgba,
        width: SIZE as u32,
        height: SIZE as u32,
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        wgpu_options: build_wgpu_options(),
        viewport: egui::ViewportBuilder::default()
            .with_title("WinDM — 高性能桌面下载器")
            .with_icon(std::sync::Arc::new(build_app_icon()))
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([820.0, 580.0]),
        ..Default::default()
    };

    eframe::run_native(
        "WinDM",
        options,
        Box::new(|cc| {
            let backend_info = detect_render_backend(cc);
            let mut app = WinDmApp::new(cc, backend_info);
            if let Some(arg) = std::env::args().nth(1) {
                let trimmed = arg.trim();
                if !trimmed.is_empty() && windm_core::detect_protocol(trimmed).is_some() {
                    app.open_new_task_modal_with_url(trimmed.to_string());
                }
            }
            Ok(Box::new(app))
        }),
    )
}
