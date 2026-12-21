use crate::InstallError;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

pub const ALLOWED_UPDATE_HOST: &str = "updates.getexo.app";
pub const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedUrl {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

pub fn parse_and_validate_url(url: &str, allow_loopback: bool) -> Result<ParsedUrl, InstallError> {
    if url.bytes().any(|b| b < 0x20 || b == 0x7f) {
        return Err(InstallError::SafetyRefusal(format!(
            "unsafe control character in update url: {url:?}"
        )));
    }
    let (https, rest) = if let Some(r) = url.strip_prefix("https://") {
        (true, r)
    } else if allow_loopback && let Some(r) = url.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(InstallError::SafetyRefusal(format!(
            "unsupported update url scheme: {url}"
        )));
    };

    let (authority, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let has_encoded_dot = path
        .as_bytes()
        .windows(3)
        .any(|w| w[0] == b'%' && w[1] == b'2' && w[2].eq_ignore_ascii_case(&b'e'));
    if authority.contains('@') || path.contains("..") || path.contains('\\') || has_encoded_dot {
        return Err(InstallError::SafetyRefusal(format!(
            "unsafe update url: {url}"
        )));
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => {
            let port = p
                .parse::<u16>()
                .map_err(|_| InstallError::InvalidArg("invalid url port".into()))?;
            (h.to_ascii_lowercase(), port)
        }
        None => (authority.to_ascii_lowercase(), if https { 443 } else { 80 }),
    };

    if port == 0 {
        return Err(InstallError::SafetyRefusal(format!(
            "disallowed zero port in update url: {host}:{port}"
        )));
    }

    let allowed = (https && host == ALLOWED_UPDATE_HOST && port == 443)
        || (allow_loopback && host == "127.0.0.1");
    if !allowed {
        return Err(InstallError::SafetyRefusal(format!(
            "disallowed update host: {host}:{port}"
        )));
    }

    Ok(ParsedUrl {
        https,
        host,
        port,
        path: path.to_string(),
    })
}

#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ContentRange {
    start: u64,
    end: u64,
    total: Option<u64>,
}

#[cfg(any(windows, test))]
fn parse_content_range(value: &str) -> Option<ContentRange> {
    let mut parts = value.split_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (range_part, total_part) = parts.next()?.split_once('/')?;
    let (start_part, end_part) = range_part.split_once('-')?;
    let start: u64 = start_part.parse().ok()?;
    let end: u64 = end_part.parse().ok()?;
    if end < start {
        return None;
    }
    let total = if total_part == "*" {
        None
    } else {
        let total: u64 = total_part.parse().ok()?;
        if total <= end {
            return None;
        }
        Some(total)
    };
    Some(ContentRange { start, end, total })
}

#[cfg(any(windows, test))]
fn content_range_matches(range: ContentRange, resume_len: u64) -> bool {
    range.start == resume_len && range.total.is_none_or(|total| total > resume_len)
}
#[cfg(windows)]
fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
enum DownloadAttempt {
    Done([u8; 32]),
    Restart,
}

#[cfg(windows)]
fn query_content_range(req: *mut core::ffi::c_void) -> Option<ContentRange> {
    use windows::Win32::Networking::WinHttp::{WINHTTP_QUERY_CONTENT_RANGE, WinHttpQueryHeaders};
    use windows::core::PCWSTR;

    // A Content-Range header longer than the buffer makes WinHTTP fail
    // with ERROR_INSUFFICIENT_BUFFER and report the required size in
    // len; resize to that (bounded) and retry once instead of treating
    // a resumable download as mismatched.
    const MAX_HEADER_UNITS: usize = 32 * 1024;
    let mut buf = vec![0u16; 1024];
    for _attempt in 0..2 {
        let mut len = (buf.len() * std::mem::size_of::<u16>()) as u32;
        let res = unsafe {
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_CONTENT_RANGE,
                PCWSTR::null(),
                Some(buf.as_mut_ptr() as *mut core::ffi::c_void),
                &mut len,
                std::ptr::null_mut(),
            )
        };
        if res.is_ok() {
            let used = (len as usize / std::mem::size_of::<u16>()).min(buf.len());
            let mut units = &buf[..used];
            while units.last() == Some(&0) {
                units = &units[..units.len() - 1];
            }
            return parse_content_range(&String::from_utf16_lossy(units));
        }
        let required_units = (len as usize).div_ceil(std::mem::size_of::<u16>());
        if required_units <= buf.len() || required_units > MAX_HEADER_UNITS {
            return None;
        }
        buf.resize(required_units, 0);
    }
    None
}

