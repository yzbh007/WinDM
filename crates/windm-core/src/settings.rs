use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Light,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    ZhCn,
    ZhTw,
    En,
    Ja,
    Ko,
}

impl Language {
    pub const ALL: [Self; 5] = [Self::ZhCn, Self::ZhTw, Self::En, Self::Ja, Self::Ko];

    pub fn locale_code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::ZhTw => "zh-TW",
            Self::En => "en",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    pub fn native_name(self) -> &'static str {
        match self {
            Self::ZhCn => "简体中文",
            Self::ZhTw => "繁體中文",
            Self::En => "English",
            Self::Ja => "日本語",
            Self::Ko => "한국어",
        }
    }

    pub fn from_system_locale(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.starts_with("zh") {
            if lower.contains("tw") || lower.contains("hk") || lower.contains("mo") || lower.contains("hant") {
                Self::ZhTw
            } else {
                Self::ZhCn
            }
        } else if lower.starts_with("ja") {
            Self::Ja
        } else if lower.starts_with("ko") {
            Self::Ko
        } else if lower.starts_with("en") {
            Self::En
        } else {
            Self::ZhCn
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProxyMode {
    None,
    System,
    Http,
    Ftp,
    Socks5,
}

impl ProxyMode {
    pub const ALL: [Self; 5] = [Self::None, Self::System, Self::Http, Self::Ftp, Self::Socks5];

    pub fn requires_custom_fields(self) -> bool {
        matches!(self, Self::Http | Self::Ftp | Self::Socks5)
    }

    pub fn protocol_tag(self) -> &'static str {
        match self {
            Self::None => "NONE",
            Self::System => "SYSTEM",
            Self::Http => "HTTP",
            Self::Ftp => "FTP",
            Self::Socks5 => "SOCKS5",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum FileConflictPolicy {
    #[default]
    AutoRename,
    Skip,
    Overwrite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PreallocMode {
    Sparse,
    Full,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub language: Language,
    pub theme: ThemeMode,
    /// UI / text scale percentage (`0` = follow system `TextScaleFactor`, `80..=200` = manual %).
    #[serde(default)]
    pub ui_scale_percent: u16,
    pub download_dir: String,
    pub max_down_tasks: usize,
    pub max_up_tasks: usize,
    pub default_threads: u8,
    pub down_limit_on: bool,
    #[serde(default = "default_down_limit_kb")]
    pub down_limit_kb: u32,
    pub up_limit_on: bool,
    #[serde(default = "default_up_limit_kb")]
    pub up_limit_kb: u32,
    pub auto_resume: bool,
    pub sound_notify: bool,
    #[serde(default)]
    pub file_conflict_policy: FileConflictPolicy,
    #[serde(default = "default_true")]
    pub delete_local_file_default: bool,
    #[serde(default = "default_true")]
    pub clipboard_monitor: bool,
    #[serde(default = "default_clipboard_file_types")]
    pub clipboard_file_types: String,
    #[serde(default = "default_clipboard_excluded_sites")]
    pub clipboard_excluded_sites: String,
    pub proxy_mode: ProxyMode,
    pub proxy_host: String,
    pub proxy_port: String,
    pub proxy_user: String,
    pub proxy_pass: String,
    pub write_cache_mb: u32,
    pub prealloc_mode: PreallocMode,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
}

fn default_true() -> bool {
    true
}

fn default_down_limit_kb() -> u32 {
    10240
}

fn default_up_limit_kb() -> u32 {
    1024
}

pub fn default_clipboard_file_types() -> String {
    "00* 3DM 3DS 3GP 3MF 7Z AAB AAC ABC ACE AFDESIGN AFPHOTO AI AIF AIFF APE APK APKM APKS APPIMAGE APPX APPXBUNDLE ARJ ARROW ARW ASF AU AVI AVRO AZW AZW3 BAK BAM BIN BLEND BZ BZ2 C4D CAB CAF CBR CBZ CCD CHD CKPT CPIO CR2 CR3 CRAM CSO DAE DAT DCM DDS DEB DFF DIVX DJVU DMG DNG DOC DOCX DSF DWG DXF EPS EPUB EXE EXR F3D F4V FASTA FASTQ FB2 FBX FEATHER FIG FITS FLAC FLATPAK FQ GCODE GCZ GEM GGML GGUF GLB GLTF GPKG GRIB GRIB2 GZ GZIP H5 HDF5 HDR IGES IGS IMG INDD IPA ISO ISZ JAR JOBLIB JSONL KERAS KRA LAS LAZ LLAMAFILE LWO LZ LZ4 LZH LZMA M2T M2TS M2V M4A M4B M4V MA MAT MAX MB MBTILES MDF MDS MID MIDI MKA MKV MLMODEL MOBI MOV MP3 MP4 MPA MPE MPEG MPG MSI MSIX MSIXBUNDLE MSP MSU MTS MXF NC NDJSON NEF NEMO NII NPY NPZ NRG NSP NSZ NUPKG OBJ ODP ODS ODT OGG OGM OGV ONNX OPUS ORC ORF OTF OVA OVF PAK PARQUET PB PBF PDF PICKLE PK3 PK4 PKG PKL PLJ PLY POTX PPS PPSX PPT PPTX PSB PSD PT PTH QCOW QCOW2 QT R0* R1* R2* R3* R4* R5* R6* R7* R8* R9* RA RAF RAR RDS RM RMVB RPM RTF RUN RVZ RW2 SAFETENSORS SEA SF2 SFZ SHP SIT SITX SKETCH SKP SLDASM SLDPRT SNAP SQLITE SQLITE3 STEP STL STP TAR TBZ TBZ2 TFLITE TGA TGZ TIF TIFF TLZ TORRENT TTA TTC TTF TXZ TZST UNITYPACKAGE USD USDA USDC USDZ VDB VDI VHD VHDX VMDK VOB VPK VSIX WAV WBFS WEBM WHL WIM WMA WMV WRL WTV WUA WV X3D XAPK XCF XCI XLS XLSB XLSM XLSX XZ Z Z0* ZIP ZIPX ZPR ZST ZTL".to_string()
}

pub fn default_clipboard_excluded_sites() -> String {
    "*.update.microsoft.com download.windowsupdate.com *.download.windowsupdate.com siteseal.thawte.com ecom.cimetz.com *.voice2page.com".to_string()
}

impl AppSettings {
    pub const THREAD_OPTIONS: [u8; 7] = [1, 2, 4, 8, 16, 24, 32];
    pub const WRITE_CACHE_OPTIONS: [u32; 3] = [16, 64, 128];
    pub const UI_SCALE_PRESETS: [u16; 9] = [0, 90, 100, 110, 125, 140, 150, 175, 200];

    pub fn with_defaults(download_dir: String, language: Language) -> Self {
        Self {
            language,
            theme: ThemeMode::Dark,
            ui_scale_percent: 0,
            download_dir,
            max_down_tasks: 3,
            max_up_tasks: 3,
            default_threads: 8,
            down_limit_on: false,
            down_limit_kb: default_down_limit_kb(),
            up_limit_on: false,
            up_limit_kb: default_up_limit_kb(),
            auto_resume: true,
            sound_notify: true,
            file_conflict_policy: FileConflictPolicy::AutoRename,
            delete_local_file_default: true,
            clipboard_monitor: true,
            clipboard_file_types: default_clipboard_file_types(),
            clipboard_excluded_sites: default_clipboard_excluded_sites(),
            proxy_mode: ProxyMode::None,
            proxy_host: "127.0.0.1".to_string(),
            proxy_port: "7890".to_string(),
            proxy_user: String::new(),
            proxy_pass: String::new(),
            write_cache_mb: 64,
            prealloc_mode: PreallocMode::Sparse,
            auto_check_updates: true,
        }
    }
}
