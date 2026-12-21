use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::SystemTime;

static TEMP_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn unique_temp_path(target: &Path) -> PathBuf {
    let seq = TEMP_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
    target.with_extension(format!("tmp.{}.{seq}", std::process::id()))
}

const ALLOWED_EXACT_IMAGE_HOSTS: &[&str] = &[
    "steamcdn-a.akamaihd.net",
    "store.steampowered.com",
    "i.imgur.com",
    "images.gog.com",
    "store-images.s-microsoft.com",
    "images-eds-ssl.xboxlive.com",
    "img.openmouse.app",
    // Avatars of the people in a Discord call and of message senders, for the top bar.
    "cdn.discordapp.com",
    // The Apple Weather mark Apple asks to show beside its forecasts.
    "weatherkit.apple.com",
];

const ALLOWED_SUFFIX_IMAGE_HOSTS: &[&str] = &[
    "steamstatic.com",
    "epicgames.com",
    "unrealengine.com",
    "gog-statics.com",
    "ytimg.com",
    "mzstatic.com",
    "scdn.co",
    "spotifycdn.com",
    "googleusercontent.com",
];

pub fn is_allowed_image_content_type(content_type: Option<&str>) -> bool {
    let Some(raw) = content_type else {
        return true;
    };
    let media_type = raw
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if media_type.is_empty() {
        return true;
    }
    media_type.starts_with("image/")
}

pub fn looks_like_image_bytes(bytes: &[u8]) -> bool {
    if bytes.len() < 4 {
        return false;
    }
    if bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        return true;
    }
    if bytes.len() >= 6 && (&bytes[..6] == b"GIF87a" || &bytes[..6] == b"GIF89a") {
        return true;
    }
    if bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return true;
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return true;
    }
    if bytes[0] == b'B' && bytes[1] == b'M' {
        return true;
    }
    if bytes[0] == 0 && bytes[1] == 0 && (bytes[2] == 1 || bytes[2] == 2) && bytes[3] == 0 {
        return true;
    }
    let head_len = bytes.len().min(512);
    if let Ok(head) = std::str::from_utf8(&bytes[..head_len]) {
        let trimmed = head.trim_start();
        if trimmed.starts_with("<svg") || (trimmed.starts_with("<?xml") && trimmed.contains("<svg"))
        {
            return true;
        }
    }
    false
}

const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_CACHE_BYTES: u64 = 150 * 1024 * 1024;
const TARGET_CACHE_BYTES: u64 = 120 * 1024 * 1024;
const MAX_CACHE_FILES: usize = 1500;
const TARGET_CACHE_FILES: usize = 1200;
const PRUNE_EVERY_WRITES: usize = 32;

static CACHE_WRITES: AtomicUsize = AtomicUsize::new(0);

fn allowed_https_parts(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let (authority, path) = rest.find('/').map_or((rest, "/"), |idx| rest.split_at(idx));
    if authority.is_empty() || authority.contains(['@', ':']) {
        return None;
    }
    let host = authority.as_bytes();
    let allowed = ALLOWED_EXACT_IMAGE_HOSTS
        .iter()
        .any(|h| authority.eq_ignore_ascii_case(h))
        || ALLOWED_SUFFIX_IMAGE_HOSTS.iter().any(|suffix| {
            let Some(start) = host.len().checked_sub(suffix.len()) else {
                return false;
            };
            (start == 0 || host[start - 1] == b'.')
                && host[start..].eq_ignore_ascii_case(suffix.as_bytes())
        });
    allowed.then_some((authority, path))
}

pub fn is_allowed_https(url: &str) -> bool {
    allowed_https_parts(url).is_some()
}

pub fn is_discord_avatar(url: &str) -> bool {
    url.starts_with("https://cdn.discordapp.com/")
}

pub fn parse_allowed_https(url: &str) -> Option<(String, String)> {
    let (host, path) = allowed_https_parts(url)?;
    Some((host.to_ascii_lowercase(), path.to_owned()))
}

