use crate::swap::{InstallRoot, install_path_identity};
use std::collections::HashMap;
use std::ffi::c_void;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{CloseHandle, HANDLE, LocalFree, UNICODE_STRING, WAIT_TIMEOUT};
use windows::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows::Win32::UI::Shell::CommandLineToArgvW;
use windows::core::{PCWSTR, PWSTR};

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn install_lock_protocol_name(pid: u32) -> String {
    format!(r"Local\ExoLauncher.InstallLockProtocol.{pid}")
}

pub fn advertise_install_lock_protocol() -> Option<impl Drop> {
    let name: Vec<_> = install_lock_protocol_name(std::process::id())
        .encode_utf16()
        .chain([0])
        .collect();
    unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
        .ok()
        .map(Handle)
}

fn any_process(
    exclude_children: bool,
    mut matches_name: impl FnMut(u32, &str) -> bool,
    mut matches_process: impl FnMut(HANDLE, &Path) -> bool,
) -> bool {
    let Ok(snapshot) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return false;
    };
    let snapshot = Handle(snapshot);
    let mut row = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let my_pid = std::process::id();
    let mut my_session = 0;
    let _ = unsafe { ProcessIdToSessionId(my_pid, &mut my_session) };
    let mut rows = Vec::new();
    let mut row_result = unsafe { Process32FirstW(snapshot.0, &mut row) };
    while row_result.is_ok() {
        rows.push(row);
        row_result = unsafe { Process32NextW(snapshot.0, &mut row) };
    }
    let parents: HashMap<_, _> = if exclude_children {
        rows.iter()
            .map(|row| (row.th32ProcessID, row.th32ParentProcessID))
            .collect()
    } else {
        HashMap::new()
    };
    for row in rows {
        let pid = row.th32ProcessID;
        let mut ancestor = pid;
        for _ in 0..parents.len() {
            let Some(parent) = parents.get(&ancestor) else {
                break;
            };
            if *parent == my_pid {
                ancestor = my_pid;
                break;
            }
            if *parent == ancestor {
                break;
            }
            ancestor = *parent;
        }
        if ancestor == my_pid || pid == my_pid {
            continue;
        }
        let name = String::from_utf16_lossy(
            &row.szExeFile[..row
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(row.szExeFile.len())],
        );
        let mut session = 0;
        if matches_name(pid, &name.to_ascii_lowercase())
            && unsafe { ProcessIdToSessionId(pid, &mut session) }.is_ok()
            && session == my_session
            && let Ok(process) = unsafe {
                OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                    false,
                    pid,
                )
            }
        {
            let process = Handle(process);
            let mut buffer = [0u16; 1024];
            let mut len = buffer.len() as u32;
            if unsafe {
                QueryFullProcessImageNameW(
                    process.0,
                    PROCESS_NAME_WIN32,
                    PWSTR(buffer.as_mut_ptr()),
                    &mut len,
                )
            }
            .is_ok()
                && matches_process(
                    process.0,
                    &PathBuf::from(std::ffi::OsString::from_wide(&buffer[..len as usize])),
                )
                && unsafe { WaitForSingleObject(process.0, 0) } == WAIT_TIMEOUT
            {
                return true;
            }
        }
    }
    false
}

pub(crate) fn host_running(executable: &Path) -> bool {
    host_pid_running(executable, None)
}

pub(crate) fn host_pid_running(executable: &Path, pid: Option<u32>) -> bool {
    let installed = install_path_identity(executable);
    any_process(
        false,
        |candidate, name| pid.is_none_or(|pid| pid == candidate) && name == "exolauncher.exe",
        |_, image| install_path_identity(image) == installed,
    )
}

fn native_helper_name(name: &str) -> bool {
    name == "exo-installer.exe" || (name.starts_with("exo-installer-") && name.ends_with(".exe"))
}

pub(crate) fn legacy_writer_active(root: &InstallRoot, existing: bool) -> bool {
    let identity = install_path_identity(&root.base_dir);
    let app = install_path_identity(&root.app_dir());
    any_process(
        true,
        |pid, name| {
            (name.ends_with(".exe") || name.ends_with(".tmp"))
                && !(native_helper_name(name)
                    && crate::swap::mutex_exists(&install_lock_protocol_name(pid)))
        },
        |process, image| {
            let name = image
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            let script = matches!(name.as_str(), "powershell.exe" | "pwsh.exe");
            let native = native_helper_name(&name);
            let uninstaller = matches!(name.as_str(), "uninstall.exe" | "au_.exe" | "un_a.exe")
                || (name.ends_with(".exe")
                    && image.ancestors().skip(1).any(|dir| {
                        let name = dir
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_ascii_lowercase();
                        name.starts_with("~nsu") && name.ends_with(".tmp")
                    }));
            let setup = name.starts_with("exolauncher-setup") || name.starts_with("exosetup");
            if !script
                && !native
                && !uninstaller
                && !setup
                && !existing
                && !name.ends_with(".tmp")
                && !image
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|dir| dir.to_string_lossy().to_ascii_lowercase().ends_with(".tmp"))
                && !matches!(
                    name.as_str(),
                    "setup.exe" | "engine.exe" | "uninstall-engine.exe"
                )
            {
                return false;
            }
            if !script && !native && !uninstaller {
                if setup {
                    if setup_protocol_owned(image) {
                        return false;
                    }
                } else if !legacy_setup_image(image) {
                    return false;
                }
            }
            let args = command_line(process);
            if script {
                let is_writer = args.windows(2).any(|pair| {
                    pair[0].eq_ignore_ascii_case("-File")
                        && Path::new(&pair[1]).file_name().is_some_and(|name| {
                            name.eq_ignore_ascii_case("Apply-ExoDelta.ps1")
                                || (name.eq_ignore_ascii_case("Complete-ExoUpdate.ps1")
                                    && !args
                                        .iter()
                                        .any(|arg| arg.eq_ignore_ascii_case("-PromotionId")))
                        })
                });
                return is_writer
                    && args.windows(2).any(|pair| {
                        pair[0].eq_ignore_ascii_case("-InstallRoot")
                            && install_path_identity(Path::new(&pair[1])) == identity
                    });
            }
            if native
                && let Some(pair) = args.windows(2).find(|pair| {
                    matches!(
                        pair[0].as_str(),
                        "--swap-staged" | "--clean" | "--install-root" | "--root"
                    )
                })
            {
                return install_path_identity(Path::new(&pair[1])) == identity;
            }
            if let Some(path) = args.iter().find_map(|arg| {
                arg.get(..6)
                    .filter(|p| p.eq_ignore_ascii_case("/ROOT="))
                    .map(|_| &arg[6..])
            }) {
                return install_path_identity(Path::new(path)) == identity;
            }
            if let Some(index) = args.iter().position(|arg| arg.starts_with("_?=")) {
                let path = args[index..].join(" ");
                return install_path_identity(Path::new(&path[3..])) == app;
            }
            // Shipped setup, including the temporary uninstall copy, otherwise targets the default root.
            true
        },
    )
}