/// Downloads the given url to dest, resuming a partial file already at
/// dest when the server honours Range, and restarting fresh when it does
/// not (416, or a 206 whose Content-Range does not continue the partial).
///
/// Returns the blake3 digest of the finished file. The caller MUST
/// verify that digest (and any expected size) against a trusted manifest
/// before using the file: this only guarantees transport consistency
/// (including the Content-Range total when the server sends one), not
/// authenticity. A total-size mismatch deletes dest and errors.
#[cfg(windows)]
pub fn download_resumable_to_file(
    url: &str,
    dest: &Path,
    allow_loopback: bool,
) -> Result<[u8; 32], InstallError> {
    download_resumable_inner(url, dest, allow_loopback, true)
}

#[cfg(windows)]
fn download_resumable_inner(
    url: &str,
    dest: &Path,
    allow_loopback: bool,
    may_restart: bool,
) -> Result<[u8; 32], InstallError> {
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
        WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
        WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest,
    };
    use windows::core::PCWSTR;

    let parsed = parse_and_validate_url(url, allow_loopback)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }

    let mut existing_len = dest.metadata().map(|m| m.len()).unwrap_or(0);
    if existing_len > MAX_DOWNLOAD_BYTES {
        match fs::remove_file(dest) {
            Ok(()) => existing_len = 0,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => existing_len = 0,
            Err(e) => return Err(e.into()),
        }
    }

    let ua = to_wide(concat!("ExoInstaller/", env!("CARGO_PKG_VERSION")));
    let session = unsafe {
        WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        return Err(InstallError::Network("WinHttpOpen failed".into()));
    }

    let host_w = to_wide(&parsed.host);
    let conn = unsafe { WinHttpConnect(session, PCWSTR(host_w.as_ptr()), parsed.port, 0) };
    if conn.is_null() {
        unsafe {
            let _ = WinHttpCloseHandle(session);
        }
        return Err(InstallError::Network("WinHttpConnect failed".into()));
    }

    let verb_w = to_wide("GET");
    let path_w = to_wide(&parsed.path);
    let flags = if parsed.https {
        WINHTTP_FLAG_SECURE
    } else {
        Default::default()
    };
    let req = unsafe {
        WinHttpOpenRequest(
            conn,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        )
    };
    if req.is_null() {
        unsafe {
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
        }
        return Err(InstallError::Network("WinHttpOpenRequest failed".into()));
    }

    let res = (|| -> Result<DownloadAttempt, InstallError> {
        if existing_len > 0 {
            let hdr = to_wide(&format!("Range: bytes={existing_len}-\r\n"));
            let _ = unsafe {
                WinHttpAddRequestHeaders(
                    req,
                    &hdr[..hdr.len() - 1],
                    WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
                )
            };
        }

        unsafe {
            WinHttpSendRequest(req, None, None, 0, 0, 0)
                .map_err(|e| InstallError::Network(format!("WinHttpSendRequest: {e}")))?;
            WinHttpReceiveResponse(req, std::ptr::null_mut())
                .map_err(|e| InstallError::Network(format!("WinHttpReceiveResponse: {e}")))?;
        }

        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        unsafe {
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut core::ffi::c_void),
                &mut status_len,
                std::ptr::null_mut(),
            )
            .map_err(|e| InstallError::Network(format!("WinHttpQueryHeaders: {e}")))?;
        }

        let mut expected_total: Option<u64> = None;
        let mut file = match status {
            416 if existing_len > 0 => return Ok(DownloadAttempt::Restart),
            206 => match query_content_range(req) {
                Some(range) if content_range_matches(range, existing_len) => {
                    expected_total = range.total;
                    if existing_len > 0 {
                        OpenOptions::new().create(true).append(true).open(dest)?
                    } else {
                        OpenOptions::new()
                            .create(true)
                            .write(true)
                            .truncate(true)
                            .open(dest)?
                    }
                }
                _ if existing_len > 0 => return Ok(DownloadAttempt::Restart),
                _ => {
                    return Err(InstallError::Network(format!(
                        "unexpected HTTP status {status}"
                    )));
                }
            },
            200 => OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(dest)?,
            other => {
                return Err(InstallError::Network(format!(
                    "unexpected HTTP status {other}"
                )));
            }
        };

        let mut total_written = if status == 206 { existing_len } else { 0 };
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut avail = 0u32;
            unsafe {
                WinHttpQueryDataAvailable(req, &mut avail).map_err(|e| {
                    InstallError::Network(format!("WinHttpQueryDataAvailable: {e}"))
                })?;
            }
            if avail == 0 {
                break;
            }
            let want = (avail as usize).min(buf.len()) as u32;
            let mut got = 0u32;
            unsafe {
                WinHttpReadData(
                    req,
                    buf.as_mut_ptr() as *mut core::ffi::c_void,
                    want,
                    &mut got,
                )
                .map_err(|e| InstallError::Network(format!("WinHttpReadData: {e}")))?;
            }
            if got == 0 {
                break;
            }
            total_written += got as u64;
            if total_written > MAX_DOWNLOAD_BYTES {
                return Err(InstallError::Network("download exceeded size limit".into()));
            }
            file.write_all(&buf[..got as usize])?;
        }
        file.flush()?;
        drop(file);
        if let Some(total) = expected_total
            && total != total_written
        {
            // Do not leave the spliced/truncated bytes behind: the next
            // call would resume onto a file whose length lies about what
            // the server sent.
            let _ = fs::remove_file(dest);
            return Err(InstallError::Network(format!(
                "download size mismatch: expected {total} bytes, got {total_written}"
            )));
        }
        let (digest, _) = exo_delta::hash_file_streaming(dest)?;
        Ok(DownloadAttempt::Done(digest))
    })();

    unsafe {
        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(conn);
        let _ = WinHttpCloseHandle(session);
    }
    match res {
        Ok(DownloadAttempt::Done(digest)) => Ok(digest),
        Ok(DownloadAttempt::Restart) if may_restart => {
            match fs::remove_file(dest) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
            download_resumable_inner(url, dest, allow_loopback, false)
        }
        // Restart is only produced on a resumed request
        // (existing_len > 0). After a restart dest is deleted, so the
        // fresh call recomputes existing_len as 0 and cannot produce it
        // again; this arm should be unreachable. It stays as an error
        // rather than a panic or a loop if that stops being true.
        Ok(DownloadAttempt::Restart) => Err(InstallError::Network(
            "download still failing after fresh restart".into(),
        )),
        Err(e) => Err(e),
    }
}