pub fn resolve_redirect_target(
    current_host: &str,
    current_path: &str,
    location: &str,
) -> Option<(String, String)> {
    let loc = location.trim();
    if loc.is_empty() {
        return None;
    }
    if loc.starts_with("https://") || loc.starts_with("//") {
        let target = if loc.starts_with("//") {
            parse_allowed_https(&format!("https:{loc}"))?
        } else {
            parse_allowed_https(loc)?
        };
        if current_host.eq_ignore_ascii_case("cdn.discordapp.com")
            && target.0 != "cdn.discordapp.com"
        {
            return None;
        }
        return Some(target);
    }
    if loc.contains("://") || loc.starts_with("http:") {
        return None;
    }
    let next_path = if loc.starts_with('/') {
        loc.to_string()
    } else {
        let base = current_path.split('?').next().unwrap_or("/");
        let dir = match base.rfind('/') {
            Some(i) => &base[..=i],
            None => "/",
        };
        format!("{dir}{loc}")
    };
    parse_allowed_https(&format!("https://{current_host}{next_path}"))
}

pub fn clear_cache_dir(dir: &Path) -> usize {
    let Ok(read_dir) = std::fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_file() && std::fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn canonical_cache_key_cow(url: &str) -> std::borrow::Cow<'_, str> {
    let trimmed = url.trim();
    let Some((base, query)) = trimmed.split_once('?') else {
        return std::borrow::Cow::Borrowed(trimmed);
    };
    let mut kept: Vec<&str> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .filter(|pair| {
            let key = pair.split('=').next().unwrap_or("");
            !key.eq_ignore_ascii_case("ex")
                && !key.eq_ignore_ascii_case("is")
                && !key.eq_ignore_ascii_case("hm")
        })
        .collect();
    if kept.is_empty() {
        return std::borrow::Cow::Borrowed(base);
    }
    kept.sort_unstable();
    std::borrow::Cow::Owned(format!("{base}?{}", kept.join("&")))
}

pub fn canonical_cache_key(url: &str) -> String {
    canonical_cache_key_cow(url).into_owned()
}

pub fn cache_path_for(cache_dir: &Path, url: &str) -> PathBuf {
    let key = canonical_cache_key(url);
    let h1 = fnv64(key.as_bytes(), 0xcbf29ce484222325);
    let h2 = fnv64(key.as_bytes(), 0x84222325cbf29ce4 ^ (key.len() as u64));
    let ext = key
        .split('?')
        .next()
        .and_then(|s| s.rsplit('.').next())
        .map(|s| s.to_ascii_lowercase())
        .filter(|e| matches!(e.as_str(), "jpg" | "jpeg" | "png" | "webp" | "gif"))
        .unwrap_or_else(|| "img".into());
    cache_dir.join(format!("{h1:016x}{h2:016x}.{ext}"))
}

fn fnv64(bytes: &[u8], seed: u64) -> u64 {
    let mut h = seed;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub fn default_cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(base)
            .join("ExoLauncher")
            .join("cache")
            .join("rune-art"),
    )
}

pub fn prune_cache_dir(
    cache_dir: &Path,
    max_bytes: u64,
    target_bytes: u64,
    max_files: usize,
    target_files: usize,
) -> usize {
    let Ok(read_dir) = std::fs::read_dir(cache_dir) else {
        return 0;
    };
    let mut entries: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;
    for entry in read_dir.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        if path.extension().and_then(|e| e.to_str()) == Some("tmp") {
            continue;
        }
        let len = meta.len();
        let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total_bytes = total_bytes.saturating_add(len);
        entries.push((path, len, modified));
    }
    if total_bytes <= max_bytes && entries.len() <= max_files {
        return 0;
    }
    entries.sort_by_key(|(_, _, modified)| *modified);
    let mut remaining = entries.len();
    let mut removed = 0;
    for (path, len, _) in entries {
        if total_bytes <= target_bytes && remaining <= target_files {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total_bytes = total_bytes.saturating_sub(len);
            remaining = remaining.saturating_sub(1);
            removed += 1;
        }
    }
    removed
}

pub fn cached_file_is_valid_image(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut head = [0u8; 512];
    let Ok(n) = f.read(&mut head) else {
        return false;
    };
    n > 0 && looks_like_image_bytes(&head[..n])
}

