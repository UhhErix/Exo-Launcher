use crate::InstallError;
use std::path::Path;

pub const WINDOW_W: f32 = 560.0;
pub const WINDOW_H: f32 = 400.0;
pub const INSTALLER_FONT_BYTES: &[u8] = include_bytes!("../assets/ExoLauncherSans-Installer.ttf");

const SPACE_4: f32 = 4.0;
const SPACE_8: f32 = 8.0;
const SPACE_12: f32 = 12.0;
const SPACE_16: f32 = 16.0;
const SPACE_24: f32 = 24.0;
const SHEET_PAD: f32 = 32.0;
const RADIUS_SHEET: f32 = 20.0;
const RADIUS_FIELD: f32 = 12.0;
const CONTROL_H: f32 = 40.0;
const PROGRESS_H: f32 = 4.0;

#[derive(Debug, Clone, Copy)]
pub struct D2dBenchResult {
    pub hwnd_create_ms: f64,
    pub first_paint_ms: f64,
    pub total_ms: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum InstallerState {
    Welcome {
        version: String,
        install_dir: String,
        required_bytes: u64,
        available_bytes: u64,
    },
    NotEnoughSpace {
        install_dir: String,
        required_bytes: u64,
        available_bytes: u64,
    },
    Downloading {
        version: String,
        downloaded_bytes: u64,
        total_bytes: u64,
        bytes_per_sec: u64,
        eta_secs: u64,
    },
    Verifying {
        version: String,
        fraction: f32,
    },
    Installing {
        version: String,
        install_dir: String,
        fraction: f32,
    },
    Updating {
        from_version: String,
        to_version: String,
        applied_bytes: u64,
        total_bytes: u64,
        fraction: f32,
    },
    Repairing {
        version: String,
        checked_files: usize,
        total_files: usize,
        fraction: f32,
    },
    AlreadyRunning {
        version: String,
    },
    Failed {
        title: String,
        detail: String,
        offline: bool,
    },
    CancelConfirm {
        stage_label: String,
    },
    Done {
        version: String,
        install_dir: String,
    },
    Uninstall {
        version: String,
        keep_data: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusTone {
    Neutral,
    Live,
    Warn,
    Alert,
}

#[derive(Debug, Clone, PartialEq)]
pub struct InstallerCopy {
    pub slug: &'static str,
    pub version_tag: String,
    pub title: String,
    pub body: String,
    pub status_dot: Option<(StatusTone, String)>,
    pub field_label: Option<String>,
    pub field_value: Option<String>,
    pub field_action: Option<String>,
    pub field_hint: Option<String>,
    pub progress: Option<(f32, String, String, String)>,
    pub checkbox: Option<(String, bool)>,
    pub footer_note: Option<String>,
    pub secondary_action: Option<String>,
    pub primary_action: Option<(String, bool)>,
    pub dismissible: bool,
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= MB {
        if b >= 100.0 * MB {
            format!("{:.0} MB", b / MB)
        } else {
            format!("{:.1} MB", b / MB)
        }
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

pub fn format_speed(bytes_per_sec: u64) -> String {
    format!("{}/s", format_bytes(bytes_per_sec))
}

pub fn format_eta(secs: u64) -> String {
    if secs < 60 {
        format!("{secs} sec left")
    } else {
        let mins = secs.div_ceil(60);
        format!("{mins} min left")
    }
}

pub fn describe_state(state: &InstallerState) -> InstallerCopy {
    match state {
        InstallerState::Welcome {
            version,
            install_dir,
            required_bytes,
            available_bytes,
        } => InstallerCopy {
            slug: "welcome",
            version_tag: crate::version_label(version),
            title: "Install Exo".into(),
            body: "Games, Discord, music, and captures in one place.".into(),
            status_dot: None,
            field_label: Some("Install location".into()),
            field_value: Some(install_dir.clone()),
            field_action: Some("Change".into()),
            field_hint: Some(format!(
                "{} needed · {} free",
                format_bytes(*required_bytes),
                format_bytes(*available_bytes)
            )),
            progress: None,
            checkbox: None,
            footer_note: None,
            secondary_action: Some("Cancel".into()),
            primary_action: Some(("Install".into(), false)),
            dismissible: true,
        },
        InstallerState::NotEnoughSpace {
            install_dir,
            required_bytes,
            available_bytes,
        } => InstallerCopy {
            slug: "not-enough-space",
            version_tag: "Space check".into(),
            title: "Not enough free space".into(),
            body: format!(
                "Exo needs {} to install, but only {} is free in this location.",
                format_bytes(*required_bytes),
                format_bytes(*available_bytes)
            ),
            status_dot: Some((
                StatusTone::Warn,
                "Free up space or pick another drive".into(),
            )),
            field_label: Some("Install location".into()),
            field_value: Some(install_dir.clone()),
            field_action: Some("Change".into()),
            field_hint: Some(format!(
                "Short by {}",
                format_bytes(required_bytes.saturating_sub(*available_bytes))
            )),
            progress: None,
            checkbox: None,
            footer_note: None,
            secondary_action: Some("Cancel".into()),
            primary_action: Some(("Choose folder".into(), false)),
            dismissible: true,
        },
        InstallerState::Downloading {
            version,
            downloaded_bytes,
            total_bytes,
            bytes_per_sec,
            eta_secs,
        } => {
            let frac = if *total_bytes > 0 {
                (*downloaded_bytes as f32 / *total_bytes as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let pct = (frac * 100.0).round() as u32;
            InstallerCopy {
                slug: "downloading",
                version_tag: crate::version_label(version),
                title: "Downloading Exo".into(),
                body: "Getting the latest verified package.".into(),
                status_dot: None,
                field_label: None,
                field_value: None,
                field_action: None,
                field_hint: None,
                progress: Some((
                    frac,
                    format!("{pct}%"),
                    format!(
                        "{} · {}",
                        format_speed(*bytes_per_sec),
                        format_eta(*eta_secs)
                    ),
                    format!(
                        "{} of {}",
                        format_bytes(*downloaded_bytes),
                        format_bytes(*total_bytes)
                    ),
                )),
                checkbox: None,
                footer_note: None,
                secondary_action: Some("Cancel".into()),
                primary_action: None,
                dismissible: true,
            }
        }
        InstallerState::Verifying { version, fraction } => {
            let frac = fraction.clamp(0.0, 1.0);
            let pct = (frac * 100.0).round() as u32;
            let shown = crate::version_label(version);
            InstallerCopy {
                slug: "verifying",
                version_tag: shown.clone(),
                title: "Verifying files".into(),
                body: "Checking the signature and file integrity before installing.".into(),
                status_dot: None,
                field_label: None,
                field_value: None,
                field_action: None,
                field_hint: None,
                progress: Some((
                    frac,
                    format!("{pct}%"),
                    "Signature check".into(),
                    format!("Verifying Exo {shown}"),
                )),
                checkbox: None,
                footer_note: None,
                secondary_action: Some("Cancel".into()),
                primary_action: None,
                dismissible: true,
            }
        }
        InstallerState::Installing {
            version,
            install_dir,
            fraction,
        } => {
            let frac = fraction.clamp(0.0, 1.0);
            let pct = (frac * 100.0).round() as u32;
            InstallerCopy {
                slug: "installing",
                version_tag: crate::version_label(version),
                title: "Installing Exo".into(),
                body: "Placing files and adding Start Menu and Desktop shortcuts.".into(),
                status_dot: None,
                field_label: None,
                field_value: None,
                field_action: None,
                field_hint: None,
                progress: Some((
                    frac,
                    format!("{pct}%"),
                    "Almost done".into(),
                    install_dir.clone(),
                )),
                checkbox: None,
                footer_note: Some("This takes a few seconds.".into()),
                secondary_action: None,
                primary_action: None,
                dismissible: false,
            }
        }
        InstallerState::Updating {
            from_version,
            to_version,
            applied_bytes,
            total_bytes,
            fraction,
        } => {
            let frac = fraction.clamp(0.0, 1.0);
            let pct = (frac * 100.0).round() as u32;
            let from_shown = crate::version_label(from_version);
            let to_shown = crate::version_label(to_version);
            InstallerCopy {
                slug: "updating",
                version_tag: format!("{from_shown} \u{2192} {to_shown}"),
                title: "Updating Exo".into(),
                body: "Your games, settings, and sign-ins stay untouched.".into(),
                status_dot: None,
                field_label: None,
                field_value: None,
                field_action: None,
                field_hint: None,
                progress: Some((
                    frac,
                    format!("{pct}%"),
                    format!("Exo {to_shown}"),
                    format!(
                        "{} of {}",
                        format_bytes(*applied_bytes),
                        format_bytes(*total_bytes)
                    ),
                )),
                checkbox: None,
                footer_note: None,
                secondary_action: Some("Cancel".into()),
                primary_action: None,
                dismissible: true,
            }
        }
        InstallerState::Repairing {
            version,
            checked_files,
            total_files,
            fraction,
        } => {
            let frac = fraction.clamp(0.0, 1.0);
            let pct = (frac * 100.0).round() as u32;
            InstallerCopy {
                slug: "repairing",
                version_tag: crate::version_label(version),
                title: "Repairing Exo".into(),
                body: "Restoring missing or changed files without touching your library.".into(),
                status_dot: None,
                field_label: None,
                field_value: None,
                field_action: None,
                field_hint: None,
                progress: Some((
                    frac,
                    format!("{pct}%"),
                    format!("{checked_files} of {total_files} files"),
                    "Checking installation".into(),
                )),
                checkbox: None,
                footer_note: None,
                secondary_action: Some("Cancel".into()),
                primary_action: None,
                dismissible: true,
            }
        }
        InstallerState::AlreadyRunning { version } => InstallerCopy {
            slug: "already-running",
            version_tag: crate::version_label(version),
            title: "Exo is open".into(),
            body: "Close Exo so the installer can replace files cleanly. Running games stay open."
                .into(),
            status_dot: Some((StatusTone::Warn, "Waiting for Exo to close".into())),
            field_label: None,
            field_value: None,
            field_action: None,
            field_hint: None,
            progress: None,
            checkbox: None,
            footer_note: None,
            secondary_action: Some("Cancel".into()),
            primary_action: Some(("Close Exo and continue".into(), false)),
            dismissible: true,
        },
        InstallerState::Failed {
            title,
            detail,
            offline,
        } => InstallerCopy {
            slug: if *offline { "offline" } else { "failed" },
            version_tag: if *offline {
                "Offline".into()
            } else {
                "Error".into()
            },
            title: title.clone(),
            body: detail.clone(),
            status_dot: Some((
                StatusTone::Alert,
                if *offline {
                    "No internet connection".into()
                } else {
                    "Nothing was changed on this PC".into()
                },
            )),
            field_label: None,
            field_value: None,
            field_action: None,
            field_hint: None,
            progress: None,
            checkbox: None,
            footer_note: None,
            secondary_action: Some("Cancel".into()),
            primary_action: Some(("Try again".into(), false)),
            dismissible: true,
        },
        InstallerState::CancelConfirm { stage_label } => InstallerCopy {
            slug: "cancel",
            version_tag: stage_label.clone(),
            title: "Cancel installation?".into(),
            body: "Exo has not finished installing. Any temporary files will be removed.".into(),
            status_dot: None,
            field_label: None,
            field_value: None,
            field_action: None,
            field_hint: None,
            progress: None,
            checkbox: None,
            footer_note: None,
            secondary_action: Some("Keep installing".into()),
            primary_action: Some(("Cancel install".into(), true)),
            dismissible: true,
        },
        InstallerState::Done {
            version,
            install_dir,
        } => InstallerCopy {
            slug: "done",
            version_tag: crate::version_label(version),
            title: "Exo is ready".into(),
            body: "Your stores and installed games will be scanned automatically when Exo opens."
                .into(),
            status_dot: Some((StatusTone::Live, format!("Installed to {install_dir}"))),
            field_label: None,
            field_value: None,
            field_action: None,
            field_hint: None,
            progress: None,
            checkbox: None,
            footer_note: None,
            secondary_action: Some("Close".into()),
            primary_action: Some(("Open Exo".into(), false)),
            dismissible: true,
        },
        InstallerState::Uninstall { version, keep_data } => InstallerCopy {
            slug: "uninstall",
            version_tag: crate::version_label(version),
            title: "Uninstall Exo".into(),
            body: "Removes Exo from this PC. Games stay installed in their stores.".into(),
            status_dot: None,
            field_label: None,
            field_value: None,
            field_action: None,
            field_hint: None,
            progress: None,
            checkbox: Some(("Keep settings and backups".into(), *keep_data)),
            footer_note: None,
            secondary_action: Some("Cancel".into()),
            primary_action: Some(("Uninstall".into(), true)),
            dismissible: true,
        },
    }
}

pub fn proof_states() -> Vec<InstallerState> {
    let dir = r"C:\Users\Alex\AppData\Local\ExoLauncher".to_string();
    vec![
        InstallerState::Welcome {
            version: "0.1.0".into(),
            install_dir: dir.clone(),
            required_bytes: 248 * 1024 * 1024,
            available_bytes: 142 * 1024 * 1024 * 1024,
        },
        InstallerState::NotEnoughSpace {
            install_dir: dir.clone(),
            required_bytes: 248 * 1024 * 1024,
            available_bytes: 84 * 1024 * 1024,
        },
        InstallerState::Downloading {
            version: "0.1.0".into(),
            downloaded_bytes: 104 * 1024 * 1024,
            total_bytes: 248 * 1024 * 1024,
            bytes_per_sec: 18_400_000,
            eta_secs: 8,
        },
        InstallerState::Verifying {
            version: "0.1.0".into(),
            fraction: 0.82,
        },
        InstallerState::Installing {
            version: "0.1.0".into(),
            install_dir: dir.clone(),
            fraction: 0.78,
        },
        InstallerState::Updating {
            from_version: "0.1.0".into(),
            to_version: "0.1.1".into(),
            applied_bytes: 12 * 1024 * 1024,
            total_bytes: 19 * 1024 * 1024,
            fraction: 0.64,
        },
        InstallerState::Repairing {
            version: "0.1.0".into(),
            checked_files: 22,
            total_files: 42,
            fraction: 0.52,
        },
        InstallerState::AlreadyRunning {
            version: "0.1.0".into(),
        },
        InstallerState::Failed {
            title: "You are offline".into(),
            detail: format!(
                "Connect to the internet and try again to download Exo {}.",
                crate::version_label("0.1.0")
            ),
            offline: true,
        },
        InstallerState::Failed {
            title: "Download failed".into(),
            detail: "The update server closed the connection before the package finished.".into(),
            offline: false,
        },
        InstallerState::CancelConfirm {
            stage_label: "Downloading Exo".into(),
        },
        InstallerState::Done {
            version: "0.1.0".into(),
            install_dir: dir,
        },
        InstallerState::Uninstall {
            version: "0.1.0".into(),
            keep_data: true,
        },
    ]
}

pub fn card_height_for(copy: &InstallerCopy) -> f32 {
    let mut y = SHEET_PAD + 36.0 + 44.0;
    y += if copy.body.len() > 54 { 60.0 } else { 42.0 };
    if copy.status_dot.is_some() {
        y += 28.0;
    }
    if copy.field_label.is_some() && copy.field_value.is_some() {
        y += 22.0 + CONTROL_H + SPACE_8;
        if copy.field_hint.is_some() {
            y += 18.0;
        }
    }
    if copy.progress.is_some() {
        y += 52.0 + PROGRESS_H + SPACE_12 + 18.0;
    }
    if copy.checkbox.is_some() {
        y += 36.0;
    }
    y + SPACE_24 + SPACE_16 + CONTROL_H + SHEET_PAD
}

#[cfg(windows)]
mod d2d_impl {
    use super::*;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Direct2D::Common::{
        D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
    };
    use windows::Win32::Graphics::Direct2D::{
        D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_HWND_RENDER_TARGET_PROPERTIES,
        D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
        D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1HwndRenderTarget,
        ID2D1RenderTarget,
    };
    use windows::Win32::Graphics::DirectWrite::{
        DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR,
        DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
        DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
        DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
        DWriteCreateFactory, IDWriteFactory, IDWriteFactory5, IDWriteFontCollection,
        IDWriteFontFileLoader, IDWriteTextFormat,
    };
    use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
        DeleteDC, DeleteObject, SelectObject,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, UnregisterClassW,
        WNDCLASSW, WS_OVERLAPPEDWINDOW,
    };
    use windows::core::{Interface, PCWSTR, w};

    pub struct EmbeddedFontGuard {
        factory: IDWriteFactory5,
        loader: IDWriteFontFileLoader,
        pub collection: IDWriteFontCollection,
    }

    impl Drop for EmbeddedFontGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = self.factory.UnregisterFontFileLoader(&self.loader);
            }
        }
    }

    pub fn load_embedded_font(dwrite: &IDWriteFactory) -> Option<EmbeddedFontGuard> {
        let f5: IDWriteFactory5 = dwrite.cast().ok()?;
        unsafe {
            let mem_loader = f5.CreateInMemoryFontFileLoader().ok()?;
            let loader: IDWriteFontFileLoader = mem_loader.cast().ok()?;
            f5.RegisterFontFileLoader(&loader).ok()?;
            let build = (|| -> windows::core::Result<IDWriteFontCollection> {
                let font_file = mem_loader.CreateInMemoryFontFileReference(
                    dwrite,
                    INSTALLER_FONT_BYTES.as_ptr() as *const core::ffi::c_void,
                    INSTALLER_FONT_BYTES.len() as u32,
                    None,
                )?;
                let builder = f5.CreateFontSetBuilder()?;
                builder.AddFontFile(&font_file)?;
                let font_set = builder.CreateFontSet()?;
                let coll1 = f5.CreateFontCollectionFromFontSet(&font_set)?;
                coll1.cast()
            })();
            match build {
                Ok(collection) => Some(EmbeddedFontGuard {
                    factory: f5,
                    loader,
                    collection,
                }),
                Err(_) => {
                    let _ = f5.UnregisterFontFileLoader(&loader);
                    None
                }
            }
        }
    }

    fn hex(rgb: u32) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: ((rgb >> 16) & 0xff) as f32 / 255.0,
            g: ((rgb >> 8) & 0xff) as f32 / 255.0,
            b: (rgb & 0xff) as f32 / 255.0,
            a: 1.0,
        }
    }

    fn pt(x: f32, y: f32) -> windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
        let mut e = D2D1_ELLIPSE::default();
        e.point.x = x;
        e.point.y = y;
        e
    }

