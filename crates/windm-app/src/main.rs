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

fn detect_render_backend(cc: &eframe::CreationContext<'_>) -> RenderBackendInfo {
    if let Some(render_state) = &cc.wgpu_render_state {
        let info = render_state.adapter.get_info();
        let backend_name = format!("{:?}", info.backend);
        let is_software = matches!(
            info.device_type,
            eframe::wgpu::DeviceType::Cpu | eframe::wgpu::DeviceType::Other
        );
        if is_software {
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
            detail_label: format!("GPU 硬件加速 · {short_api} ({})", info.name),
        };
    }

    RenderBackendInfo {
        is_gpu: false,
        short_label: "CPU (Software)".to_string(),
        detail_label: "CPU 软件光栅化 (自动降级)".to_string(),
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_title("WinDM — 高性能桌面下载器")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([787.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "WinDM",
        options,
        Box::new(|cc| {
            let backend_info = detect_render_backend(cc);
            Ok(Box::new(WinDmApp::new(cc, backend_info)))
        }),
    )
}