fn setup_protocol_owned(image: &Path) -> bool {
    setup_image_info(image).is_some_and(|(_, _, owned)| owned)
}

fn legacy_setup_image(image: &Path) -> bool {
    setup_image_info(image).is_some_and(|(version, original, owned)| {
        version == 0x0004_0002
            && !owned
            && matches!(original.as_str(), "ExoSetup.exe" | "ExoLauncher-Setup.exe")
    })
}

fn setup_image_info(image: &Path) -> Option<(u32, String, bool)> {
    let path: Vec<_> = image.as_os_str().encode_wide().chain([0]).collect();
    let path = PCWSTR(path.as_ptr());
    let len = unsafe { GetFileVersionInfoSizeW(path, None) };
    if len == 0 {
        return None;
    }
    let mut info = vec![0u32; (len as usize).div_ceil(4)];
    if unsafe { GetFileVersionInfoW(path, None, len, info.as_mut_ptr().cast()) }.is_err() {
        return None;
    }
    let mut value = std::ptr::null_mut();
    let mut len = 0;
    if !unsafe {
        VerQueryValueW(
            info.as_ptr().cast(),
            windows::core::w!(r"\"),
            &mut value,
            &mut len,
        )
    }
    .as_bool()
        || len < std::mem::size_of::<VS_FIXEDFILEINFO>() as u32
    {
        return None;
    }
    let version = unsafe { value.cast::<VS_FIXEDFILEINFO>().read_unaligned() }.dwProductVersionMS;
    let get = |key| {
        let mut value = std::ptr::null_mut();
        let mut len = 0;
        if unsafe { VerQueryValueW(info.as_ptr().cast(), key, &mut value, &mut len) }.as_bool()
            && len > 0
        {
            String::from_utf16_lossy(unsafe {
                std::slice::from_raw_parts(value.cast::<u16>(), len as usize - 1)
            })
        } else {
            String::new()
        }
    };
    let original = get(windows::core::w!(
        r"\StringFileInfo\040904b0\OriginalFilename"
    ));
    let owned = get(windows::core::w!(
        r"\StringFileInfo\040904b0\InstallLockProtocol"
    )) == "owned";
    Some((version, original, owned))
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationProcess(
        process: HANDLE,
        class: u32,
        buffer: *mut c_void,
        len: u32,
        required: *mut u32,
    ) -> i32;
}

fn command_line(process: HANDLE) -> Vec<String> {
    const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
    let mut bytes = 0;
    unsafe {
        NtQueryInformationProcess(
            process,
            PROCESS_COMMAND_LINE_INFORMATION,
            std::ptr::null_mut(),
            0,
            &mut bytes,
        );
    }
    if bytes < std::mem::size_of::<UNICODE_STRING>() as u32 || bytes > 128 * 1024 {
        return Vec::new();
    }
    let mut buffer = vec![0usize; (bytes as usize).div_ceil(std::mem::size_of::<usize>())];
    if unsafe {
        NtQueryInformationProcess(
            process,
            PROCESS_COMMAND_LINE_INFORMATION,
            buffer.as_mut_ptr().cast(),
            bytes,
            &mut bytes,
        )
    } < 0
    {
        return Vec::new();
    }
    let text = unsafe { &*buffer.as_ptr().cast::<UNICODE_STRING>() };
    if text.Buffer.is_null() || text.Length == 0 {
        return Vec::new();
    }
    let text: Vec<_> =
        unsafe { std::slice::from_raw_parts(text.Buffer.0, usize::from(text.Length) / 2) }
            .iter()
            .copied()
            .chain([0])
            .collect();
    let mut count = 0;
    let argv = unsafe { CommandLineToArgvW(PCWSTR(text.as_ptr()), &mut count) };
    if argv.is_null() {
        return Vec::new();
    }
    let args = unsafe { std::slice::from_raw_parts(argv, count as usize) }
        .iter()
        .filter_map(|arg| unsafe { arg.to_string().ok() })
        .collect();
    let _ = unsafe { LocalFree(Some(windows::Win32::Foundation::HLOCAL(argv.cast()))) };
    args
}