    fn utf16(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }

    fn make_format(
        dwrite: &IDWriteFactory,
        fonts: Option<&IDWriteFontCollection>,
        weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
        size: f32,
        align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
        wrap: bool,
    ) -> Result<IDWriteTextFormat, InstallError> {
        let family: PCWSTR = if fonts.is_some() {
            w!("Exo Launcher Sans")
        } else {
            w!("Segoe UI")
        };
        let fmt = unsafe {
            dwrite.CreateTextFormat(
                family,
                fonts,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-US"),
            )
        }
        .map_err(|e| InstallError::Win32(format!("CreateTextFormat: {e}")))?;
        unsafe {
            let _ = fmt.SetTextAlignment(align);
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
        }
        Ok(fmt)
    }

    pub fn paint_installer(
        rt: &ID2D1RenderTarget,
        dwrite: &IDWriteFactory,
        viewport_w: f32,
        viewport_h: f32,
        state: &InstallerState,
        framed: bool,
    ) -> Result<(), InstallError> {
        let copy = describe_state(state);

        let bg = hex(0x000000);
        let fg = unsafe { rt.CreateSolidColorBrush(&hex(0xffffff), None) }
            .map_err(|e| InstallError::Win32(format!("brush fg: {e}")))?;
        let fg_black = unsafe { rt.CreateSolidColorBrush(&hex(0x000000), None) }
            .map_err(|e| InstallError::Win32(format!("brush black: {e}")))?;
        let fg_secondary = unsafe { rt.CreateSolidColorBrush(&hex(0x8e8e96), None) }
            .map_err(|e| InstallError::Win32(format!("brush secondary: {e}")))?;
        let fg_tertiary = unsafe { rt.CreateSolidColorBrush(&hex(0x7f7f87), None) }
            .map_err(|e| InstallError::Win32(format!("brush tertiary: {e}")))?;
        let hairline = unsafe { rt.CreateSolidColorBrush(&hex(0x161618), None) }
            .map_err(|e| InstallError::Win32(format!("brush hairline: {e}")))?;
        let track = unsafe { rt.CreateSolidColorBrush(&hex(0x2a2a2e), None) }
            .map_err(|e| InstallError::Win32(format!("brush track: {e}")))?;
        let live = unsafe { rt.CreateSolidColorBrush(&hex(0x3ddc84), None) }
            .map_err(|e| InstallError::Win32(format!("brush live: {e}")))?;
        let warn = unsafe { rt.CreateSolidColorBrush(&hex(0xffb224), None) }
            .map_err(|e| InstallError::Win32(format!("brush warn: {e}")))?;
        let alert = unsafe { rt.CreateSolidColorBrush(&hex(0xff4d4f), None) }
            .map_err(|e| InstallError::Win32(format!("brush alert: {e}")))?;

        let embedded = load_embedded_font(dwrite);
        let fonts = embedded.as_ref().map(|g| &g.collection);

        let fmt_title = make_format(
            dwrite,
            fonts,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            32.0,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
        )?;
        let fmt_pct = make_format(
            dwrite,
            fonts,
            DWRITE_FONT_WEIGHT_BOLD,
            36.0,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        )?;
        let fmt_body = make_format(
            dwrite,
            fonts,
            DWRITE_FONT_WEIGHT_REGULAR,
            14.0,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            true,
        )?;
        let fmt_row = make_format(
            dwrite,
            fonts,
            DWRITE_FONT_WEIGHT_MEDIUM,
            14.0,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        )?;
        let fmt_field_val = make_format(
            dwrite,
            fonts,
            DWRITE_FONT_WEIGHT_MEDIUM,
            14.0,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        )?;
        unsafe {
            let _ = fmt_field_val.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        let fmt_control = make_format(
            dwrite,
            fonts,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            14.0,
            DWRITE_TEXT_ALIGNMENT_CENTER,
            false,
        )?;
        unsafe {
            let _ = fmt_control.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        let fmt_control_end = make_format(
            dwrite,
            fonts,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            14.0,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            false,
        )?;
        unsafe {
            let _ = fmt_control_end.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        let fmt_label = make_format(
            dwrite,
            fonts,
            DWRITE_FONT_WEIGHT_MEDIUM,
            13.0,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        )?;
        let fmt_label_end = make_format(
            dwrite,
            fonts,
            DWRITE_FONT_WEIGHT_MEDIUM,
            13.0,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
            false,
        )?;
        let fmt_caption = make_format(
            dwrite,
            fonts,
            DWRITE_FONT_WEIGHT_MEDIUM,
            12.0,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        )?;

        let card_w = WINDOW_W.min(viewport_w);
        let card_h = if framed {
            card_height_for(&copy).min(viewport_h)
        } else {
            WINDOW_H.min(viewport_h)
        };
        let ox = ((viewport_w - card_w) * 0.5).floor();
        let oy = ((viewport_h - card_h) * 0.5).floor();
        let left = ox + SHEET_PAD;
        let right = ox + card_w - SHEET_PAD;
        let content_w = right - left;

        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&bg));

            if framed {
                let sheet_rect = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 0.5,
                        top: oy + 0.5,
                        right: ox + card_w - 0.5,
                        bottom: oy + card_h - 0.5,
                    },
                    radiusX: RADIUS_SHEET,
                    radiusY: RADIUS_SHEET,
                };
                rt.DrawRoundedRectangle(&sheet_rect, &track, 1.0, None);
            }