#[cfg(windows)]
pub fn fetch_cached_image(url: &str, cache_dir: &Path) -> Option<PathBuf> {
    let (host, path) = parse_allowed_https(url)?;
    let target = cache_path_for(cache_dir, url);
    if target.is_file() {
        if cached_file_is_valid_image(&target) {
            return Some(target);
        }
        let _ = std::fs::remove_file(&target);
    }
    let bytes = winhttp_get(&host, &path)?;
    if bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES || !looks_like_image_bytes(&bytes) {
        return None;
    }
    std::fs::create_dir_all(cache_dir).ok()?;
    let tmp = unique_temp_path(&target);
    std::fs::write(&tmp, &bytes).ok()?;
    if std::fs::rename(&tmp, &target).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return if target.is_file() && cached_file_is_valid_image(&target) {
            Some(target)
        } else {
            None
        };
    }
    let writes = CACHE_WRITES.fetch_add(1, Ordering::Relaxed) + 1;
    if writes.is_multiple_of(PRUNE_EVERY_WRITES) {
        prune_cache_dir(
            cache_dir,
            MAX_CACHE_BYTES,
            TARGET_CACHE_BYTES,
            MAX_CACHE_FILES,
            TARGET_CACHE_FILES,
        );
    }
    Some(target)
}

#[cfg(not(windows))]
pub fn fetch_cached_image(_url: &str, _cache_dir: &Path) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
struct SharedSession(*mut std::ffi::c_void);

#[cfg(windows)]
unsafe impl Send for SharedSession {}

#[cfg(windows)]
unsafe impl Sync for SharedSession {}

#[cfg(windows)]
fn shared_winhttp_session() -> Option<*mut std::ffi::c_void> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    use std::sync::OnceLock;
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_DECOMPRESSION_FLAG_DEFLATE,
        WINHTTP_DECOMPRESSION_FLAG_GZIP, WINHTTP_OPTION_DECOMPRESSION,
        WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_NEVER, WINHTTP_PROTOCOL_FLAG_HTTP2, WinHttpOpen,
        WinHttpSetOption, WinHttpSetTimeouts,
    };

    static SESSION: OnceLock<Option<SharedSession>> = OnceLock::new();
    let entry = SESSION.get_or_init(|| {
        let agent: Vec<u16> = OsStr::new("ExoLauncher-Rune/1.0")
            .encode_wide()
            .chain(Some(0))
            .collect();
        let raw = unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            )
        };
        if raw.is_null() {
            return None;
        }
        unsafe {
            WinHttpSetTimeouts(raw, 4000, 4000, 4000, 8000);
            let policy = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
            WinHttpSetOption(
                raw,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&policy as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let proto = WINHTTP_PROTOCOL_FLAG_HTTP2;
            WinHttpSetOption(
                raw,
                WINHTTP_OPTION_ENABLE_HTTP_PROTOCOL,
                (&proto as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
            let decomp = WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
            WinHttpSetOption(
                raw,
                WINHTTP_OPTION_DECOMPRESSION,
                (&decomp as *const u32).cast(),
                std::mem::size_of::<u32>() as u32,
            );
        }
        Some(SharedSession(raw))
    });
    entry.as_ref().map(|s| s.0)
}

