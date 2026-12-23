pub mod clipboard;
pub mod dialog;
pub mod fonts;
pub mod fs_info;
pub mod geoip;
pub mod instance;
pub mod secrets;
pub mod sound;
pub mod sys_proxy;
pub mod telemetry;

pub use clipboard::ClipboardWatcher;
pub use dialog::{
    open_in_explorer, pick_folder, pick_torrent_file, primary_work_area_logical, save_file_as,
    set_window_titlebar_appearance,
};
pub use fonts::{LoadedFonts, load_system_fonts_for_language, system_text_scale_factor};
pub use fs_info::{DiskSpaceInfo, default_download_dir, disk_free_space_for_path, format_local_timestamp};
pub use geoip::lookup_country_code;
pub use instance::{
    SingleInstanceGuard, acquire_single_instance, acquire_single_instance_with_wait, activate_existing_window,
    wait_for_process_exit,
};
pub use secrets::{protect_secret, unprotect_secret};
pub use sound::play_completion_chime;
pub use sys_proxy::resolve_system_proxy;
pub use telemetry::{ProcessTelemetry, TelemetrySample};