            let top_y = oy + SHEET_PAD;
            let bar_h = 3.0;
            for (i, bw) in [18.0f32, 13.0, 18.0].into_iter().enumerate() {
                let by = top_y + 2.0 + (i as f32) * 6.0;
                let r = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left,
                        top: by,
                        right: left + bw,
                        bottom: by + bar_h,
                    },
                    radiusX: 1.5,
                    radiusY: 1.5,
                };
                rt.FillRoundedRectangle(&r, &fg);
            }

            let brand_u16 = utf16("Exo");
            rt.DrawText(
                &brand_u16,
                &fmt_row,
                &D2D_RECT_F {
                    left: left + 26.0,
                    top: top_y,
                    right: left + 96.0,
                    bottom: top_y + 22.0,
                },
                &fg,
                Default::default(),
                Default::default(),
            );

            let ver_u16 = utf16(&copy.version_tag);
            rt.DrawText(
                &ver_u16,
                &fmt_caption,
                &D2D_RECT_F {
                    left: left + 62.0,
                    top: top_y + 2.0,
                    right: right - 40.0,
                    bottom: top_y + 22.0,
                },
                &fg_tertiary,
                Default::default(),
                Default::default(),
            );

            if copy.dismissible {
                let cx = right - 6.0;
                let cy = top_y + 10.0;
                let d = 5.0;
                rt.DrawLine(
                    pt(cx - d, cy - d).point,
                    pt(cx + d, cy + d).point,
                    &fg_secondary,
                    1.5,
                    None,
                );
                rt.DrawLine(
                    pt(cx + d, cy - d).point,
                    pt(cx - d, cy + d).point,
                    &fg_secondary,
                    1.5,
                    None,
                );
            }

            let title_y = top_y + 36.0;
            let title_u16 = utf16(&copy.title);
            rt.DrawText(
                &title_u16,
                &fmt_title,
                &D2D_RECT_F {
                    left,
                    top: title_y,
                    right,
                    bottom: title_y + 44.0,
                },
                &fg,
                Default::default(),
                Default::default(),
            );

            let body_y = title_y + 44.0;
            let body_u16 = utf16(&copy.body);
            rt.DrawText(
                &body_u16,
                &fmt_body,
                &D2D_RECT_F {
                    left,
                    top: body_y,
                    right,
                    bottom: body_y + 44.0,
                },
                &fg_secondary,
                Default::default(),
                Default::default(),
            );

            let mut cur_y = body_y + if copy.body.len() > 54 { 60.0 } else { 42.0 };

            if let Some((tone, ref status_text)) = copy.status_dot {
                let dot_brush = match tone {
                    StatusTone::Live => &live,
                    StatusTone::Warn => &warn,
                    StatusTone::Alert => &alert,
                    StatusTone::Neutral => &fg_secondary,
                };
                let text_brush = match tone {
                    StatusTone::Alert => &alert,
                    StatusTone::Warn => &warn,
                    _ => &fg,
                };
                rt.FillEllipse(
                    &D2D1_ELLIPSE {
                        point: pt(left + 4.0, cur_y + 8.5).point,
                        radiusX: 4.0,
                        radiusY: 4.0,
                    },
                    dot_brush,
                );
                let st_u16 = utf16(status_text);
                rt.DrawText(
                    &st_u16,
                    &fmt_label,
                    &D2D_RECT_F {
                        left: left + 16.0,
                        top: cur_y,
                        right,
                        bottom: cur_y + 22.0,
                    },
                    text_brush,
                    Default::default(),
                    Default::default(),
                );
                cur_y += 28.0;
            }

            if let (Some(label), Some(value)) = (&copy.field_label, &copy.field_value) {
                let lbl_u16 = utf16(label);
                rt.DrawText(
                    &lbl_u16,
                    &fmt_label,
                    &D2D_RECT_F {
                        left,
                        top: cur_y,
                        right,
                        bottom: cur_y + 18.0,
                    },
                    &fg_secondary,
                    Default::default(),
                    Default::default(),
                );
                cur_y += 22.0;

                let field_rect = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: left + 0.5,
                        top: cur_y + 0.5,
                        right: right - 0.5,
                        bottom: cur_y + CONTROL_H - 0.5,
                    },
                    radiusX: RADIUS_FIELD,
                    radiusY: RADIUS_FIELD,
                };
                rt.DrawRoundedRectangle(&field_rect, &track, 1.0, None);

                let action_reserve = if copy.field_action.is_some() {
                    76.0
                } else {
                    0.0
                };
                let val_u16 = utf16(value);
                rt.DrawText(
                    &val_u16,
                    &fmt_field_val,
                    &D2D_RECT_F {
                        left: left + SPACE_12,
                        top: cur_y,
                        right: right - SPACE_12 - action_reserve,
                        bottom: cur_y + CONTROL_H,
                    },
                    &fg,
                    Default::default(),
                    Default::default(),
                );

                if let Some(ref action) = copy.field_action {
                    let act_u16 = utf16(action);
                    rt.DrawText(
                        &act_u16,
                        &fmt_control_end,
                        &D2D_RECT_F {
                            left: right - action_reserve,
                            top: cur_y,
                            right: right - SPACE_12,
                            bottom: cur_y + CONTROL_H,
                        },
                        &fg,
                        Default::default(),
                        Default::default(),
                    );
                }

                cur_y += CONTROL_H + SPACE_8;
                if let Some(ref hint) = copy.field_hint {
                    let hint_u16 = utf16(hint);
                    rt.DrawText(
                        &hint_u16,
                        &fmt_caption,
                        &D2D_RECT_F {
                            left,
                            top: cur_y,
                            right,
                            bottom: cur_y + 18.0,
                        },
                        &fg_tertiary,
                        Default::default(),
                        Default::default(),
                    );
                }
            }

            if let Some((frac, ref pct, ref right_meta, ref detail)) = copy.progress {
                let pct_u16 = utf16(pct);
                rt.DrawText(
                    &pct_u16,
                    &fmt_pct,
                    &D2D_RECT_F {
                        left,
                        top: cur_y,
                        right: left + 160.0,
                        bottom: cur_y + 44.0,
                    },
                    &fg,
                    Default::default(),
                    Default::default(),
                );

                let rmeta_u16 = utf16(right_meta);
                rt.DrawText(
                    &rmeta_u16,
                    &fmt_label_end,
                    &D2D_RECT_F {
                        left: left + 160.0,
                        top: cur_y + 16.0,
                        right,
                        bottom: cur_y + 38.0,
                    },
                    &fg_secondary,
                    Default::default(),
                    Default::default(),
                );

                let bar_y = cur_y + 52.0;
                let bar_track = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left,
                        top: bar_y,
                        right,
                        bottom: bar_y + PROGRESS_H,
                    },
                    radiusX: 2.0,
                    radiusY: 2.0,
                };
                rt.FillRoundedRectangle(&bar_track, &track);

                let fill_w =
                    (content_w * frac.clamp(0.0, 1.0)).max(if frac > 0.0 { 4.0 } else { 0.0 });
                if fill_w > 0.0 {
                    let bar_fill = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left,
                            top: bar_y,
                            right: left + fill_w,
                            bottom: bar_y + PROGRESS_H,
                        },
                        radiusX: 2.0,
                        radiusY: 2.0,
                    };
                    rt.FillRoundedRectangle(&bar_fill, &fg);
                }

                let det_u16 = utf16(detail);
                rt.DrawText(
                    &det_u16,
                    &fmt_caption,
                    &D2D_RECT_F {
                        left,
                        top: bar_y + PROGRESS_H + SPACE_12,
                        right,
                        bottom: bar_y + PROGRESS_H + SPACE_12 + 18.0,
                    },
                    &fg_tertiary,
                    Default::default(),
                    Default::default(),
                );
            }

            if let Some((ref label, checked)) = copy.checkbox {
                let sw_w = 40.0;
                let sw_h = 24.0;
                let sw_x = right - sw_w;
                let sw_y = cur_y + 4.0;
                let lbl_u16 = utf16(label);
                rt.DrawText(
                    &lbl_u16,
                    &fmt_row,
                    &D2D_RECT_F {
                        left,
                        top: cur_y + 6.0,
                        right: sw_x - SPACE_16,
                        bottom: cur_y + 30.0,
                    },
                    &fg,
                    Default::default(),
                    Default::default(),
                );
                let sw_rect = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: sw_x,
                        top: sw_y,
                        right: sw_x + sw_w,
                        bottom: sw_y + sw_h,
                    },
                    radiusX: sw_h * 0.5,
                    radiusY: sw_h * 0.5,
                };
                if checked {
                    rt.FillRoundedRectangle(&sw_rect, &fg);
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(sw_x + sw_w - 12.0, sw_y + sw_h * 0.5).point,
                            radiusX: 9.0,
                            radiusY: 9.0,
                        },
                        &fg_black,
                    );
                } else {
                    rt.DrawRoundedRectangle(&sw_rect, &track, 1.5, None);
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: pt(sw_x + 12.0, sw_y + sw_h * 0.5).point,
                            radiusX: 7.0,
                            radiusY: 7.0,
                        },
                        &fg,
                    );
                }
            }

            let footer_y = oy + card_h - SHEET_PAD - CONTROL_H;
            let div_y = footer_y - SPACE_16;
            rt.DrawLine(
                pt(left, div_y).point,
                pt(right, div_y).point,
                &hairline,
                1.0,
                None,
            );

            if let Some(ref note) = copy.footer_note {
                let note_u16 = utf16(note);
                rt.DrawText(
                    &note_u16,
                    &fmt_caption,
                    &D2D_RECT_F {
                        left,
                        top: footer_y + 12.0,
                        right: right - 120.0,
                        bottom: footer_y + CONTROL_H,
                    },
                    &fg_tertiary,
                    Default::default(),
                    Default::default(),
                );
            }

            let mut primary_left = right;
            if let Some((ref label, danger)) = copy.primary_action {
                if danger {
                    let btn_w = ((label.len() as f32) * 8.4 + SPACE_16).max(76.0);
                    primary_left = right - btn_w;
                    let lbl_u16 = utf16(label);
                    rt.DrawText(
                        &lbl_u16,
                        &fmt_control_end,
                        &D2D_RECT_F {
                            left: primary_left,
                            top: footer_y,
                            right,
                            bottom: footer_y + CONTROL_H,
                        },
                        &alert,
                        Default::default(),
                        Default::default(),
                    );
                } else {
                    let btn_w = ((label.len() as f32) * 8.2 + 44.0).clamp(108.0, 232.0);
                    let bx = right - btn_w;
                    primary_left = bx;
                    let pill = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: bx,
                            top: footer_y,
                            right,
                            bottom: footer_y + CONTROL_H,
                        },
                        radiusX: CONTROL_H * 0.5,
                        radiusY: CONTROL_H * 0.5,
                    };
                    rt.FillRoundedRectangle(&pill, &fg);
                    let lbl_u16 = utf16(label);
                    rt.DrawText(
                        &lbl_u16,
                        &fmt_control,
                        &D2D_RECT_F {
                            left: bx,
                            top: footer_y,
                            right,
                            bottom: footer_y + CONTROL_H,
                        },
                        &fg_black,
                        Default::default(),
                        Default::default(),
                    );
                }
            }

            if let Some(ref label) = copy.secondary_action {
                let sec_right = if copy.primary_action.is_some() {
                    primary_left - SPACE_24
                } else {
                    right
                };
                let sec_w = ((label.len() as f32) * 8.2 + SPACE_16).max(64.0);
                let lbl_u16 = utf16(label);
                rt.DrawText(
                    &lbl_u16,
                    &fmt_control_end,
                    &D2D_RECT_F {
                        left: (sec_right - sec_w).max(left),
                        top: footer_y,
                        right: sec_right,
                        bottom: footer_y + CONTROL_H,
                    },
                    &fg,
                    Default::default(),
                    Default::default(),
                );
            }

            rt.EndDraw(None, None)
                .map_err(|e| InstallError::Win32(format!("EndDraw: {e}")))?;
        }
        let _ = SPACE_4;
        Ok(())
    }

    pub fn paint_legacy_before(
        rt: &ID2D1RenderTarget,
        dwrite: &IDWriteFactory,
        viewport_w: f32,
        viewport_h: f32,
    ) -> Result<(), InstallError> {
        let card_w = 520.0f32.min(viewport_w);
        let card_h = 340.0f32.min(viewport_h);
        let ox = ((viewport_w - card_w) * 0.5).floor();
        let oy = ((viewport_h - card_h) * 0.5).floor();

        let text_fmt = make_format(
            dwrite,
            None,
            DWRITE_FONT_WEIGHT_SEMI_BOLD,
            22.0,
            DWRITE_TEXT_ALIGNMENT_LEADING,
            false,
        )?;
        let white = unsafe { rt.CreateSolidColorBrush(&hex(0xffffff), None) }
            .map_err(|e| InstallError::Win32(format!("brush white: {e}")))?;
        let track = unsafe {
            rt.CreateSolidColorBrush(
                &D2D1_COLOR_F {
                    r: 0.14,
                    g: 0.14,
                    b: 0.15,
                    a: 1.0,
                },
                None,
            )
        }
        .map_err(|e| InstallError::Win32(format!("brush track: {e}")))?;
        let title = utf16("Installing Exo Launcher");

        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&hex(0x000000)));
            rt.DrawRectangle(
                &D2D_RECT_F {
                    left: ox + 0.5,
                    top: oy + 0.5,
                    right: ox + card_w - 0.5,
                    bottom: oy + card_h - 0.5,
                },
                &track,
                1.0,
                None,
            );
            rt.DrawText(
                &title,
                &text_fmt,
                &D2D_RECT_F {
                    left: ox + 36.0,
                    top: oy + 44.0,
                    right: ox + 484.0,
                    bottom: oy + 92.0,
                },
                &white,
                Default::default(),
                Default::default(),
            );
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 36.0,
                        top: oy + 150.0,
                        right: ox + 484.0,
                        bottom: oy + 158.0,
                    },
                    radiusX: 4.0,
                    radiusY: 4.0,
                },
                &track,
            );
            rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: ox + 36.0,
                        top: oy + 150.0,
                        right: ox + 320.0,
                        bottom: oy + 158.0,
                    },
                    radiusX: 4.0,
                    radiusY: 4.0,
                },
                &white,
            );
            rt.EndDraw(None, None)
                .map_err(|e| InstallError::Win32(format!("EndDraw: {e}")))?;
        }
        Ok(())
    }

    pub fn render_to_rgba<F>(width: u32, height: u32, paint: F) -> Result<Vec<u8>, InstallError>
    where
        F: FnOnce(&ID2D1RenderTarget, &IDWriteFactory) -> Result<(), InstallError>,
    {
        let factory: ID2D1Factory =
            unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
                .map_err(|e| InstallError::Win32(format!("D2D1CreateFactory: {e}")))?;
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
            .map_err(|e| InstallError::Win32(format!("DWriteCreateFactory: {e}")))?;

        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let dc_rt: ID2D1DCRenderTarget = unsafe { factory.CreateDCRenderTarget(&rt_props) }
            .map_err(|e| InstallError::Win32(format!("CreateDCRenderTarget: {e}")))?;

        let hdc = unsafe { CreateCompatibleDC(None) };
        if hdc.is_invalid() {
            return Err(InstallError::Win32("CreateCompatibleDC failed".into()));
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbmp = unsafe { CreateDIBSection(Some(hdc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }
            .map_err(|e| {
                unsafe {
                    let _ = DeleteDC(hdc);
                }
                InstallError::Win32(format!("CreateDIBSection: {e}"))
            })?;
        let old = unsafe { SelectObject(hdc, hbmp.into()) };

        let rc = RECT {
            left: 0,
            top: 0,
            right: width as i32,
            bottom: height as i32,
        };
        let paint_res = (|| -> Result<Vec<u8>, InstallError> {
            unsafe { dc_rt.BindDC(hdc, &rc) }
                .map_err(|e| InstallError::Win32(format!("BindDC: {e}")))?;
            let rt: ID2D1RenderTarget = dc_rt.into();
            paint(&rt, &dwrite)?;
            let pixel_count = (width as usize) * (height as usize);
            let src = unsafe { std::slice::from_raw_parts(bits as *const u8, pixel_count * 4) };
            let mut rgba = vec![0u8; pixel_count * 4];
            for i in 0..pixel_count {
                let s = i * 4;
                rgba[s] = src[s + 2];
                rgba[s + 1] = src[s + 1];
                rgba[s + 2] = src[s];
                rgba[s + 3] = 255;
            }
            Ok(rgba)
        })();

        unsafe {
            let _ = SelectObject(hdc, old);
            let _ = DeleteObject(hbmp.into());
            let _ = DeleteDC(hdc);
        }
        paint_res
    }

    pub fn bench_first_paint() -> Result<D2dBenchResult, InstallError> {
        unsafe extern "system" fn wnd_proc(
            hwnd: HWND,
            msg: u32,
            wparam: WPARAM,
            lparam: LPARAM,
        ) -> LRESULT {
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }

        let mut freq = 0i64;
        let mut t0 = 0i64;
        unsafe {
            let _ = QueryPerformanceFrequency(&mut freq);
            let _ = QueryPerformanceCounter(&mut t0);
        }

        let hinst = unsafe { GetModuleHandleW(None) }
            .map_err(|e| InstallError::Win32(format!("GetModuleHandleW: {e}")))?;
        let class_name = w!("ExoInstallerD2DBenchClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        unsafe {
            RegisterClassW(&wc);
        }

        let hwnd = unsafe {
            CreateWindowExW(
                Default::default(),
                class_name,
                w!("Install Exo"),
                WS_OVERLAPPEDWINDOW,
                -32000,
                -32000,
                WINDOW_W as i32,
                WINDOW_H as i32,
                None,
                None,
                Some(hinst.into()),
                None,
            )
        }
        .map_err(|e| InstallError::Win32(format!("CreateWindowExW: {e}")))?;

        let mut t_hwnd = 0i64;
        unsafe {
            let _ = QueryPerformanceCounter(&mut t_hwnd);
        }

        let sample = InstallerState::Installing {
            version: "0.1.0".into(),
            install_dir: r"C:\Users\Alex\AppData\Local\ExoLauncher".into(),
            fraction: 0.64,
        };

        let paint_res = (|| -> Result<(), InstallError> {
            let factory: ID2D1Factory =
                unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) }
                    .map_err(|e| InstallError::Win32(format!("D2D1CreateFactory: {e}")))?;
            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                ..Default::default()
            };
            let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd,
                pixelSize: D2D_SIZE_U {
                    width: WINDOW_W as u32,
                    height: WINDOW_H as u32,
                },
                ..Default::default()
            };
            let hwnd_rt: ID2D1HwndRenderTarget =
                unsafe { factory.CreateHwndRenderTarget(&rt_props, &hwnd_props) }
                    .map_err(|e| InstallError::Win32(format!("CreateHwndRenderTarget: {e}")))?;
            let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }
                .map_err(|e| InstallError::Win32(format!("DWriteCreateFactory: {e}")))?;
            let rt: ID2D1RenderTarget = hwnd_rt.into();
            paint_installer(&rt, &dwrite, WINDOW_W, WINDOW_H, &sample, false)
        })();

        let mut t_paint = 0i64;
        unsafe {
            let _ = QueryPerformanceCounter(&mut t_paint);
            let _ = DestroyWindow(hwnd);
            let _ = UnregisterClassW(class_name, Some(hinst.into()));
        }
        paint_res?;

        let to_ms = |a: i64, b: i64| ((b - a) as f64) * 1000.0 / (freq.max(1) as f64);
        Ok(D2dBenchResult {
            hwnd_create_ms: to_ms(t0, t_hwnd),
            first_paint_ms: to_ms(t_hwnd, t_paint),
            total_ms: to_ms(t0, t_paint),
        })
    }
}