#[cfg(not(windows))]
pub fn download_resumable_to_file(
    url: &str,
    _dest: &Path,
    allow_loopback: bool,
) -> Result<[u8; 32], InstallError> {
    let _ = parse_and_validate_url(url, allow_loopback)?;
    Err(InstallError::Network(
        "WinHTTP only available on Windows".into(),
    ))
}

/// One small HTTPS GET, for the update address's answer (it is a few hundred bytes). The caller parses and validates
/// it; nothing here trusts the body beyond its size.
#[cfg(windows)]
pub fn http_get_text(
    url: &str,
    allow_loopback: bool,
    max_bytes: usize,
) -> Result<String, InstallError> {
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest,
    };
    use windows::core::PCWSTR;

    let parsed = parse_and_validate_url(url, allow_loopback)?;
    let ua = to_wide(concat!("ExoInstaller/", env!("CARGO_PKG_VERSION")));
    let session = unsafe {
        WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        )
    };
    if session.is_null() {
        return Err(InstallError::Network("WinHttpOpen failed".into()));
    }
    let host_w = to_wide(&parsed.host);
    let conn = unsafe { WinHttpConnect(session, PCWSTR(host_w.as_ptr()), parsed.port, 0) };
    if conn.is_null() {
        unsafe {
            let _ = WinHttpCloseHandle(session);
        }
        return Err(InstallError::Network("WinHttpConnect failed".into()));
    }
    let verb_w = to_wide("GET");
    let path_w = to_wide(&parsed.path);
    let flags = if parsed.https {
        WINHTTP_FLAG_SECURE
    } else {
        Default::default()
    };
    let req = unsafe {
        WinHttpOpenRequest(
            conn,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        )
    };
    if req.is_null() {
        unsafe {
            let _ = WinHttpCloseHandle(conn);
            let _ = WinHttpCloseHandle(session);
        }
        return Err(InstallError::Network("WinHttpOpenRequest failed".into()));
    }

    let res = (|| -> Result<String, InstallError> {
        unsafe {
            WinHttpSendRequest(req, None, None, 0, 0, 0)
                .map_err(|e| InstallError::Network(format!("WinHttpSendRequest: {e}")))?;
            WinHttpReceiveResponse(req, std::ptr::null_mut())
                .map_err(|e| InstallError::Network(format!("WinHttpReceiveResponse: {e}")))?;
        }
        let mut status: u32 = 0;
        let mut status_len = std::mem::size_of::<u32>() as u32;
        unsafe {
            WinHttpQueryHeaders(
                req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status as *mut u32 as *mut core::ffi::c_void),
                &mut status_len,
                std::ptr::null_mut(),
            )
            .map_err(|e| InstallError::Network(format!("WinHttpQueryHeaders: {e}")))?;
        }
        if status != 200 {
            return Err(InstallError::Network(format!(
                "the update address answered {status}"
            )));
        }
        let mut body = Vec::new();
        let mut buf = vec![0u8; 8192];
        loop {
            let mut avail = 0u32;
            unsafe {
                WinHttpQueryDataAvailable(req, &mut avail).map_err(|e| {
                    InstallError::Network(format!("WinHttpQueryDataAvailable: {e}"))
                })?;
            }
            if avail == 0 {
                break;
            }
            let want = (avail as usize).min(buf.len()) as u32;
            let mut got = 0u32;
            unsafe {
                WinHttpReadData(
                    req,
                    buf.as_mut_ptr() as *mut core::ffi::c_void,
                    want,
                    &mut got,
                )
                .map_err(|e| InstallError::Network(format!("WinHttpReadData: {e}")))?;
            }
            if got == 0 {
                break;
            }
            body.extend_from_slice(&buf[..got as usize]);
            if body.len() > max_bytes {
                return Err(InstallError::Network(
                    "the update address's answer is too large".into(),
                ));
            }
        }
        String::from_utf8(body)
            .map_err(|_| InstallError::Network("the update address's answer was not text".into()))
    })();

    unsafe {
        let _ = WinHttpCloseHandle(req);
        let _ = WinHttpCloseHandle(conn);
        let _ = WinHttpCloseHandle(session);
    }
    res
}

