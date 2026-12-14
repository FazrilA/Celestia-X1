//! Lightweight Zero-Dependency Native Windows HTTPS GET Client via Win32 `WinHTTP`.
//! Uses Windows' built-in Schannel TLS stack (zero OpenSSL/reqwest bloat, instant compiles!).

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use windows::core::PCWSTR;
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetTimeouts, URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

#[derive(Debug, Clone)]
pub enum HttpFetchResult {
    Ok(String),
    NotFound,
    TemporaryError(u16),
}

/// Performs an HTTPS/HTTP GET with optional extra headers and returns detailed status
/// so callers (e.g. Lyrics engine) can distinguish HTTP 429/5xx/network errors from genuine 404 misses!
pub fn http_get_detailed(url: &str, extra_headers: &str, timeout_ms: i32) -> HttpFetchResult {
    unsafe {
        let wide_url = to_wide(url);
        let mut host_buf = [0u16; 256];
        let mut path_buf = [0u16; 4096];
        let mut comps = URL_COMPONENTS {
            dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
            lpszHostName: windows::core::PWSTR(host_buf.as_mut_ptr()),
            dwHostNameLength: host_buf.len() as u32,
            lpszUrlPath: windows::core::PWSTR(path_buf.as_mut_ptr()),
            dwUrlPathLength: path_buf.len() as u32,
            ..Default::default()
        };

        if WinHttpCrackUrl(&wide_url[..wide_url.len() - 1], 0, &mut comps).is_err() {
            return HttpFetchResult::NotFound;
        }
        let host = String::from_utf16_lossy(&host_buf[..comps.dwHostNameLength as usize]);
        let path = String::from_utf16_lossy(&path_buf[..comps.dwUrlPathLength as usize]);
        let is_https = comps.nScheme.0 == 2; // INTERNET_SCHEME_HTTPS
        let port = comps.nPort;

        let ua = to_wide("Celestia-X1/0.5 (Windows 11 Shell)");
        let h_session = WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if h_session.is_null() {
            return HttpFetchResult::TemporaryError(0);
        }
        let _ = WinHttpSetTimeouts(h_session, timeout_ms, timeout_ms, timeout_ms, timeout_ms);

        let host_w = to_wide(&host);
        let h_connect = WinHttpConnect(h_session, PCWSTR(host_w.as_ptr()), port, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return HttpFetchResult::TemporaryError(0);
        }

        let verb_w = to_wide("GET");
        let path_w = to_wide(if path.is_empty() { "/" } else { &path });
        let flags = if is_https {
            WINHTTP_FLAG_SECURE
        } else {
            Default::default()
        };
        let h_req = WinHttpOpenRequest(
            h_connect,
            PCWSTR(verb_w.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            flags,
        );
        if h_req.is_null() {
            let _ = WinHttpCloseHandle(h_connect);
            let _ = WinHttpCloseHandle(h_session);
            return HttpFetchResult::TemporaryError(0);
        }

        let hdr_str = if extra_headers.is_empty() {
            "Accept: application/json, text/plain, */*\r\n".to_string()
        } else {
            format!(
                "Accept: application/json, text/plain, */*\r\n{}\r\n",
                extra_headers.trim_end_matches(['\r', '\n'])
            )
        };
        let headers = to_wide(&hdr_str);
        let sent =
            WinHttpSendRequest(h_req, Some(&headers[..headers.len() - 1]), None, 0, 0, 0).is_ok();

        let mut status_code: u32 = 0;
        let mut body = Vec::new();
        let recv_ok = sent && WinHttpReceiveResponse(h_req, std::ptr::null_mut()).is_ok();
        if recv_ok {
            let mut sz = std::mem::size_of::<u32>() as u32;
            let _ = WinHttpQueryHeaders(
                h_req,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(&mut status_code as *mut u32 as *mut _),
                &mut sz,
                std::ptr::null_mut(),
            );
            if status_code < 400 {
                loop {
                    let mut avail = 0u32;
                    if WinHttpQueryDataAvailable(h_req, &mut avail).is_err() || avail == 0 {
                        break;
                    }
                    let to_read = (avail as usize).min(16384);
                    let mut chunk = vec![0u8; to_read];
                    let mut read = 0u32;
                    if WinHttpReadData(
                        h_req,
                        chunk.as_mut_ptr() as *mut _,
                        to_read as u32,
                        &mut read,
                    )
                    .is_err()
                        || read == 0
                    {
                        break;
                    }
                    body.extend_from_slice(&chunk[..read as usize]);
                    if body.len() > 2 * 1024 * 1024 {
                        break;
                    }
                }
            }
        }

        let _ = WinHttpCloseHandle(h_req);
        let _ = WinHttpCloseHandle(h_connect);
        let _ = WinHttpCloseHandle(h_session);

        if !recv_ok {
            return HttpFetchResult::TemporaryError(0);
        }
        if status_code == 429 || status_code >= 500 {
            return HttpFetchResult::TemporaryError(status_code as u16);
        }
        if status_code >= 400 || body.is_empty() {
            return HttpFetchResult::NotFound;
        }
        let text = String::from_utf8_lossy(&body)
            .trim_start_matches('\u{feff}')
            .to_string();
        HttpFetchResult::Ok(text)
    }
}

/// Simple helper returning `Some(body)` on HTTP 2xx.
pub fn http_get_string(url: &str, timeout_ms: i32) -> Option<String> {
    match http_get_detailed(url, "", timeout_ms) {
        HttpFetchResult::Ok(s) => Some(s),
        _ => None,
    }
}