pub fn bench_d2d_first_paint() -> Result<D2dBenchResult, InstallError> {
    #[cfg(windows)]
    {
        d2d_impl::bench_first_paint()
    }
    #[cfg(not(windows))]
    {
        Ok(D2dBenchResult {
            hwnd_create_ms: 0.0,
            first_paint_ms: 0.0,
            total_ms: 0.0,
        })
    }
}

pub fn render_state_to_png(
    state: &InstallerState,
    width: u32,
    height: u32,
    out_path: &Path,
) -> Result<(), InstallError> {
    #[cfg(windows)]
    {
        let rgba = d2d_impl::render_to_rgba(width, height, |rt, dwrite| {
            d2d_impl::paint_installer(rt, dwrite, width as f32, height as f32, state, true)
        })?;
        write_rgba_png(out_path, width, height, &rgba)
    }
    #[cfg(not(windows))]
    {
        let _ = (state, width, height, out_path);
        Ok(())
    }
}

pub fn render_legacy_before_to_png(
    width: u32,
    height: u32,
    out_path: &Path,
) -> Result<(), InstallError> {
    #[cfg(windows)]
    {
        let rgba = d2d_impl::render_to_rgba(width, height, |rt, dwrite| {
            d2d_impl::paint_legacy_before(rt, dwrite, width as f32, height as f32)
        })?;
        write_rgba_png(out_path, width, height, &rgba)
    }
    #[cfg(not(windows))]
    {
        let _ = (width, height, out_path);
        Ok(())
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn adler32(bytes: &[u8]) -> u32 {
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in bytes {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    (s2 << 16) | s1
}

fn push_chunk(out: &mut Vec<u8>, tag: &[u8; 4], payload: &[u8]) {
    out.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(payload);
    let crc = crc32(&out[start..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

pub fn write_rgba_png(
    path: &Path,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), InstallError> {
    let row_bytes = (width as usize) * 4;
    if rgba.len() != row_bytes * (height as usize) {
        return Err(InstallError::InvalidArg("rgba buffer size mismatch".into()));
    }
    let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for y in 0..height as usize {
        raw.push(0);
        let start = y * row_bytes;
        raw.extend_from_slice(&rgba[start..start + row_bytes]);
    }
    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut pos = 0;
    while pos < raw.len() {
        let end = (pos + 65535).min(raw.len());
        let is_final = end == raw.len();
        let len = (end - pos) as u16;
        zlib.push(if is_final { 1 } else { 0 });
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..end]);
        pos = end;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8);
    ihdr.push(6);
    ihdr.push(0);
    ihdr.push(0);
    ihdr.push(0);
    push_chunk(&mut png, b"IHDR", &ihdr);
    push_chunk(&mut png, b"IDAT", &zlib);
    push_chunk(&mut png, b"IEND", &[]);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, png)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn every_installer_state_uses_expected_copy_and_actions() {
        let states = proof_states();
        assert_eq!(states.len(), 13);
        let slugs: Vec<&str> = states.iter().map(|s| describe_state(s).slug).collect();
        for expected in [
            "welcome",
            "not-enough-space",
            "downloading",
            "verifying",
            "installing",
            "updating",
            "repairing",
            "already-running",
            "offline",
            "failed",
            "cancel",
            "done",
            "uninstall",
        ] {
            assert!(slugs.contains(&expected), "missing state {expected}");
        }

        let done = describe_state(&InstallerState::Done {
            version: "0.1.0".into(),
            install_dir: r"C:\Users\Alex\AppData\Local\ExoLauncher".into(),
        });
        assert_eq!(done.version_tag, "Beta 0.1.0");
        assert_eq!(
            done.primary_action.as_ref().map(|(l, _)| l.as_str()),
            Some("Open Exo")
        );

        let uninstall = describe_state(&InstallerState::Uninstall {
            version: "0.1.0".into(),
            keep_data: true,
        });
        assert_eq!(uninstall.version_tag, "Beta 0.1.0");
        assert_eq!(uninstall.title, "Uninstall Exo");
        assert_eq!(
            uninstall.primary_action.as_ref().map(|(l, _)| l.as_str()),
            Some("Uninstall")
        );

        let updating = describe_state(&InstallerState::Updating {
            from_version: "4.1.0".into(),
            to_version: "0.1.0".into(),
            applied_bytes: 12 * 1024 * 1024,
            total_bytes: 19 * 1024 * 1024,
            fraction: 0.64,
        });
        assert_eq!(updating.version_tag, "4.1.0 \u{2192} Beta 0.1.0");
        assert_eq!(
            updating.progress.as_ref().map(|(_, _, l, _)| l.as_str()),
            Some("Exo Beta 0.1.0")
        );

        let dl = describe_state(&InstallerState::Downloading {
            version: "0.1.0".into(),
            downloaded_bytes: 104 * 1024 * 1024,
            total_bytes: 248 * 1024 * 1024,
            bytes_per_sec: 18_400_000,
            eta_secs: 8,
        });
        assert_eq!(dl.version_tag, "Beta 0.1.0");
        let (frac, pct, speed, detail) = dl.progress.expect("downloading progress");
        assert!(frac > 0.40 && frac < 0.44);
        assert_eq!(pct, "42%");
        assert!(speed.contains("MB/s"));
        assert!(detail.contains("104 MB of 248 MB"));
    }

    #[test]
    fn installer_proof_renderer_writes_valid_png_without_installing() {
        let tmp = std::env::temp_dir().join(format!(
            "exo-installer-proof-unit-{}.png",
            std::process::id()
        ));
        let welcome = proof_states().into_iter().next().unwrap();
        render_state_to_png(&welcome, 640, 480, &tmp).expect("render welcome");
        let bytes = std::fs::read(&tmp).expect("read png");
        let _ = std::fs::remove_file(&tmp);
        assert!(bytes.starts_with(&[137, 80, 78, 71, 13, 10, 26, 10]));
        assert!(bytes.len() > 256);
    }

    #[test]
    fn embedded_installer_font_is_compact_loads_in_dwrite_and_welcome_card_is_tight() {
        assert!(
            INSTALLER_FONT_BYTES.len() <= 100 * 1024,
            "installer font subset must fit within 100 KB, got {} bytes",
            INSTALLER_FONT_BYTES.len()
        );
        let welcome = describe_state(&proof_states()[0]);
        let welcome_h = card_height_for(&welcome);
        assert!(
            (320.0..370.0).contains(&welcome_h),
            "welcome card height should be tightened without a dead band, got {welcome_h}"
        );
        #[cfg(windows)]
        {
            use windows::Win32::Graphics::DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory,
            };
            use windows::core::w;
            let dwrite: IDWriteFactory =
                unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED) }.expect("dwrite");
            let guard = d2d_impl::load_embedded_font(&dwrite)
                .expect("embedded Exo Launcher Sans subset must load in DirectWrite");
            let mut idx = 0u32;
            let mut exists = windows::core::BOOL::from(false);
            unsafe {
                guard
                    .collection
                    .FindFamilyName(w!("Exo Launcher Sans"), &mut idx, &mut exists)
                    .expect("FindFamilyName");
            }
            assert!(
                exists.as_bool(),
                "Exo Launcher Sans family must be present in embedded font collection"
            );
        }
    }

    #[test]
    #[ignore = "writes installer proof PNGs to EXO_PROOF_DIR"]
    fn render_v7_installer_proofs() {
        let base = std::env::var_os("EXO_PROOF_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("exo-v7-installer-proof"));
        let before_dir = base.join("before");
        let after_dir = base.join("after");
        let sizes = [(1280u32, 720u32), (1920, 1080), (2560, 1440), (3440, 1440)];
        for (w, h) in sizes {
            render_legacy_before_to_png(
                w,
                h,
                &before_dir.join(format!("installer-before-{w}x{h}.png")),
            )
            .expect("render legacy installer");
        }
        for state in proof_states() {
            let slug = describe_state(&state).slug;
            for (w, h) in sizes {
                render_state_to_png(
                    &state,
                    w,
                    h,
                    &after_dir.join(format!("installer-{slug}-{w}x{h}.png")),
                )
                .expect("render installer state");
            }
        }
    }
}