#[cfg(not(windows))]
pub fn http_get_text(
    _url: &str,
    allow_loopback: bool,
    _max_bytes: usize,
) -> Result<String, InstallError> {
    Err(InstallError::Network(
        "WinHTTP only available on Windows".into(),
    ))
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_range_parsing_and_matching() {
        let range = parse_content_range("bytes 8-15/16").unwrap();
        assert_eq!(
            range,
            ContentRange {
                start: 8,
                end: 15,
                total: Some(16)
            }
        );
        assert!(content_range_matches(range, 8));
        assert!(!content_range_matches(range, 0));
        assert!(!content_range_matches(range, 16));
        let open = parse_content_range("bytes 8-15/*").unwrap();
        assert_eq!(open.total, None);
        assert!(content_range_matches(open, 8));
        assert!(parse_content_range("bytes */16").is_none());
        assert!(parse_content_range("bytes 15-8/16").is_none());
        assert!(parse_content_range("bytes 8-15/15").is_none());
        assert!(parse_content_range("items 8-15/16").is_none());
    }

    #[cfg(windows)]
    const FULL: &[u8] = b"0123456789ABCDEF";

    #[cfg(windows)]
    fn tmp_dest(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("exo-fetch-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("payload.bin")
    }

    #[cfg(windows)]
    fn cleanup(dest: &std::path::Path) {
        let _ = std::fs::remove_dir_all(dest.parent().unwrap());
    }

    #[cfg(windows)]
    fn http_response(status: &str, headers: &[&str], body: &[u8]) -> Vec<u8> {
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",
            body.len(),
            headers
                .iter()
                .map(|h| format!("{h}\r\n"))
                .collect::<String>()
        );
        let mut out = head.into_bytes();
        out.extend_from_slice(body);
        out
    }

    #[cfg(windows)]
    fn serve<F>(expected: usize, handler: F) -> (String, std::thread::JoinHandle<Vec<String>>)
    where
        F: Fn(&str, usize) -> Vec<u8> + Send + 'static,
    {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!(
            "http://127.0.0.1:{}/payload.bin",
            listener.local_addr().unwrap().port()
        );
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for index in 0..expected {
                let (mut stream, _) = listener.accept().unwrap();
                stream
                    .set_read_timeout(Some(std::time::Duration::from_secs(10)))
                    .unwrap();
                let mut raw = Vec::new();
                let mut buf = [0u8; 2048];
                loop {
                    let n = stream.read(&mut buf).unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    raw.extend_from_slice(&buf[..n]);
                    if String::from_utf8_lossy(&raw).contains("\r\n\r\n") {
                        break;
                    }
                }
                let request = String::from_utf8_lossy(&raw).into_owned();
                let response = handler(&request, index);
                requests.push(request);
                stream.write_all(&response).unwrap();
            }
            requests
        });
        (url, handle)
    }

    #[cfg(windows)]
    #[test]
    fn valid_206_resumes_existing_partial() {
        let dest = tmp_dest("resume");
        std::fs::write(&dest, &FULL[..8]).unwrap();
        let (url, server) = serve(1, |_, _| {
            http_response("206", &["Content-Range: bytes 8-15/16"], &FULL[8..])
        });
        let digest = download_resumable_to_file(&url, &dest, true).unwrap();
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].contains("Range: bytes=8-"));
        assert_eq!(std::fs::read(&dest).unwrap(), FULL.to_vec());
        assert_eq!(digest, exo_delta::hash_file_streaming(&dest).unwrap().0);
        cleanup(&dest);
    }

    #[cfg(windows)]
    #[test]
    fn stale_longer_partial_restarts_on_416() {
        let dest = tmp_dest("stale416");
        std::fs::write(&dest, vec![b'x'; 20]).unwrap();
        let (url, server) = serve(2, |request, _| {
            if request.contains("Range:") {
                http_response("416", &["Content-Range: bytes */16"], b"")
            } else {
                http_response("200", &[], FULL)
            }
        });
        download_resumable_to_file(&url, &dest, true).unwrap();
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].contains("Range: bytes=20-"));
        assert!(!requests[1].contains("Range:"));
        assert_eq!(std::fs::read(&dest).unwrap(), FULL.to_vec());
        cleanup(&dest);
    }

    #[cfg(windows)]
    #[test]
    fn mismatched_content_range_restarts_fresh() {
        let dest = tmp_dest("mismatch");
        std::fs::write(&dest, b"XXXXXXXX").unwrap();
        let (url, server) = serve(2, |_, index| {
            if index == 0 {
                http_response("206", &["Content-Range: bytes 4-15/16"], &FULL[4..])
            } else {
                http_response("200", &[], FULL)
            }
        });
        download_resumable_to_file(&url, &dest, true).unwrap();
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].contains("Range: bytes=8-"));
        assert!(!requests[1].contains("Range:"));
        assert_eq!(std::fs::read(&dest).unwrap(), FULL.to_vec());
        cleanup(&dest);
    }

    #[cfg(windows)]
    #[test]
    fn oversized_content_range_header_still_resumes() {
        let dest = tmp_dest("oversized-range");
        std::fs::write(&dest, &FULL[..8]).unwrap();
        let (url, server) = serve(1, |_, _| {
            let header = format!("Content-Range: bytes 8-15/16 {}", "x".repeat(3000));
            http_response("206", &[header.as_str()], &FULL[8..])
        });
        download_resumable_to_file(&url, &dest, true).unwrap();
        assert_eq!(server.join().unwrap().len(), 1);
        assert_eq!(std::fs::read(&dest).unwrap(), FULL.to_vec());
        cleanup(&dest);
    }

    #[cfg(windows)]
    #[test]
    fn total_mismatch_is_an_error() {
        let dest = tmp_dest("totalmismatch");
        std::fs::write(&dest, &FULL[..8]).unwrap();
        let (url, server) = serve(1, |_, _| {
            http_response("206", &["Content-Range: bytes 8-15/99"], &FULL[8..])
        });
        assert!(download_resumable_to_file(&url, &dest, true).is_err());
        assert_eq!(server.join().unwrap().len(), 1);
        assert!(
            !dest.exists(),
            "a total mismatch must not leave a partial behind"
        );
        cleanup(&dest);
    }
}
