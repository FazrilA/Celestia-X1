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
        } else {
            const HEX: &[u8] = b"0123456789ABCDEF";
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 15) as usize] as char);
        }
    }
    out
}

#[derive(Debug, Clone)]
pub enum HttpFetchResult {
    Ok(String),
    NotFound,
    TemporaryError,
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
            return HttpFetchResult::TemporaryError;
        }
        let _ = WinHttpSetTimeouts(h_session, timeout_ms, timeout_ms, timeout_ms, timeout_ms);

        let host_w = to_wide(&host);
        let h_connect = WinHttpConnect(h_session, PCWSTR(host_w.as_ptr()), port, 0);
        if h_connect.is_null() {
            let _ = WinHttpCloseHandle(h_session);
            return HttpFetchResult::TemporaryError;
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
            return HttpFetchResult::TemporaryError;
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
                    let offset = body.len();
                    body.resize(offset + to_read, 0u8);
                    let mut read = 0u32;
                    if WinHttpReadData(
                        h_req,
                        body[offset..].as_mut_ptr() as *mut _,
                        to_read as u32,
                        &mut read,
                    )
                    .is_err()
                        || read == 0
                    {
                        body.truncate(offset);
                        break;
                    }
                    body.truncate(offset + read as usize);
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
            return HttpFetchResult::TemporaryError;
        }
        if status_code == 429 || status_code >= 500 {
            return HttpFetchResult::TemporaryError;
        }
        if status_code >= 400 || body.is_empty() {
            return HttpFetchResult::NotFound;
        }
        HttpFetchResult::Ok(decode_body(body))
    }
}

fn decode_body(body: Vec<u8>) -> String {
    let mut text = String::from_utf8(body)
        .unwrap_or_else(|err| String::from_utf8_lossy(err.as_bytes()).into_owned());
    let prefix = text.len() - text.trim_start_matches('\u{feff}').len();
    if prefix != 0 {
        text.drain(..prefix);
    }
    text
}

#[test]
fn http_text_keeps_utf8_storage_and_lossy_bom_handling() {
    let bytes = "x".repeat(65536).into_bytes();
    let ptr = bytes.as_ptr();
    let decoded = decode_body(bytes);
    assert_eq!(decoded.as_ptr(), ptr);
    assert_eq!(decoded.len(), 65536);
    for bytes in [
        b"".as_slice(),
        b"\xef\xbb\xbf\xef\xbb\xbfdata",
        b"\xef\xbb\xbf\xffx",
        b"a\xef\xbb\xbfb",
    ] {
        assert_eq!(
            decode_body(bytes.to_vec()),
            String::from_utf8_lossy(bytes).trim_start_matches('\u{feff}')
        );
    }
    assert_eq!(url_encode("a-Z.~_ +%/\u{e9}"), "a-Z.~_%20%2B%25%2F%C3%A9");
}

/// Simple helper returning `Some(body)` on HTTP 2xx.
pub fn http_get_string(url: &str, timeout_ms: i32) -> Option<String> {
    match http_get_detailed(url, "", timeout_ms) {
        HttpFetchResult::Ok(s) => Some(s),
        _ => None,
    }
}