#[cfg(windows)]
fn winhttp_get(host: &str, path: &str) -> Option<Vec<u8>> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::null;
    use windows_sys::Win32::Networking::WinHttp::{
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_TYPE, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest,
    };

    const MAX_REDIRECTS: usize = 3;

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    struct Handle(*mut std::ffi::c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    let session = shared_winhttp_session()?;
    let get_w = to_wide("GET");
    let mut cur_host = host.to_string();
    let mut cur_path = path.to_string();

    for hop in 0..=MAX_REDIRECTS {
        let host_w = to_wide(&cur_host);
        let conn = Handle(unsafe { WinHttpConnect(session, host_w.as_ptr(), 443, 0) });
        if conn.0.is_null() {
            return None;
        }

        let path_w = to_wide(&cur_path);
        let req = Handle(unsafe {
            WinHttpOpenRequest(
                conn.0,
                get_w.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            )
        });
        if req.0.is_null() {
            return None;
        }

        let sent = unsafe { WinHttpSendRequest(req.0, null(), 0, std::ptr::null(), 0, 0, 0) };
        if sent == 0 {
            return None;
        }
        if unsafe { WinHttpReceiveResponse(req.0, std::ptr::null_mut()) } == 0 {
            return None;
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        let queried = unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status as *mut u32).cast(),
                &mut status_len,
                std::ptr::null_mut(),
            )
        };
        if queried == 0 {
            return None;
        }
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            if hop == MAX_REDIRECTS {
                return None;
            }
            let mut loc_bytes: u32 = 0;
            unsafe {
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    std::ptr::null_mut(),
                    &mut loc_bytes,
                    std::ptr::null_mut(),
                );
            }
            if loc_bytes == 0 || loc_bytes > 8192 {
                return None;
            }
            let mut buf = vec![0u16; (loc_bytes as usize).div_ceil(2)];
            let ok = unsafe {
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_LOCATION,
                    null(),
                    buf.as_mut_ptr().cast(),
                    &mut loc_bytes,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                return None;
            }
            let len = (loc_bytes as usize) / 2;
            let location = String::from_utf16_lossy(&buf[..len.min(buf.len())]);
            let (next_host, next_path) =
                resolve_redirect_target(&cur_host, &cur_path, location.trim_end_matches('\0'))?;
            cur_host = next_host;
            cur_path = next_path;
            continue;
        }
        if status != 200 {
            return None;
        }

        let mut ct_bytes: u32 = 0;
        unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_CONTENT_TYPE,
                null(),
                std::ptr::null_mut(),
                &mut ct_bytes,
                std::ptr::null_mut(),
            );
        }
        if ct_bytes > 0 && ct_bytes <= 512 {
            let mut ct_buf = vec![0u16; (ct_bytes as usize).div_ceil(2)];
            let ok = unsafe {
                WinHttpQueryHeaders(
                    req.0,
                    WINHTTP_QUERY_CONTENT_TYPE,
                    null(),
                    ct_buf.as_mut_ptr().cast(),
                    &mut ct_bytes,
                    std::ptr::null_mut(),
                )
            };
            if ok != 0 {
                let len = (ct_bytes as usize) / 2;
                let ct = String::from_utf16_lossy(&ct_buf[..len.min(ct_buf.len())]);
                if !is_allowed_image_content_type(Some(ct.trim_end_matches('\0'))) {
                    return None;
                }
            }
        }

        let mut out = Vec::new();
        loop {
            let mut avail: u32 = 0;
            if unsafe { WinHttpQueryDataAvailable(req.0, &mut avail) } == 0 {
                return None;
            }
            if avail == 0 {
                break;
            }
            let chunk_len = (avail as usize).min(64 * 1024);
            if out.len() + chunk_len > MAX_IMAGE_BYTES {
                return None;
            }
            let start = out.len();
            out.resize(start + chunk_len, 0);
            let mut read: u32 = 0;
            if unsafe {
                WinHttpReadData(
                    req.0,
                    out[start..].as_mut_ptr().cast(),
                    chunk_len as u32,
                    &mut read,
                )
            } == 0
            {
                return None;
            }
            out.truncate(start + read as usize);
            if read == 0 {
                break;
            }
        }
        return Some(out);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowlist_accepts_steam_cdn_and_rejects_local_or_arbitrary_hosts() {
        assert!(parse_allowed_https("https://shared.fastly.steamstatic.com/store_item_assets/steam/apps/1091500/header.jpg").is_some());
        assert!(
            parse_allowed_https("https://steamcdn-a.akamaihd.net/steam/apps/1/header.jpg")
                .is_some()
        );
        assert!(parse_allowed_https("https://i.imgur.com/abc.gif").is_some());
        assert!(parse_allowed_https("http://shared.fastly.steamstatic.com/a.jpg").is_none());
        assert!(parse_allowed_https("https://127.0.0.1/secret.png").is_none());
        assert!(parse_allowed_https("https://evil.example/a.png").is_none());
        assert!(parse_allowed_https("https://evil.akamaihd.net/a.png").is_none());
        assert!(parse_allowed_https("https://gfycat.com/a.gif").is_none());
        assert!(parse_allowed_https("https://cdn.steamgriddb.com/a.png").is_none());
        assert!(parse_allowed_https("https://images.igdb.com/a.png").is_none());
        assert!(parse_allowed_https("https://i.redd.it/a.png").is_none());
        assert!(parse_allowed_https("https://klipy.co/a.gif").is_none());
        assert!(parse_allowed_https("https://evil.discordapp.com/a.png").is_none());
        assert!(
            parse_allowed_https("https://cdn.discordapp.com/avatars/1/a.png?size=64").is_some()
        );
        assert!(
            parse_allowed_https("https://weatherkit.apple.com/assets/branding/en/a.png").is_some()
        );
        assert!(parse_allowed_https("https://evil.weatherkit.apple.com/a.png").is_none());
        assert!(parse_allowed_https("https://evil.imgur.com/a.png").is_none());
        assert!(parse_allowed_https("https://shared.fastly.steamstatic.com:8443/a.jpg").is_none());
    }

    #[test]
    fn redirect_target_revalidates_host_and_scheme_on_every_hop() {
        for location in ["//i.scdn.co/a.jpg", "https://weatherkit.apple.com/a.jpg"] {
            assert!(resolve_redirect_target("cdn.discordapp.com", "/a", location).is_none());
        }
        assert!(resolve_redirect_target("cdn.discordapp.com", "/a", "/b").is_some());
        assert_eq!(
            resolve_redirect_target(
                "shared.fastly.steamstatic.com",
                "/attachments/1/a.png",
                "https://media.steamstatic.com/attachments/1/a.png"
            ),
            Some((
                "media.steamstatic.com".to_string(),
                "/attachments/1/a.png".to_string()
            ))
        );
        assert_eq!(
            resolve_redirect_target(
                "shared.fastly.steamstatic.com",
                "/attachments/1/a.png",
                "/v2/a.png"
            ),
            Some((
                "shared.fastly.steamstatic.com".to_string(),
                "/v2/a.png".to_string()
            ))
        );
        assert!(
            resolve_redirect_target(
                "shared.fastly.steamstatic.com",
                "/attachments/1/a.png",
                "https://evil.example/track.png"
            )
            .is_none()
        );
        assert!(
            resolve_redirect_target(
                "shared.fastly.steamstatic.com",
                "/attachments/1/a.png",
                "https://127.0.0.1/internal"
            )
            .is_none()
        );
        assert!(
            resolve_redirect_target(
                "shared.fastly.steamstatic.com",
                "/attachments/1/a.png",
                "http://shared.fastly.steamstatic.com/a.png"
            )
            .is_none()
        );
        assert!(
            resolve_redirect_target(
                "shared.fastly.steamstatic.com",
                "/attachments/1/a.png",
                "//evil.example/track.png"
            )
            .is_none()
        );
    }

    #[test]
    fn prune_cache_dir_evicts_oldest_files_when_over_budget() {
        let dir =
            std::env::temp_dir().join(format!("exo-remote-art-prune-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");

        let f1 = dir.join("a.png");
        let f2 = dir.join("b.png");
        let f3 = dir.join("c.png");
        let tmp = dir.join("inprogress.tmp");
        std::fs::write(&f1, vec![1u8; 40]).expect("write f1");
        std::thread::sleep(std::time::Duration::from_millis(25));
        std::fs::write(&f2, vec![2u8; 40]).expect("write f2");
        std::thread::sleep(std::time::Duration::from_millis(25));
        std::fs::write(&f3, vec![3u8; 40]).expect("write f3");
        std::fs::write(&tmp, vec![4u8; 200]).expect("write tmp");

        assert_eq!(prune_cache_dir(&dir, 200, 100, 10, 5), 0);
        assert!(f1.is_file() && f2.is_file() && f3.is_file());

        let removed = prune_cache_dir(&dir, 100, 50, 10, 5);
        assert_eq!(removed, 2);
        assert!(!f1.is_file());
        assert!(!f2.is_file());
        assert!(f3.is_file());
        assert!(tmp.is_file());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn content_type_and_magic_bytes_validation() {
        assert!(is_allowed_image_content_type(Some("image/gif")));
        assert!(is_allowed_image_content_type(Some(
            "image/png; charset=utf-8"
        )));
        assert!(is_allowed_image_content_type(Some("IMAGE/WEBP")));
        assert!(is_allowed_image_content_type(None));
        assert!(!is_allowed_image_content_type(Some("video/mp4")));
        assert!(!is_allowed_image_content_type(Some("video/webm")));
        assert!(!is_allowed_image_content_type(Some(
            "text/html; charset=utf-8"
        )));
        assert!(!is_allowed_image_content_type(Some("application/json")));
        assert!(!is_allowed_image_content_type(Some(
            "application/octet-stream"
        )));

        assert!(looks_like_image_bytes(b"GIF89a\x01\x00"));
        assert!(looks_like_image_bytes(b"\x89PNG\r\n\x1a\n\x00"));
        assert!(looks_like_image_bytes(b"\xFF\xD8\xFF\xE0"));
        assert!(looks_like_image_bytes(b"RIFF\x10\x00\x00\x00WEBP"));
        assert!(!looks_like_image_bytes(b"\x00\x00\x00\x18ftypmp42"));
        assert!(!looks_like_image_bytes(b"<!DOCTYPE html><html>"));
        assert!(!looks_like_image_bytes(b"{\"error\":\"not found\"}"));
    }
}
