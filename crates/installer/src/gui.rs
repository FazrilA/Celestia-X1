//! Native Material You inspired GUI wrapper around the transactional installer core.
//!
//! The window is drawn with GDI so the installer has no runtime dependency beyond the
//! bundled Windows DLLs. All installation logic still lives in `main.rs`.

use crate::{
    backup_manifest_path, default_install_dir, pick_folder_via_dialog, run_install, run_uninstall,
    InstallManifest,
};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::JoinHandle;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreateSolidBrush,
    DeleteDC, DeleteObject, DrawFocusRect, EndPaint, FillRect, GetPixel, GetStockObject,
    InvalidateRect, LPtoDP, RestoreDC, SaveDC, SelectObject, SetBkColor, SetBkMode,
    SetDCBrushColor, SetMapMode, SetPixelV, SetTextColor, SetViewportExtEx, SetViewportOrgEx,
    SetWindowExtEx, SetWindowOrgEx, UpdateWindow, CLEARTYPE_QUALITY, DC_BRUSH, DEFAULT_CHARSET,
    DRAW_TEXT_FORMAT, DT_CENTER, DT_HIDEPREFIX, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT, HGDIOBJ, MM_ANISOTROPIC,
    MM_TEXT, OUT_TT_ONLY_PRECIS, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, GetDpiForWindow, SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetCapture, GetFocus, IsWindowEnabled, SetFocus, TrackMouseEvent, TME_LEAVE,
    TRACKMOUSEEVENT,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, DrawMenuBar, EnableMenuItem,
    GetClientRect, GetDlgCtrlID, GetDlgItem, GetMessageW, GetSystemMenu, GetSystemMetrics,
    GetWindowLongW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, IsDialogMessageW,
    IsWindow, KillTimer, LoadCursorW, MessageBoxW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetTimer, SetWindowPos, SetWindowTextW, ShowWindow, TranslateMessage, BM_GETCHECK, BM_GETSTATE,
    BM_SETCHECK, BM_SETSTATE, BM_SETSTYLE, BST_FOCUS, BST_PUSHED, BS_AUTOCHECKBOX,
    BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CHILDID_SELF, CS_HREDRAW, CS_VREDRAW, DC_HASDEFID,
    DM_GETDEFID, ES_AUTOHSCROLL, ES_MULTILINE, ES_READONLY, EVENT_OBJECT_LIVEREGIONCHANGED,
    EVENT_OBJECT_VALUECHANGE, GWL_STYLE, HMENU, HTCAPTION, HTCLIENT, IDC_ARROW, IDYES,
    MB_DEFBUTTON2, MB_ICONQUESTION, MB_YESNO, MF_BYCOMMAND, MF_ENABLED, MF_GRAYED, OBJID_CLIENT,
    SC_CLOSE, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOZORDER, SW_MINIMIZE, SW_SHOW,
    UISF_HIDEACCEL, WINDOW_STYLE, WM_CANCELMODE, WM_CAPTURECHANGED, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC, WM_DESTROY, WM_DPICHANGED, WM_ENABLE, WM_ERASEBKGND,
    WM_GETFONT, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_PRINT, WM_PRINTCLIENT,
    WM_QUERYUISTATE, WM_SETFOCUS, WM_SETFONT, WM_SETREDRAW, WM_SETTEXT, WM_SYSCOLORCHANGE,
    WM_THEMECHANGED, WM_TIMER, WM_UPDATEUISTATE, WNDCLASSEXW, WS_CAPTION, WS_CHILD,
    WS_CLIPCHILDREN, WS_MINIMIZEBOX, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};

const WIN_W: i32 = 620;
const WIN_H: i32 = 500;
const TITLE_H: i32 = 58;

const BG: COLORREF = COLORREF(0x00231814);
const SURFACE: COLORREF = COLORREF(0x00302A25);
const TEXT: COLORREF = COLORREF(0x00F4EDF0);
const TEXT_MUTED: COLORREF = COLORREF(0x00BDB2B9);
const ACCENT: COLORREF = COLORREF(0x00A6D5A8);
const SURFACE_HOVER: COLORREF = COLORREF(0x00453D37);
const SURFACE_PRESSED: COLORREF = COLORREF(0x00564A42);
const OUTLINE: COLORREF = COLORREF(0x006D625A);
const DISABLED_TEXT: COLORREF = COLORREF(0x00958C88);
const ERROR: COLORREF = COLORREF(0x008787F2);

const INSTALL: usize = 1;
const EXIT: usize = 2;
const BROWSE: usize = 100;
const AUTOSTART: usize = 101;
const UNINSTALL: usize = 102;
const MINIMIZE: usize = 103;
const CLOSE: usize = 104;
const INSTALL_PATH: usize = 105;
const STATUS: usize = 106;
const INSTALL_PATH_LABEL: usize = 107;
const STATUS_LABEL: usize = 108;
const WORK_TIMER: usize = 1;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_RESTORE_BUTTON_REDRAW: u32 = 0x8001;
const BUTTON_HOT: usize = 1;
const BUTTON_REDRAW_SUSPENDED: usize = 2;

const CONTROLS: [(usize, &str, i32, i32, i32, i32); 7] = [
    (BROWSE, "&Browse...", 452, TITLE_H + 136, 114, 32),
    (
        AUTOSTART,
        "&Start Celestia-X1 automatically when Windows starts",
        42,
        TITLE_H + 230,
        536,
        30,
    ),
    (INSTALL, "&Install Celestia-X1", 42, TITLE_H + 345, 250, 46),
    (
        UNINSTALL,
        "&Uninstall (keep config)",
        310,
        TITLE_H + 345,
        268,
        46,
    ),
    (EXIT, "E&xit", 42, TITLE_H + 410, 536, 38),
    (MINIMIZE, "&Minimize", 520, 14, 34, 30),
    (CLOSE, "&Close", 566, 14, 34, 30),
];

const INFO_CONTROLS: [(usize, i32, i32, i32, i32); 4] = [
    (INSTALL_PATH_LABEL, 58, TITLE_H + 122, 242, 18),
    (INSTALL_PATH, 58, TITLE_H + 144, 382, 22),
    (STATUS_LABEL, 58, TITLE_H + 280, 48, 40),
    (STATUS, 110, TITLE_H + 280, 452, 40),
];

enum WorkerResult {
    Browse(Option<PathBuf>),
    Complete(Result<String>),
}

struct AppState {
    install_dir: PathBuf,
    autostart: bool,
    status: String,
    status_is_error: bool,
    busy: bool,
    sandbox_root: Option<PathBuf>,
    uninstall_mode: bool,
    worker: Option<JoinHandle<WorkerResult>>,
}

impl AppState {
    fn control_enabled(&self, id: usize) -> bool {
        if id == MINIMIZE {
            return true;
        }
        !self.busy
            && (!self.uninstall_mode || matches!(id, UNINSTALL | EXIT | CLOSE))
            && (id != BROWSE || self.sandbox_root.is_none())
    }
}

static STATE: Mutex<Option<AppState>> = Mutex::new(None);

struct DpiContext(DPI_AWARENESS_CONTEXT);

impl Drop for DpiContext {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}

fn scale(value: i32, dpi: u32) -> i32 {
    (value * dpi as i32 + 48) / 96
}

fn title_hit_test(x: i32, y: i32, dpi: u32) -> u32 {
    let over_button = CONTROLS.iter().any(|&(id, _, left, top, width, height)| {
        matches!(id, MINIMIZE | CLOSE)
            && x >= scale(left, dpi)
            && x < scale(left + width, dpi)
            && y >= scale(top, dpi)
            && y < scale(top + height, dpi)
    });
    if x >= 0 && x < scale(WIN_W, dpi) && y >= 0 && y < scale(TITLE_H, dpi) && !over_button {
        HTCAPTION
    } else {
        HTCLIENT
    }
}

unsafe fn logical_dc(hdc: HDC, dpi: u32) {
    SetMapMode(hdc, MM_ANISOTROPIC);
    let _ = SetWindowExtEx(hdc, 96, 96, None);
    let _ = SetViewportExtEx(hdc, dpi as i32, dpi as i32, None);
}

unsafe fn font(height: i32, weight: i32, dpi: u32) -> HFONT {
    CreateFontW(
        -scale(height, dpi),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET.0 as u32,
        OUT_TT_ONLY_PRECIS.0 as u32,
        0,
        CLEARTYPE_QUALITY.0 as u32,
        0,
        w!("Segoe UI"),
    )
}

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

fn button_colors(
    enabled: bool,
    primary: bool,
    close: bool,
    hot: bool,
    pressed: bool,
) -> (COLORREF, COLORREF) {
    if !enabled {
        (SURFACE, DISABLED_TEXT)
    } else if close && (hot || pressed) {
        (if pressed { COLORREF(0x006363CB) } else { ERROR }, BG)
    } else if primary {
        (
            if pressed {
                COLORREF(0x008CB58E)
            } else if hot {
                COLORREF(0x00BCE7BE)
            } else {
                ACCENT
            },
            BG,
        )
    } else {
        (
            if pressed {
                SURFACE_PRESSED
            } else if hot {
                SURFACE_HOVER
            } else {
                SURFACE
            },
            TEXT,
        )
    }
}

struct PaintBuffer {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
}

impl PaintBuffer {
    unsafe fn new(target: HDC, width: i32, height: i32) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let dc = CreateCompatibleDC(target);
        if dc.is_invalid() {
            return None;
        }
        let bitmap = CreateCompatibleBitmap(target, width, height);
        if bitmap.is_invalid() {
            let _ = DeleteDC(dc);
            return None;
        }
        let previous = SelectObject(dc, bitmap);
        if previous.is_invalid() {
            let _ = DeleteObject(bitmap);
            let _ = DeleteDC(dc);
            return None;
        }
        Some(Self {
            dc,
            bitmap,
            previous,
        })
    }
}

impl Drop for PaintBuffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

unsafe fn buffered_paint(hwnd: HWND, target: HDC, draw: impl Fn(HDC)) {
    let mut bounds = RECT::default();
    let _ = GetClientRect(hwnd, &mut bounds);
    let buffer = PaintBuffer::new(target, bounds.right, bounds.bottom);
    let dc = buffer.as_ref().map(|b| b.dc).unwrap_or(target);
    let saved = SaveDC(dc);
    draw(dc);
    let _ = RestoreDC(dc, saved);
    if buffer.is_some()
        && BitBlt(target, 0, 0, bounds.right, bounds.bottom, dc, 0, 0, SRCCOPY).is_err()
    {
        let saved = SaveDC(target);
        draw(target);
        let _ = RestoreDC(target, saved);
    }
}

unsafe fn paint_button(hwnd: HWND, hdc: HDC, id: usize, hot: bool) {
    buffered_paint(hwnd, hdc, |dc| draw_button(hwnd, dc, id, hot));
}

unsafe fn draw_button(hwnd: HWND, hdc: HDC, id: usize, hot: bool) {
    let saved = SaveDC(hdc);
    let dpi = GetDpiForWindow(hwnd).max(96);
    let px = |v| scale(v, dpi);
    let mut r = RECT::default();
    let _ = GetClientRect(hwnd, &mut r);
    let (width, height) = (r.right, r.bottom);
    let bg = CreateSolidBrush(if matches!(id, MINIMIZE | CLOSE | BROWSE) {
        SURFACE
    } else {
        BG
    });
    FillRect(hdc, &r, bg);
    let _ = DeleteObject(bg);
    let state = SendMessageW(hwnd, BM_GETSTATE, WPARAM(0), LPARAM(0)).0 as u32;
    let enabled = IsWindowEnabled(hwnd).as_bool();
    let primary = STATE
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| id == if s.uninstall_mode { UNINSTALL } else { INSTALL })
        .unwrap_or(false);
    let (fill, text) = button_colors(enabled, primary, id == CLOSE, hot, state & BST_PUSHED != 0);
    let body = rect(px(1), px(1), width - px(1), height - px(1));
    let mut flags = DT_SINGLELINE | DT_VCENTER;
    if SendMessageW(hwnd, WM_QUERYUISTATE, WPARAM(0), LPARAM(0)).0 as u32 & UISF_HIDEACCEL != 0 {
        flags |= DT_HIDEPREFIX;
    }
    if id == AUTOSTART {
        if hot && enabled {
            rounded_rect(hdc, body, SURFACE, px(10));
        }
        let checked = SendMessageW(hwnd, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == 1;
        let size = px(20);
        let top = (height - size) / 2;
        let check = rect(px(4), top, px(4) + size, top + size);
        let inset = px(2);
        rounded_rect(
            hdc,
            check,
            if enabled {
                if checked {
                    ACCENT
                } else {
                    OUTLINE
                }
            } else {
                DISABLED_TEXT
            },
            px(6),
        );
        rounded_rect(
            hdc,
            rect(
                check.left + inset,
                check.top + inset,
                check.right - inset,
                check.bottom - inset,
            ),
            if checked && enabled {
                ACCENT
            } else if hot && enabled {
                fill
            } else {
                BG
            },
            (px(6) - 2 * inset).max(0),
        );
        if checked {
            let glyph = font(16, FW_BOLD.0 as i32, dpi);
            draw_text(
                hdc,
                "\u{2713}",
                check,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER,
                if enabled { BG } else { DISABLED_TEXT },
                glyph,
            );
            let _ = DeleteObject(glyph);
        }
    } else {
        rounded_rect(
            hdc,
            body,
            if primary || hot || !enabled {
                fill
            } else {
                OUTLINE
            },
            px(14),
        );
        rounded_rect(
            hdc,
            rect(px(2), px(2), width - px(2), height - px(2)),
            fill,
            (px(14) - 2 * (px(2) - px(1))).max(0),
        );
    }
    if matches!(id, MINIMIZE | CLOSE) {
        // Fluent glyphs keep the ribbon aligned with Shell Settings without changing accessible names.
        let glyph_font = CreateFontW(
            -scale(11, dpi),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            0,
            0,
            CLEARTYPE_QUALITY.0 as u32,
            0,
            w!("Segoe Fluent Icons"),
        );
        draw_text(
            hdc,
            if id == MINIMIZE {
                "\u{E921}"
            } else {
                "\u{E8BB}"
            },
            body,
            DT_CENTER | DT_SINGLELINE | DT_VCENTER,
            text,
            glyph_font,
        );
        let _ = DeleteObject(glyph_font);
    } else {
        let text_font = font(14, FW_SEMIBOLD.0 as i32, dpi);
        let mut label = [0u16; 128];
        let len = GetWindowTextW(hwnd, &mut label) as usize;
        draw_text(
            hdc,
            &String::from_utf16_lossy(&label[..len]),
            if id == AUTOSTART {
                rect(px(34), 0, width - px(4), height)
            } else {
                body
            },
            flags | if id == AUTOSTART { DT_LEFT } else { DT_CENTER },
            text,
            text_font,
        );
        let _ = DeleteObject(text_font);
    }
    if enabled && state & BST_FOCUS != 0 {
        let _ = DrawFocusRect(hdc, &rect(px(3), px(3), width - px(3), height - px(3)));
    }
    let _ = RestoreDC(hdc, saved);
}

unsafe extern "system" fn button_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    mut flags: usize,
) -> LRESULT {
    let hot = flags & BUTTON_HOT != 0;
    match msg {
        WM_PAINT if wp.0 == 0 => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            paint_button(hwnd, hdc, id, hot);
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        WM_PAINT | WM_PRINTCLIENT | WM_PRINT => {
            paint_button(hwnd, HDC(wp.0 as *mut _), id, hot);
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_RESTORE_BUTTON_REDRAW => {
            if flags & BUTTON_REDRAW_SUSPENDED != 0 {
                let _ = SetWindowSubclass(
                    hwnd,
                    Some(button_proc),
                    id,
                    flags & !BUTTON_REDRAW_SUSPENDED,
                );
                DefSubclassProc(hwnd, WM_SETREDRAW, WPARAM(1), LPARAM(0));
                let _ = InvalidateRect(hwnd, None, false);
            }
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let mut bounds = RECT::default();
            let _ = GetClientRect(hwnd, &mut bounds);
            let x = lp.0 as u16 as i16 as i32;
            let y = (lp.0 >> 16) as u16 as i16 as i32;
            let inside = x >= 0 && y >= 0 && x < bounds.right && y < bounds.bottom;
            if inside != hot {
                if inside {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        ..Default::default()
                    };
                    let _ = TrackMouseEvent(&mut track);
                }
                flags = (flags & !BUTTON_HOT) | usize::from(inside);
                let _ = SetWindowSubclass(hwnd, Some(button_proc), id, flags);
                let _ = InvalidateRect(hwnd, None, false);
            }
            // Native hover animations draw through GetDC, outside our WM_PAINT buffer.
            // Only captured moves belong to the native pressed/drag-cancel state machine.
            if GetCapture() != hwnd {
                return LRESULT(0);
            }
        }
        WM_MOUSELEAVE => {
            if hot {
                let _ = SetWindowSubclass(hwnd, Some(button_proc), id, flags & !BUTTON_HOT);
                let _ = InvalidateRect(hwnd, None, false);
            }
            return LRESULT(0);
        }
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(hwnd, Some(button_proc), id);
        }
        _ => {}
    }
    let changes_visuals = matches!(
        msg,
        WM_MOUSEMOVE
            | WM_LBUTTONDOWN
            | WM_LBUTTONUP
            | WM_LBUTTONDBLCLK
            | WM_KEYDOWN
            | WM_KEYUP
            | WM_CAPTURECHANGED
            | WM_CANCELMODE
            | WM_SETFOCUS
            | WM_KILLFOCUS
            | WM_ENABLE
            | BM_SETSTATE
            | BM_SETCHECK
            | BM_SETSTYLE
            | WM_UPDATEUISTATE
            | WM_SETTEXT
            | WM_THEMECHANGED
            | WM_SYSCOLORCHANGE
    );
    let before = if changes_visuals {
        SendMessageW(hwnd, BM_GETSTATE, WPARAM(0), LPARAM(0))
    } else {
        LRESULT(0)
    };
    let redraw = changes_visuals
        && GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0
        && SetWindowSubclass(hwnd, Some(button_proc), id, flags | BUTTON_REDRAW_SUSPENDED)
            .as_bool();
    if redraw {
        // Retain native BUTTON semantics but defer its synchronous state drawing to our buffer.
        DefSubclassProc(hwnd, WM_SETREDRAW, WPARAM(0), LPARAM(0));
    }
    let result = DefSubclassProc(hwnd, msg, wp, lp);
    if !IsWindow(hwnd).as_bool() {
        return result;
    }
    if redraw {
        SendMessageW(hwnd, WM_RESTORE_BUTTON_REDRAW, WPARAM(0), LPARAM(0));
    }
    if changes_visuals
        && (before != SendMessageW(hwnd, BM_GETSTATE, WPARAM(0), LPARAM(0))
            || matches!(
                msg,
                WM_ENABLE
                    | BM_SETSTYLE
                    | WM_UPDATEUISTATE
                    | WM_SETTEXT
                    | WM_THEMECHANGED
                    | WM_SYSCOLORCHANGE
            ))
    {
        let _ = InvalidateRect(hwnd, None, false);
    }
    result
}

unsafe fn layout_controls(hwnd: HWND, dpi: u32) {
    for (id, x, y, width, height) in CONTROLS
        .into_iter()
        .map(|(id, _, x, y, width, height)| (id, x, y, width, height))
        .chain(INFO_CONTROLS)
    {
        if let Ok(button) = GetDlgItem(hwnd, id as i32) {
            let _ = SetWindowPos(
                button,
                None,
                scale(x, dpi),
                scale(y, dpi),
                scale(width, dpi),
                scale(height, dpi),
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            if INFO_CONTROLS.iter().any(|c| c.0 == id) {
                let text_font = font(
                    if id == INSTALL_PATH_LABEL { 15 } else { 14 },
                    if id == INSTALL_PATH_LABEL {
                        FW_SEMIBOLD
                    } else {
                        FW_NORMAL
                    }
                    .0 as i32,
                    dpi,
                );
                if !text_font.is_invalid() {
                    // The subclass owns only this font, never a caller-supplied WM_SETFONT handle.
                    SendMessageW(button, WM_SETFONT, WPARAM(text_font.0 as usize), LPARAM(1));
                    if !SetWindowSubclass(button, Some(info_proc), id, text_font.0 as usize)
                        .as_bool()
                    {
                        SendMessageW(button, WM_SETFONT, WPARAM(0), LPARAM(0));
                        let _ = DeleteObject(text_font);
                    }
                }
            }
        }
    }
}

unsafe fn window_text(hwnd: HWND) -> String {
    let mut text = vec![0u16; GetWindowTextLengthW(hwnd).max(0) as usize + 1];
    let len = GetWindowTextW(hwnd, &mut text) as usize;
    String::from_utf16_lossy(&text[..len])
}

unsafe fn create_info_controls(hwnd: HWND, instance: HINSTANCE) -> Result<()> {
    let dpi = GetDpiForWindow(hwnd).max(96);
    for (id, x, y, width, height) in INFO_CONTROLS {
        let (class, label, style) = match id {
            INSTALL_PATH_LABEL => (w!("STATIC"), w!("INSTALL FOLDER"), 0),
            STATUS_LABEL => (w!("STATIC"), w!("Status:"), 0),
            // Native edit values preserve literal ampersands that STATIC accessibility names strip.
            _ => (
                w!("EDIT"),
                w!(""),
                (ES_READONLY
                    | if id == STATUS {
                        ES_MULTILINE
                    } else {
                        ES_AUTOHSCROLL
                    }) as u32,
            ),
        };
        let control = CreateWindowExW(
            Default::default(),
            class,
            label,
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
            scale(x, dpi),
            scale(y, dpi),
            scale(width, dpi),
            scale(height, dpi),
            hwnd,
            HMENU(id as *mut _),
            instance,
            None,
        )?;
        if !SetWindowSubclass(control, Some(info_proc), id, 0).as_bool() {
            return Err(windows::core::Error::from_win32())
                .context("Could not style installer information");
        }
    }
    layout_controls(hwnd, dpi);
    Ok(())
}

unsafe extern "system" fn info_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
    id: usize,
    owned_font: usize,
) -> LRESULT {
    match msg {
        WM_PAINT | WM_PRINTCLIENT | WM_PRINT if matches!(id, INSTALL_PATH_LABEL | STATUS_LABEL) => {
            let mut ps = PAINTSTRUCT::default();
            let painting = msg == WM_PAINT && wp.0 == 0;
            let hdc = if painting {
                BeginPaint(hwnd, &mut ps)
            } else {
                HDC(wp.0 as *mut _)
            };
            let saved = SaveDC(hdc);
            let mut bounds = RECT::default();
            let _ = GetClientRect(hwnd, &mut bounds);
            let brush = CreateSolidBrush(SURFACE);
            FillRect(hdc, &bounds, brush);
            let _ = DeleteObject(brush);
            let text_font = HFONT(SendMessageW(hwnd, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as *mut _);
            draw_text(
                hdc,
                &window_text(hwnd),
                bounds,
                DT_LEFT
                    | DT_NOPREFIX
                    | if id == INSTALL_PATH_LABEL {
                        DT_SINGLELINE | DT_VCENTER
                    } else {
                        DT_WORDBREAK
                    },
                info_text_color(id),
                text_font,
            );
            let _ = RestoreDC(hdc, saved);
            if painting {
                let _ = EndPaint(hwnd, &ps);
            }
            LRESULT(0)
        }
        WM_SETFONT => {
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            if owned_font != 0 && owned_font != wp.0 {
                let _ = SetWindowSubclass(hwnd, Some(info_proc), id, 0);
                let _ = DeleteObject(HFONT(owned_font as *mut _));
            }
            result
        }
        WM_ERASEBKGND if matches!(id, INSTALL_PATH_LABEL | STATUS_LABEL) => LRESULT(1),
        WM_NCDESTROY => {
            let _ = RemoveWindowSubclass(hwnd, Some(info_proc), id);
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            if owned_font != 0 {
                let _ = DeleteObject(HFONT(owned_font as *mut _));
            }
            result
        }
        _ => DefSubclassProc(hwnd, msg, wp, lp),
    }
}

fn info_text_color(id: usize) -> COLORREF {
    match id {
        INSTALL_PATH => TEXT,
        INSTALL_PATH_LABEL => ACCENT,
        STATUS
            if STATE
                .lock()
                .unwrap()
                .as_ref()
                .map(|s| s.status_is_error)
                .unwrap_or(false) =>
        {
            ERROR
        }
        _ => TEXT_MUTED,
    }
}

fn wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

unsafe fn draw_text(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    text: &str,
    r: RECT,
    flags: DRAW_TEXT_FORMAT,
    color: COLORREF,
    font: HFONT,
) {
    let saved = SaveDC(hdc);
    let mut corners = [
        POINT {
            x: r.left,
            y: r.top,
        },
        POINT {
            x: r.right,
            y: r.bottom,
        },
    ];
    let _ = LPtoDP(hdc, &mut corners);
    // Select TrueType fonts in device pixels: anisotropic logical font rounding can map to a raster face.
    SetMapMode(hdc, MM_TEXT);
    let _ = SetWindowOrgEx(hdc, 0, 0, None);
    let _ = SetViewportOrgEx(hdc, 0, 0, None);
    let mut w = wide(text);
    let len = w.len().saturating_sub(1);
    let old = SelectObject(hdc, font);
    SetTextColor(hdc, color);
    SetBkMode(hdc, TRANSPARENT);
    let mut rc = rect(corners[0].x, corners[0].y, corners[1].x, corners[1].y);
    windows::Win32::Graphics::Gdi::DrawTextW(hdc, &mut w[..len], &mut rc, flags);
    SelectObject(hdc, old);
    let _ = RestoreDC(hdc, saved);
}

unsafe fn rounded_rect(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    r: RECT,
    color: COLORREF,
    diameter: i32,
) {
    let mut corners = [
        POINT {
            x: r.left,
            y: r.top,
        },
        POINT {
            x: r.right,
            y: r.bottom,
        },
        POINT {
            x: r.left + diameter,
            y: r.top + diameter,
        },
    ];
    let _ = LPtoDP(hdc, &mut corners);
    let saved = SaveDC(hdc);
    SetMapMode(hdc, MM_TEXT);
    let _ = SetWindowOrgEx(hdc, 0, 0, None);
    let _ = SetViewportOrgEx(hdc, 0, 0, None);
    let (left, top) = (corners[0].x, corners[0].y);
    let (width, height) = (corners[1].x - left, corners[1].y - top);
    if width <= 0 || height <= 0 {
        let _ = RestoreDC(hdc, saved);
        return;
    }
    let rx = ((corners[2].x - left).max(0) as f64 / 2.0).min(width as f64 / 2.0);
    let ry = ((corners[2].y - top).max(0) as f64 / 2.0).min(height as f64 / 2.0);
    let brush = CreateSolidBrush(color);
    if rx > 0.0 && ry > 0.0 {
        let (cw, ch) = (rx.ceil() as i32, ry.ceil() as i32);
        FillRect(
            hdc,
            &rect(left + cw, top, left + width - cw, top + height),
            brush,
        );
        FillRect(
            hdc,
            &rect(left, top + ch, left + width, top + height - ch),
            brush,
        );
        // Mirror 4x4 coverage, not GDI RoundRect's asymmetric stroked raster; keep text native.
        for y in 0..ch {
            for x in 0..cw {
                let mut coverage = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let sample_x = x as f64 + (sx as f64 + 0.5) / 4.0;
                        let sample_y = y as f64 + (sy as f64 + 0.5) / 4.0;
                        let dx = (rx - sample_x).max(sample_x - (width as f64 - rx)).max(0.0) / rx;
                        let dy = (ry - sample_y)
                            .max(sample_y - (height as f64 - ry))
                            .max(0.0)
                            / ry;
                        coverage += u32::from(dx * dx + dy * dy <= 1.0);
                    }
                }
                if coverage == 0 {
                    continue;
                }
                let pixels = [
                    (left + x, top + y),
                    (left + width - x - 1, top + y),
                    (left + x, top + height - y - 1),
                    (left + width - x - 1, top + height - y - 1),
                ];
                for (i, &(x, y)) in pixels.iter().enumerate() {
                    if pixels[..i].contains(&(x, y)) {
                        continue;
                    }
                    let mut pixel = color.0;
                    if coverage < 16 {
                        let background = GetPixel(hdc, x, y).0;
                        pixel = 0;
                        for shift in [0, 8, 16] {
                            let foreground = (color.0 >> shift) & 0xff;
                            let background = (background >> shift) & 0xff;
                            pixel |= ((foreground * coverage + background * (16 - coverage) + 8)
                                / 16)
                                << shift;
                        }
                    }
                    let _ = SetPixelV(hdc, x, y, COLORREF(pixel));
                }
            }
        }
    } else {
        FillRect(hdc, &rect(left, top, left + width, top + height), brush);
    }
    let _ = DeleteObject(brush);
    let _ = RestoreDC(hdc, saved);
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    buffered_paint(hwnd, hdc, |dc| paint_window(hwnd, dc));
    let _ = EndPaint(hwnd, &ps);
}

unsafe fn paint_window(hwnd: HWND, hdc: HDC) {
    let mut rc = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc);
    let bg = CreateSolidBrush(BG);
    FillRect(hdc, &rc, bg);
    let _ = DeleteObject(bg);

    let state_guard = STATE.lock().unwrap();
    let st = match state_guard.as_ref() {
        Some(s) => s,
        None => return,
    };

    let dpi = GetDpiForWindow(hwnd).max(96);
    logical_dc(hdc, dpi);

    let font_title = font(28, FW_BOLD.0 as i32, dpi);
    let font_sub = font(14, FW_NORMAL.0 as i32, dpi);
    let font_bold = font(15, FW_SEMIBOLD.0 as i32, dpi);

    let titlebar = CreateSolidBrush(SURFACE);
    FillRect(hdc, &rect(0, 0, WIN_W, TITLE_H), titlebar);
    let _ = DeleteObject(titlebar);
    rounded_rect(hdc, rect(16, 12, 50, 46), ACCENT, 16);
    draw_text(
        hdc,
        "X1",
        rect(16, 12, 50, 46),
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        BG,
        font_bold,
    );
    draw_text(
        hdc,
        if st.uninstall_mode {
            "Uninstall"
        } else {
            "Setup"
        },
        rect(64, 8, 500, 32),
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        TEXT,
        font_bold,
    );
    draw_text(
        hdc,
        "Celestia-X1 Desktop Shell",
        rect(64, 30, 500, 50),
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        TEXT_MUTED,
        font_sub,
    );
    let _ = SetViewportOrgEx(hdc, 0, scale(TITLE_H, GetDpiForWindow(hwnd).max(96)), None);

    // Header accent line + title
    let line = RECT {
        left: 0,
        top: 0,
        right: WIN_W,
        bottom: 4,
    };
    let accent_brush = CreateSolidBrush(ACCENT);
    FillRect(hdc, &line, accent_brush);
    let _ = DeleteObject(accent_brush);
    draw_text(
        hdc,
        if st.uninstall_mode {
            "Celestia-X1 Uninstall"
        } else {
            "Celestia-X1 Setup"
        },
        RECT {
            left: 42,
            top: 32,
            right: 560,
            bottom: 68,
        },
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        TEXT,
        font_title,
    );
    draw_text(
        hdc,
        "Your desktop shell, with a fresh start.",
        RECT {
            left: 42,
            top: 72,
            right: 560,
            bottom: 96,
        },
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        TEXT_MUTED,
        font_sub,
    );

    // Install path card
    rounded_rect(
        hdc,
        RECT {
            left: 42,
            top: 112,
            right: 578,
            bottom: 178,
        },
        SURFACE,
        18,
    );

    // Status card
    rounded_rect(
        hdc,
        RECT {
            left: 42,
            top: 272,
            right: 578,
            bottom: 326,
        },
        SURFACE,
        14,
    );

    draw_text(
        hdc,
        "Per-user install - Requires one UAC approval to register the elevated Win-key helper",
        RECT {
            left: 42,
            top: 458,
            right: 578,
            bottom: 496,
        },
        DT_LEFT | DT_WORDBREAK,
        TEXT_MUTED,
        font_sub,
    );

    let _ = DeleteObject(font_title);
    let _ = DeleteObject(font_sub);
    let _ = DeleteObject(font_bold);
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            let control = HWND(lparam.0 as *mut _);
            let id = GetDlgCtrlID(control) as usize;
            if INFO_CONTROLS.iter().any(|c| c.0 == id) {
                // Readonly EDIT uses CTLCOLORSTATIC, including its internal synchronous redraws.
                let hdc = HDC(wparam.0 as *mut _);
                SetTextColor(hdc, info_text_color(id));
                SetBkColor(hdc, SURFACE);
                SetDCBrushColor(hdc, SURFACE);
                return LRESULT(GetStockObject(DC_BRUSH).0 as isize);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_NCCALCSIZE => LRESULT(0),
        WM_NCHITTEST => {
            let mut bounds = RECT::default();
            let _ = GetWindowRect(hwnd, &mut bounds);
            let x = (lparam.0 as u16 as i16) as i32 - bounds.left;
            let y = ((lparam.0 >> 16) as u16 as i16) as i32 - bounds.top;
            LRESULT(title_hit_test(x, y, GetDpiForWindow(hwnd).max(96)) as isize)
        }
        WM_DPICHANGED => {
            let bounds = &*(lparam.0 as *const RECT);
            let _ = SetWindowPos(
                hwnd,
                None,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            layout_controls(hwnd, GetDpiForWindow(hwnd).max(96));
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == WORK_TIMER => {
            finish_operation(hwnd);
            LRESULT(0)
        }
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        DM_GETDEFID => {
            let g = STATE.lock().unwrap();
            let id = if g.as_ref().map(|s| s.uninstall_mode).unwrap_or(false) {
                UNINSTALL
            } else {
                INSTALL
            };
            LRESULT(((DC_HASDEFID as usize) << 16 | id) as isize)
        }
        WM_CLOSE => {
            if !STATE
                .lock()
                .unwrap()
                .as_ref()
                .map(|s| s.busy)
                .unwrap_or(false)
            {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if CONTROLS.iter().any(|c| c.0 == id) {
                if let Ok(button) = GetDlgItem(hwnd, id as i32) {
                    if lparam.0 == button.0 as isize {
                        // BN_CLICKED is synchronous: restore visibility before workers/repaint/modal loops.
                        SendMessageW(button, WM_RESTORE_BUTTON_REDRAW, WPARAM(0), LPARAM(0));
                    }
                }
            }
            let enabled = {
                let g = STATE.lock().unwrap();
                let Some(s) = g.as_ref() else {
                    return LRESULT(0);
                };
                s.control_enabled(id)
            };
            if !enabled || (wparam.0 >> 16) != 0 {
                return LRESULT(0);
            }
            match id {
                BROWSE => {
                    let dir = {
                        let g = STATE.lock().unwrap();
                        g.as_ref()
                            .map(|s| s.install_dir.clone())
                            .unwrap_or_else(default_install_dir)
                    };
                    start_operation(hwnd, "Choosing install folder...", move || {
                        WorkerResult::Browse(pick_folder_via_dialog(&dir))
                    });
                }
                AUTOSTART => {
                    if let Some(s) = STATE.lock().unwrap().as_mut() {
                        s.autostart = !s.autostart;
                    }
                }
                INSTALL => start_install(hwnd),
                UNINSTALL => {
                    let choice = MessageBoxW(
                        hwnd,
                        w!("Uninstall Celestia-X1 and keep your settings?"),
                        w!("Celestia-X1 Setup"),
                        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                    );
                    if choice == IDYES {
                        start_uninstall(hwnd);
                    }
                }
                MINIMIZE => {
                    let _ = ShowWindow(hwnd, SW_MINIMIZE);
                }
                EXIT | CLOSE => {
                    SendMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn repaint_now(hwnd: HWND) {
    unsafe {
        let (busy, uninstall_mode, enabled, path, status) = {
            let g = STATE.lock().unwrap();
            let Some(s) = g.as_ref() else { return };
            (
                s.busy,
                s.uninstall_mode,
                CONTROLS.map(|(id, ..)| (id, s.control_enabled(id))),
                s.install_dir.to_string_lossy().into_owned(),
                if s.status.is_empty() {
                    "Ready to install.".into()
                } else {
                    s.status.clone()
                },
            )
        };
        // Keep full native text available to MSAA/UIA even when its painted form is clipped.
        for (id, text) in [(INSTALL_PATH, path), (STATUS, status)] {
            if let Ok(control) = GetDlgItem(hwnd, id as i32) {
                if window_text(control) != text {
                    let text = wide(&text);
                    if SetWindowTextW(control, windows::core::PCWSTR(text.as_ptr())).is_ok() {
                        NotifyWinEvent(
                            EVENT_OBJECT_VALUECHANGE,
                            control,
                            OBJID_CLIENT.0,
                            CHILDID_SELF as i32,
                        );
                        if id == STATUS {
                            NotifyWinEvent(
                                EVENT_OBJECT_LIVEREGIONCHANGED,
                                control,
                                OBJID_CLIENT.0,
                                CHILDID_SELF as i32,
                            );
                        }
                    }
                }
                let _ = InvalidateRect(control, None, false);
            }
        }
        for (id, enabled) in enabled {
            if let Ok(control) = GetDlgItem(hwnd, id as i32) {
                let _ = EnableWindow(control, enabled);
            }
        }
        let menu = GetSystemMenu(hwnd, false);
        let _ = EnableMenuItem(
            menu,
            SC_CLOSE,
            MF_BYCOMMAND | if busy { MF_GRAYED } else { MF_ENABLED },
        );
        let _ = DrawMenuBar(hwnd);
        if busy && !IsWindowEnabled(GetFocus()).as_bool() {
            if let Ok(button) = GetDlgItem(hwnd, MINIMIZE as i32) {
                let _ = SetFocus(button);
            }
        }
        if !busy && (GetFocus().is_invalid() || GetFocus() == hwnd) {
            if let Ok(button) = GetDlgItem(
                hwnd,
                if uninstall_mode { UNINSTALL } else { INSTALL } as i32,
            ) {
                let _ = SetFocus(button);
            }
        }
        let _ = InvalidateRect(hwnd, None, false);
        let _ = UpdateWindow(hwnd);
    }
}

fn start_install(hwnd: HWND) {
    let (dir, autostart, sandbox) = {
        let g = STATE.lock().unwrap();
        let Some(s) = g.as_ref() else { return };
        (s.install_dir.clone(), s.autostart, s.sandbox_root.clone())
    };
    start_operation(hwnd, "Installing...", move || {
        WorkerResult::Complete(
            run_install(
                &default_source_dir(),
                &dir,
                autostart,
                true,
                sandbox.as_deref(),
                false,
            )
            .map(|()| format!("Installed to {}", dir.display()))
            .map_err(|e| anyhow::anyhow!("Install failed: {e}")),
        )
    });
}

fn start_uninstall(hwnd: HWND) {
    let sandbox = {
        let g = STATE.lock().unwrap();
        let Some(s) = g.as_ref() else { return };
        s.sandbox_root.clone()
    };
    start_operation(hwnd, "Uninstalling...", move || {
        WorkerResult::Complete(
            run_uninstall("app-only", sandbox.as_deref())
                .map(|()| "Uninstalled. Configuration was kept.".into())
                .map_err(|e| anyhow::anyhow!("Uninstall failed: {e}")),
        )
    });
}

fn start_operation(
    hwnd: HWND,
    status: &str,
    operation: impl FnOnce() -> WorkerResult + Send + 'static,
) {
    {
        let mut g = STATE.lock().unwrap();
        let Some(s) = g.as_mut() else { return };
        if s.busy {
            return;
        }
        // Start notification first: no operation may run if the UI cannot observe its completion.
        if unsafe { SetTimer(hwnd, WORK_TIMER, 50, None) } == 0 {
            s.status = "Could not start the operation completion timer.".into();
            s.status_is_error = true;
        } else {
            match std::thread::Builder::new()
                .name("installer-operation".into())
                .spawn(operation)
            {
                Ok(worker) => {
                    s.worker = Some(worker);
                    s.busy = true;
                    s.status = status.into();
                    s.status_is_error = false;
                }
                Err(error) => {
                    unsafe {
                        let _ = KillTimer(hwnd, WORK_TIMER);
                    }
                    s.status = format!("Could not start the operation: {error}");
                    s.status_is_error = true;
                }
            }
        }
    }
    repaint_now(hwnd);
}

fn finish_operation(hwnd: HWND) {
    let worker = {
        let mut g = STATE.lock().unwrap();
        let Some(s) = g.as_mut() else { return };
        if !s
            .worker
            .as_ref()
            .map(|worker| worker.is_finished())
            .unwrap_or(false)
        {
            return;
        }
        s.worker.take().unwrap()
    };
    let result = worker.join().unwrap_or_else(|_| {
        WorkerResult::Complete(Err(anyhow::anyhow!(
            "Operation worker stopped unexpectedly. Check the installation before retrying."
        )))
    });
    unsafe {
        let _ = KillTimer(hwnd, WORK_TIMER);
    }
    if let Some(s) = STATE.lock().unwrap().as_mut() {
        s.busy = false;
        s.status_is_error = false;
        match result {
            WorkerResult::Browse(picked) => {
                if let Some(dir) = picked {
                    s.install_dir = dir;
                }
                s.status.clear();
            }
            WorkerResult::Complete(Ok(status)) => s.status = status,
            WorkerResult::Complete(Err(error)) => {
                s.status = error.to_string();
                s.status_is_error = true;
            }
        }
    }
    repaint_now(hwnd);
}

fn default_source_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    if exe_dir.join("bundle").join("Celestia-X1.exe").exists() {
        exe_dir.join("bundle")
    } else {
        exe_dir
    }
}

pub fn run_gui(sandbox_root: Option<&Path>, uninstall_mode: bool) -> Result<()> {
    let manifest: Option<InstallManifest> = if uninstall_mode {
        std::fs::read_to_string(backup_manifest_path(sandbox_root))
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    } else {
        None
    };
    *STATE.lock().unwrap() = Some(AppState {
        install_dir: manifest
            .map(|m| PathBuf::from(m.install_dir))
            .unwrap_or_else(|| {
                sandbox_root
                    .map(|sb| sb.join("InstalledApp"))
                    .unwrap_or_else(default_install_dir)
            }),
        autostart: false,
        status: if uninstall_mode {
            "Choose Uninstall to remove Celestia-X1 (configuration is kept).".into()
        } else {
            String::new()
        },
        status_is_error: false,
        busy: false,
        sandbox_root: sandbox_root.map(Path::to_path_buf),
        uninstall_mode,
        worker: None,
    });
    unsafe {
        let _dpi_context = DpiContext(SetThreadDpiAwarenessContext(
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
        ));
        let instance = GetModuleHandleW(None)?;
        let class_name = w!("CelestiaX1SetupGui");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: class_name,
            ..Default::default()
        };
        if RegisterClassExW(&wc) == 0 {
            return Err(windows::core::Error::from_win32().into());
        }
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let dpi = GetDpiForSystem().max(96);
        let width = scale(WIN_W, dpi);
        let height = scale(WIN_H + TITLE_H, dpi);
        let hwnd = CreateWindowExW(
            Default::default(),
            class_name,
            if uninstall_mode {
                w!("Celestia-X1 Uninstall")
            } else {
                w!("Celestia-X1 Setup")
            },
            style,
            (screen_w - width) / 2,
            (screen_h - height) / 2,
            width,
            height,
            None,
            None,
            HINSTANCE::from(instance),
            None,
        )?;
        let dark = 1u32;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as _,
            std::mem::size_of_val(&dark) as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &DWMWCP_ROUND as *const _ as _,
            std::mem::size_of_val(&DWMWCP_ROUND) as u32,
        );
        for (id, label, x, y, width, height) in CONTROLS {
            let button_style = if id == AUTOSTART {
                BS_AUTOCHECKBOX
            } else if id == if uninstall_mode { UNINSTALL } else { INSTALL } {
                BS_DEFPUSHBUTTON
            } else {
                BS_PUSHBUTTON
            };
            let label = wide(label);
            let button = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                windows::core::PCWSTR(label.as_ptr()),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(button_style as u32),
                scale(x, dpi),
                scale(y, dpi),
                scale(width, dpi),
                scale(height, dpi),
                hwnd,
                HMENU(id as *mut _),
                HINSTANCE::from(instance),
                None,
            )?;
            if !SetWindowSubclass(button, Some(button_proc), id, 0).as_bool() {
                let error = windows::core::Error::from_win32();
                let _ = DestroyWindow(hwnd);
                return Err(error).context("Could not style installer control");
            }
        }
        if let Err(error) = create_info_controls(hwnd, HINSTANCE::from(instance)) {
            let _ = DestroyWindow(hwnd);
            return Err(error);
        }
        repaint_now(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let _ = SetFocus(GetDlgItem(
            hwnd,
            if uninstall_mode { UNINSTALL } else { AUTOSTART } as i32,
        )?);
        let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
        loop {
            let result = GetMessageW(&mut msg, None, 0, 0).0;
            if result == -1 {
                let error = windows::core::Error::from_win32();
                let worker = STATE.lock().unwrap().as_mut().and_then(|s| s.worker.take());
                // A fatal UI error must not terminate an in-flight transaction.
                if let Some(worker) = worker {
                    let _ = worker.join();
                }
                let _ = DestroyWindow(hwnd);
                return Err(error).context("Installer message loop failed");
            }
            if result == 0 {
                break;
            }
            if IsDialogMessageW(hwnd, &msg).as_bool() {
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, GdiFlush, GetBkColor, GetObjectW,
        GetTextColor, GetTextFaceW, GetTextMetricsW, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        DIB_RGB_COLORS, HBITMAP, LOGFONTW, TEXTMETRICW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongW, GWL_STYLE, WM_CHAR, WM_SETTEXT};

    struct Dib {
        dc: HDC,
        bitmap: HBITMAP,
        previous: windows::Win32::Graphics::Gdi::HGDIOBJ,
        pixels: *mut u32,
    }

    impl Dib {
        unsafe fn new() -> Self {
            let dc = CreateCompatibleDC(None);
            assert!(!dc.is_invalid());
            let mut pixels = std::ptr::null_mut();
            let bitmap = CreateDIBSection(
                dc,
                &BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: 1240,
                        biHeight: -120,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DIB_RGB_COLORS,
                &mut pixels,
                None,
                0,
            )
            .unwrap();
            let previous = SelectObject(dc, bitmap);
            Self {
                dc,
                bitmap,
                previous,
                pixels: pixels.cast(),
            }
        }

        unsafe fn pixels(&mut self) -> &mut [u32] {
            assert!(GdiFlush().as_bool());
            std::slice::from_raw_parts_mut(self.pixels, 1240 * 120)
        }

        unsafe fn assert_surface(&mut self, width: usize, height: usize, context: &str) {
            let surface = ((SURFACE.0 & 0xff) << 16) | (SURFACE.0 & 0xff00) | (SURFACE.0 >> 16);
            let pixels = self.pixels();
            let mut ink = 0;
            for y in 0..height {
                for x in 0..width {
                    let pixel = pixels[y * 1240 + x] & 0xffffff;
                    assert_ne!(
                        pixel, 0xffffff,
                        "white native fallback at {x},{y}: {context}"
                    );
                    if pixel != surface {
                        ink += 1;
                    }
                }
            }
            assert!(ink > 10, "text was not drawn: {context}");
            assert_eq!(pixels[(height - 1) * 1240 + width - 1] & 0xffffff, surface);
        }
    }

    impl Drop for Dib {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.previous);
                let _ = DeleteObject(self.bitmap);
                let _ = DeleteDC(self.dc);
            }
        }
    }

    #[test]
    fn rounded_shapes_have_blended_symmetric_edges_at_fractional_dpi() {
        unsafe {
            let mut dib = Dib::new();
            for dpi in [96, 120, 144, 192, 240] {
                for (width, height, diameter) in [
                    (34, 34, 16),
                    (32, 28, 14),
                    (20, 20, 6),
                    (9, 9, 32),
                    (34, 34, 0),
                    (0, 34, 16),
                ] {
                    dib.pixels().fill(0);
                    let saved = SaveDC(dib.dc);
                    logical_dc(dib.dc, dpi);
                    let _ = SetViewportOrgEx(dib.dc, 7, 5, None);
                    rounded_rect(
                        dib.dc,
                        rect(0, 0, width, height),
                        COLORREF(0xffffff),
                        diameter,
                    );
                    let _ = RestoreDC(dib.dc, saved);
                    let pixels = dib.pixels();
                    let (width, height) = (scale(width, dpi) as usize, scale(height, dpi) as usize);
                    let mut blended = 0;
                    for y in 0..height {
                        for x in 0..width {
                            let pixel = pixels[(y + 5) * 1240 + x + 7] & 0xffffff;
                            if pixel != 0 && pixel != 0xffffff {
                                blended += 1;
                            }
                            assert_eq!(
                                pixel,
                                pixels[(y + 5) * 1240 + 7 + width - x - 1] & 0xffffff,
                                "horizontal symmetry at {dpi} DPI: {x},{y}"
                            );
                            assert_eq!(
                                pixel,
                                pixels[(height - y - 1 + 5) * 1240 + x + 7] & 0xffffff,
                                "vertical symmetry at {dpi} DPI: {x},{y}"
                            );
                        }
                    }
                    if diameter > 0 && width > 0 {
                        assert!(blended >= 4, "no antialiased corner coverage at {dpi} DPI");
                    } else {
                        assert_eq!(blended, 0);
                    }
                    assert_eq!(pixels[0], 0, "shape escaped its device-pixel bounds");
                }
            }
        }
    }

    static BUTTON_MESSAGES: Mutex<Vec<(u32, bool)>> = Mutex::new(Vec::new());

    unsafe extern "system" fn native_button_probe(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        if matches!(
            msg,
            WM_MOUSEMOVE | BM_SETSTATE | BM_SETCHECK | WM_KEYDOWN | WM_KEYUP
        ) {
            BUTTON_MESSAGES.lock().unwrap().push((
                msg,
                GetWindowLongW(hwnd, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0,
            ));
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }

    #[test]
    fn buffered_buttons_preserve_native_input_and_hover_transitions() {
        use windows::core::Interface;
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::UI::Accessibility::{
            AccessibleObjectFromWindow, IAccessible, ROLE_SYSTEM_CHECKBUTTON,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            UnregisterClassW, BM_CLICK, STATE_SYSTEM_CHECKED, SW_HIDE,
        };
        unsafe extern "system" fn test_proc(
            hwnd: HWND,
            msg: u32,
            wp: WPARAM,
            lp: LPARAM,
        ) -> LRESULT {
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let instance = GetModuleHandleW(None).unwrap();
            let name = w!("CelestiaInstallerButtonPaintSelfCheck");
            assert_ne!(
                RegisterClassExW(&WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(test_proc),
                    hInstance: instance.into(),
                    lpszClassName: name,
                    ..Default::default()
                }),
                0
            );
            // No installer WndProc: even synthetic clicks cannot invoke install/uninstall/UAC.
            let hwnd = CreateWindowExW(
                Default::default(),
                name,
                w!("Hidden painting test"),
                WS_CAPTION,
                0,
                0,
                WIN_W,
                WIN_H + TITLE_H,
                None,
                None,
                HINSTANCE::from(instance),
                None,
            )
            .unwrap();
            let mut dib = Dib::new();
            assert!(PaintBuffer::new(dib.dc, 0, 30).is_none());
            assert!(PaintBuffer::new(dib.dc, 30, -1).is_none());
            for (id, label, x, y, width, height) in CONTROLS {
                let label = wide(label);
                let button = CreateWindowExW(
                    Default::default(),
                    w!("BUTTON"),
                    windows::core::PCWSTR(label.as_ptr()),
                    WS_CHILD
                        | WS_VISIBLE
                        | WS_TABSTOP
                        | WINDOW_STYLE(if id == AUTOSTART {
                            BS_AUTOCHECKBOX
                        } else {
                            BS_PUSHBUTTON
                        } as u32),
                    x,
                    y,
                    width,
                    height,
                    hwnd,
                    HMENU(id as *mut _),
                    HINSTANCE::from(instance),
                    None,
                )
                .unwrap();
                assert!(SetWindowSubclass(button, Some(native_button_probe), id, 0).as_bool());
                assert!(SetWindowSubclass(button, Some(button_proc), id, 0).as_bool());
                BUTTON_MESSAGES.lock().unwrap().clear();
                for (msg, position, hot) in [
                    (WM_MOUSEMOVE, (3 << 16) | 3, true),
                    (WM_MOUSEMOVE, (4 << 16) | 4, true),
                    (WM_MOUSELEAVE, 0, false),
                ] {
                    SendMessageW(button, msg, WPARAM(0), LPARAM(position));
                    dib.pixels().fill(0xffffff);
                    SendMessageW(button, WM_PRINTCLIENT, WPARAM(dib.dc.0 as usize), LPARAM(0));
                    let actual = dib.pixels().to_vec();
                    dib.pixels().fill(0xffffff);
                    paint_button(button, dib.dc, id, hot);
                    assert_eq!(dib.pixels(), actual, "incorrect hover state for {id}");
                }
                assert!(
                    BUTTON_MESSAGES.lock().unwrap().is_empty(),
                    "native hover animation was reached"
                );
                SendMessageW(button, BM_SETSTATE, WPARAM(1), LPARAM(0));
                assert_ne!(
                    SendMessageW(button, BM_GETSTATE, WPARAM(0), LPARAM(0)).0 as u32 & BST_PUSHED,
                    0
                );
                SendMessageW(button, BM_SETSTATE, WPARAM(0), LPARAM(0));
                SendMessageW(button, WM_LBUTTONDOWN, WPARAM(1), LPARAM((3 << 16) | 3));
                assert_eq!(GetCapture(), button, "native button lost mouse capture");
                SendMessageW(
                    button,
                    WM_MOUSEMOVE,
                    WPARAM(1),
                    LPARAM(0xffffffffu32 as isize),
                );
                assert_eq!(
                    SendMessageW(button, BM_GETSTATE, WPARAM(0), LPARAM(0)).0 as u32 & BST_PUSHED,
                    0,
                    "dragging out did not cancel the pressed state"
                );
                SendMessageW(
                    button,
                    WM_LBUTTONUP,
                    WPARAM(0),
                    LPARAM(0xffffffffu32 as isize),
                );
                if id == AUTOSTART {
                    assert_eq!(
                        SendMessageW(button, BM_GETCHECK, WPARAM(0), LPARAM(0)).0,
                        0,
                        "drag-cancel toggled the checkbox"
                    );
                    SendMessageW(button, BM_CLICK, WPARAM(0), LPARAM(0));
                    assert_eq!(SendMessageW(button, BM_GETCHECK, WPARAM(0), LPARAM(0)).0, 1);
                    let mut object = std::ptr::null_mut();
                    AccessibleObjectFromWindow(
                        button,
                        OBJID_CLIENT.0 as u32,
                        &IAccessible::IID,
                        &mut object,
                    )
                    .unwrap();
                    let accessible = IAccessible::from_raw(object);
                    let child = windows::core::VARIANT::from(CHILDID_SELF as i32);
                    assert_eq!(
                        u32::try_from(&accessible.get_accRole(&child).unwrap()).unwrap(),
                        ROLE_SYSTEM_CHECKBUTTON
                    );
                    assert_ne!(
                        u32::try_from(&accessible.get_accState(&child).unwrap()).unwrap()
                            & STATE_SYSTEM_CHECKED,
                        0
                    );
                    assert_eq!(
                        accessible.get_accName(&child).unwrap().to_string(),
                        "Start Celestia-X1 automatically when Windows starts"
                    );
                    SendMessageW(button, WM_KEYDOWN, WPARAM(0x20), LPARAM(0));
                    SendMessageW(button, WM_KEYUP, WPARAM(0x20), LPARAM(0));
                    assert_eq!(
                        SendMessageW(button, BM_GETCHECK, WPARAM(0), LPARAM(0)).0,
                        0,
                        "Space no longer toggles the native checkbox"
                    );
                }
                assert!(
                    BUTTON_MESSAGES
                        .lock()
                        .unwrap()
                        .iter()
                        .all(|&(_, visible)| !visible),
                    "native synchronous state drawing was not deferred"
                );
                assert_ne!(
                    GetWindowLongW(button, GWL_STYLE) as u32 & WS_VISIBLE.0,
                    0,
                    "redraw guard hid {id}"
                );
                let _ = ShowWindow(button, SW_HIDE);
                SendMessageW(button, WM_RESTORE_BUTTON_REDRAW, WPARAM(0), LPARAM(0));
                SendMessageW(button, BM_SETSTATE, WPARAM(1), LPARAM(0));
                SendMessageW(button, BM_SETSTATE, WPARAM(0), LPARAM(0));
                assert_eq!(
                    GetWindowLongW(button, GWL_STYLE) as u32 & WS_VISIBLE.0,
                    0,
                    "redraw guard showed a hidden button"
                );
                let _ = ShowWindow(button, SW_SHOW);
                for dpi in [96, 120, 144, 192] {
                    let _ = SetWindowPos(
                        button,
                        None,
                        x,
                        y,
                        scale(width, dpi),
                        scale(height, dpi),
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    for hot in [false, true] {
                        dib.pixels().fill(0xffffff);
                        paint_button(button, dib.dc, id, hot);
                        let buffered = dib.pixels().to_vec();
                        dib.pixels().fill(0xffffff);
                        draw_button(button, dib.dc, id, hot);
                        assert_eq!(
                            dib.pixels(),
                            buffered,
                            "buffer changed final button pixels for {id} at {dpi} DPI"
                        );
                        assert_ne!(
                            dib.pixels()[0] & 0xffffff,
                            0xffffff,
                            "background was not painted"
                        );
                    }
                }
                DestroyWindow(button).unwrap();
            }
            DestroyWindow(hwnd).unwrap();
            UnregisterClassW(name, HINSTANCE::from(instance)).unwrap();
            CoUninitialize();
        }
    }

    unsafe fn assert_font(dc: HDC, text_font: HFONT, height: i32, dpi: u32) {
        let previous = SelectObject(dc, text_font);
        let mut face = [0u16; 64];
        let length = GetTextFaceW(dc, Some(&mut face));
        assert!(length > 0);
        assert_eq!(
            String::from_utf16_lossy(&face[..length as usize]).trim_end_matches('\0'),
            "Segoe UI"
        );
        let mut metrics = TEXTMETRICW::default();
        assert!(GetTextMetricsW(dc, &mut metrics).as_bool());
        assert_eq!(
            metrics.tmHeight - metrics.tmInternalLeading,
            scale(height, dpi)
        );
        assert_ne!(metrics.tmPitchAndFamily.0 & 4, 0, "not a TrueType face");
        let mut requested = LOGFONTW::default();
        assert_eq!(
            GetObjectW(
                text_font,
                std::mem::size_of_val(&requested) as i32,
                Some((&mut requested as *mut LOGFONTW).cast())
            ),
            std::mem::size_of_val(&requested) as i32
        );
        assert_eq!(requested.lfQuality, CLEARTYPE_QUALITY);
        assert_eq!(requested.lfHeight, -scale(height, dpi));
        SelectObject(dc, previous);
    }

    static NATIVE_INFO_MESSAGES: Mutex<Vec<(u32, usize, isize)>> = Mutex::new(Vec::new());
    const EM_GETSEL: u32 = 0x00B0;
    const EM_SETSEL: u32 = 0x00B1;
    const EM_LINESCROLL: u32 = 0x00B6;
    const EM_SCROLLCARET: u32 = 0x00B7;
    const EM_GETFIRSTVISIBLELINE: u32 = 0x00CE;

    unsafe extern "system" fn native_info_probe(
        hwnd: HWND,
        msg: u32,
        wp: WPARAM,
        lp: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        if matches!(
            msg,
            WM_PAINT
                | WM_PRINT
                | WM_PRINTCLIENT
                | WM_ERASEBKGND
                | WM_SETFONT
                | WM_SETTEXT
                | WM_ENABLE
                | EM_SETSEL
                | EM_LINESCROLL
                | EM_SCROLLCARET
        ) {
            NATIVE_INFO_MESSAGES.lock().unwrap().push((msg, wp.0, lp.0));
        }
        DefSubclassProc(hwnd, msg, wp, lp)
    }

    unsafe fn assert_native_edit(control: HWND, id: usize, dc: HDC, text_font: HFONT) {
        let style = GetWindowLongW(control, GWL_STYLE);
        assert_ne!(style & ES_READONLY, 0);
        assert!(IsWindowEnabled(control).as_bool());
        if id == INSTALL_PATH {
            assert_ne!(style & ES_AUTOHSCROLL, 0);
        }
        // Put the probe below the production subclass, so swallowed messages cannot pass this check.
        assert!(RemoveWindowSubclass(control, Some(info_proc), id).as_bool());
        assert!(SetWindowSubclass(control, Some(native_info_probe), id, 0).as_bool());
        assert!(SetWindowSubclass(control, Some(info_proc), id, text_font.0 as usize).as_bool());
        NATIVE_INFO_MESSAGES.lock().unwrap().clear();
        SendMessageW(control, WM_SETFONT, WPARAM(text_font.0 as usize), LPARAM(1));
        SendMessageW(control, WM_ENABLE, WPARAM(1), LPARAM(0));
        let previous = window_text(control);
        let text = if id == INSTALL_PATH {
            format!(
                "C:\\Selectable & scrollable\\{}",
                "long-folder\\".repeat(60)
            )
        } else {
            (0..30)
                .map(|line| format!("Status line {line} & details\r\n"))
                .collect::<String>()
        };
        let value = wide(&text);
        SetWindowTextW(control, windows::core::PCWSTR(value.as_ptr())).unwrap();
        let start = if id == INSTALL_PATH {
            text.len() - 8
        } else {
            2
        };
        let end = start + 5;
        SendMessageW(control, EM_SETSEL, WPARAM(start), LPARAM(end as isize));
        if id == INSTALL_PATH {
            SendMessageW(control, EM_SCROLLCARET, WPARAM(0), LPARAM(0));
        } else {
            SendMessageW(control, EM_LINESCROLL, WPARAM(0), LPARAM(5));
        }
        let scroll = SendMessageW(control, EM_GETFIRSTVISIBLELINE, WPARAM(0), LPARAM(0));
        if id == STATUS {
            assert!(scroll.0 > 0, "native multiline EDIT did not scroll");
        }
        let mut selection_start = 0u32;
        let mut selection_end = 0u32;
        // Hidden EDIT may not rasterize to a supplied DC; verify forwarding and native state, not synthetic ink.
        for message in [WM_PAINT, WM_PRINTCLIENT, WM_PRINT, WM_ERASEBKGND] {
            let saved = SaveDC(dc);
            SendMessageW(control, message, WPARAM(dc.0 as usize), LPARAM(0));
            let _ = RestoreDC(dc, saved);
            SendMessageW(
                control,
                EM_GETSEL,
                WPARAM((&mut selection_start as *mut u32) as usize),
                LPARAM((&mut selection_end as *mut u32) as isize),
            );
            assert_eq!(
                (selection_start as usize, selection_end as usize),
                (start, end)
            );
            assert_eq!(
                SendMessageW(control, EM_GETFIRSTVISIBLELINE, WPARAM(0), LPARAM(0)),
                scroll
            );
        }
        SendMessageW(control, WM_CHAR, WPARAM('x' as usize), LPARAM(0));
        assert_eq!(
            window_text(control),
            text,
            "readonly EDIT accepted user text"
        );
        let messages = NATIVE_INFO_MESSAGES.lock().unwrap();
        assert!(messages.contains(&(EM_SETSEL, start, end as isize)));
        assert!(messages.contains(&if id == INSTALL_PATH {
            (EM_SCROLLCARET, 0, 0)
        } else {
            (EM_LINESCROLL, 0, 5)
        }));
        for expected in [
            (WM_SETFONT, text_font.0 as usize, 1),
            (WM_ENABLE, 1, 0),
            (WM_SETTEXT, 0, value.as_ptr() as isize),
            (WM_PAINT, dc.0 as usize, 0),
            (WM_PRINTCLIENT, dc.0 as usize, 0),
            (WM_PRINT, dc.0 as usize, 0),
            (WM_ERASEBKGND, dc.0 as usize, 0),
        ] {
            assert!(
                messages.contains(&expected),
                "EDIT message was intercepted: {expected:?}"
            );
        }
        drop(messages);
        assert!(RemoveWindowSubclass(control, Some(native_info_probe), id).as_bool());
        let previous = wide(&previous);
        SetWindowTextW(control, windows::core::PCWSTR(previous.as_ptr())).unwrap();
    }

    unsafe fn assert_hidden_paint(hwnd: HWND) {
        let mut dib = Dib::new();
        for dpi in [96, 144, 192] {
            for (height, weight) in [
                (14, FW_NORMAL),
                (14, FW_SEMIBOLD),
                (15, FW_SEMIBOLD),
                (16, FW_BOLD),
                (28, FW_BOLD),
            ] {
                let text_font = font(height, weight.0 as i32, dpi);
                assert_font(dib.dc, text_font, height, dpi);
                dib.pixels().fill(0);
                let saved = SaveDC(dib.dc);
                logical_dc(dib.dc, dpi);
                let _ = SetViewportOrgEx(dib.dc, 17, 9, None);
                draw_text(
                    dib.dc,
                    "Segoe UI & Celestia-X1",
                    rect(4, 5, 500, 50),
                    DT_LEFT | DT_SINGLELINE | DT_NOPREFIX,
                    TEXT,
                    text_font,
                );
                let _ = RestoreDC(dib.dc, saved);
                let transformed = dib.pixels().to_vec();
                dib.pixels().fill(0);
                draw_text(
                    dib.dc,
                    "Segoe UI & Celestia-X1",
                    rect(
                        17 + scale(4, dpi),
                        9 + scale(5, dpi),
                        17 + scale(500, dpi),
                        9 + scale(50, dpi),
                    ),
                    DT_LEFT | DT_SINGLELINE | DT_NOPREFIX,
                    TEXT,
                    text_font,
                );
                assert!(dib.pixels().iter().any(|p| *p != 0), "blank font rendering");
                let text_pixel = ((TEXT.0 & 0xff) << 16) | (TEXT.0 & 0xff00) | (TEXT.0 >> 16);
                assert!(
                    dib.pixels().iter().any(|p| {
                        let rgb = p & 0xffffff;
                        rgb != 0 && rgb != text_pixel
                    }),
                    "no antialiased text pixels at {dpi} DPI"
                );
                assert_eq!(
                    dib.pixels(),
                    transformed,
                    "logical text differs from device-pixel rendering at {dpi} DPI"
                );
                assert!(DeleteObject(text_font).as_bool());
            }
            layout_controls(hwnd, dpi);
            for (id, _, _, width, height) in INFO_CONTROLS {
                let control = GetDlgItem(hwnd, id as i32).unwrap();
                let text_font =
                    HFONT(SendMessageW(control, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as *mut _);
                assert_font(
                    dib.dc,
                    text_font,
                    if id == INSTALL_PATH_LABEL { 15 } else { 14 },
                    dpi,
                );
                for error in [false, true] {
                    STATE.lock().unwrap().as_mut().unwrap().status_is_error = error;
                    for message in [WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC] {
                        let brush = SendMessageW(
                            hwnd,
                            message,
                            WPARAM(dib.dc.0 as usize),
                            LPARAM(control.0 as isize),
                        );
                        assert_ne!(brush.0, 0);
                        assert_eq!(GetBkColor(dib.dc), SURFACE);
                        assert_eq!(GetTextColor(dib.dc), info_text_color(id));
                        dib.pixels().fill(0xffffff);
                        FillRect(
                            dib.dc,
                            &rect(0, 0, 1, 1),
                            windows::Win32::Graphics::Gdi::HBRUSH(brush.0 as *mut _),
                        );
                        assert_eq!(dib.pixels()[0] & 0xffffff, 0x252a30);
                    }
                    if matches!(id, INSTALL_PATH | STATUS) {
                        assert_native_edit(control, id, dib.dc, text_font);
                        continue;
                    }
                    for native in [false, true] {
                        if native {
                            assert!(RemoveWindowSubclass(control, Some(info_proc), id).as_bool());
                        }
                        for &message in if native {
                            &[WM_PRINTCLIENT, WM_PRINT][..]
                        } else {
                            &[WM_PAINT, WM_PRINTCLIENT, WM_PRINT][..]
                        } {
                            dib.pixels().fill(0xffffff);
                            let saved = SaveDC(dib.dc);
                            SendMessageW(
                                control,
                                WM_SETFONT,
                                WPARAM(text_font.0 as usize),
                                LPARAM(1),
                            );
                            let value = wide(&window_text(control));
                            SetWindowTextW(control, windows::core::PCWSTR(value.as_ptr())).unwrap();
                            let _ = InvalidateRect(control, None, true);
                            SendMessageW(
                                control,
                                message,
                                WPARAM(dib.dc.0 as usize),
                                LPARAM(
                                    (windows::Win32::UI::WindowsAndMessaging::PRF_CLIENT
                                        | windows::Win32::UI::WindowsAndMessaging::PRF_ERASEBKGND)
                                        as isize,
                                ),
                            );
                            let _ = RestoreDC(dib.dc, saved);
                            dib.assert_surface(scale(width, dpi) as usize, scale(height, dpi) as usize, &format!("id={id} native={native} message={message:#x} dpi={dpi} error={error}"));
                        }
                        if native {
                            assert!(SetWindowSubclass(
                                control,
                                Some(info_proc),
                                id,
                                text_font.0 as usize
                            )
                            .as_bool());
                        }
                    }
                }
            }
        }
        STATE.lock().unwrap().as_mut().unwrap().status_is_error = false;
        let path = GetDlgItem(hwnd, INSTALL_PATH as i32).unwrap();
        let caller_font = font(15, FW_NORMAL.0 as i32, 96);
        SendMessageW(path, WM_SETFONT, WPARAM(caller_font.0 as usize), LPARAM(1));
        assert_eq!(
            SendMessageW(path, WM_GETFONT, WPARAM(0), LPARAM(0)).0,
            caller_font.0 as isize
        );
        layout_controls(hwnd, GetDpiForWindow(hwnd).max(96));
        // Replacing a caller-supplied font must not delete an object owned by the caller.
        assert_font(dib.dc, caller_font, 15, 96);
        assert!(DeleteObject(caller_font).as_bool());
    }

    static ACCESSIBILITY_EVENTS: Mutex<Vec<(u32, isize, i32, i32)>> = Mutex::new(Vec::new());

    unsafe extern "system" fn accessibility_event(
        _: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
        event: u32,
        hwnd: HWND,
        object: i32,
        child: i32,
        _: u32,
        _: u32,
    ) {
        ACCESSIBILITY_EVENTS
            .lock()
            .unwrap()
            .push((event, hwnd.0 as isize, object, child));
    }

    unsafe fn assert_info_text(hwnd: HWND, id: usize, expected: &str) {
        use windows::core::Interface;
        use windows::Win32::UI::Accessibility::{AccessibleObjectFromWindow, IAccessible};
        use windows::Win32::UI::WindowsAndMessaging::STATE_SYSTEM_READONLY;
        let control = GetDlgItem(hwnd, id as i32).unwrap();
        assert_eq!(window_text(control), expected);
        let mut object = std::ptr::null_mut();
        AccessibleObjectFromWindow(
            control,
            OBJID_CLIENT.0 as u32,
            &IAccessible::IID,
            &mut object,
        )
        .unwrap();
        let accessible = IAccessible::from_raw(object);
        let child = windows::core::VARIANT::from(CHILDID_SELF as i32);
        assert_eq!(
            accessible.get_accName(&child).unwrap().to_string(),
            if id == INSTALL_PATH {
                "INSTALL FOLDER"
            } else {
                "Status:"
            }
        );
        assert_eq!(
            accessible.get_accValue(&child).unwrap().to_string(),
            expected
        );
        assert_ne!(
            i32::try_from(&accessible.get_accState(&child).unwrap()).unwrap() as u32
                & STATE_SYSTEM_READONLY,
            0
        );
    }

    #[test]
    fn hidden_controls_and_fake_worker_preserve_safety_and_native_semantics() {
        use std::sync::mpsc;
        use std::time::{Duration, Instant};
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        use windows::Win32::System::Threading::GetCurrentThreadId;
        use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent};
        use windows::Win32::UI::WindowsAndMessaging::{
            GetNextDlgTabItem, IsWindow, PeekMessageW, UnregisterClassW, BM_CLICK, DLGC_BUTTON,
            MSG, PM_REMOVE, WM_GETDLGCODE,
        };

        static CLICK_REPAINT_CHECKS: Mutex<Vec<bool>> = Mutex::new(Vec::new());
        unsafe extern "system" fn command_probe(
            hwnd: HWND,
            msg: u32,
            wp: WPARAM,
            lp: LPARAM,
        ) -> LRESULT {
            let result = wnd_proc(hwnd, msg, wp, lp);
            if msg == WM_COMMAND && wp.0 == AUTOSTART && lp.0 != 0 {
                // Still inside the native BN_CLICKED send, before BUTTON's input handler returns.
                let passed = std::panic::catch_unwind(|| {
                    let button = HWND(lp.0 as *mut _);
                    assert_ne!(
                        GetWindowLongW(button, GWL_STYLE) as u32 & WS_VISIBLE.0,
                        0,
                        "button is logically hidden during BN_CLICKED"
                    );
                    repaint_now(hwnd);
                    SendMessageW(hwnd, WM_PAINT, WPARAM(0), LPARAM(0));
                    assert_ne!(
                        GetWindowLongW(button, GWL_STYLE) as u32 & WS_VISIBLE.0,
                        0,
                        "reentrant parent repaint hid the clicked button"
                    );
                })
                .is_ok();
                CLICK_REPAINT_CHECKS.lock().unwrap().push(passed);
            }
            result
        }

        CLICK_REPAINT_CHECKS.lock().unwrap().clear();
        // Hidden standalone HWND, no installer action controls or installer core calls.
        *STATE.lock().unwrap() = Some(AppState {
            install_dir: PathBuf::from("isolated-ui-self-check"),
            autostart: false,
            status: String::new(),
            status_is_error: false,
            busy: false,
            sandbox_root: Some(PathBuf::from("isolated-ui-self-check")),
            uninstall_mode: false,
            worker: None,
        });
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
            let instance = GetModuleHandleW(None).unwrap();
            let name = w!("CelestiaInstallerHiddenSelfCheck");
            assert_ne!(
                RegisterClassExW(&WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(command_probe),
                    hInstance: instance.into(),
                    lpszClassName: name,
                    ..Default::default()
                }),
                0
            );
            let hwnd = CreateWindowExW(
                Default::default(),
                name,
                w!("Isolated installer UI test"),
                WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
                0,
                0,
                WIN_W,
                WIN_H + TITLE_H,
                None,
                None,
                HINSTANCE::from(instance),
                None,
            )
            .unwrap();
            create_info_controls(hwnd, HINSTANCE::from(instance)).unwrap();
            repaint_now(hwnd);
            assert_info_text(hwnd, INSTALL_PATH, "isolated-ui-self-check");
            assert_info_text(hwnd, STATUS, "Ready to install.");
            ACCESSIBILITY_EVENTS.lock().unwrap().clear();
            let hook = SetWinEventHook(
                EVENT_OBJECT_VALUECHANGE,
                EVENT_OBJECT_LIVEREGIONCHANGED,
                None,
                Some(accessibility_event),
                std::process::id(),
                GetCurrentThreadId(),
                0,
            );
            assert!(!hook.is_invalid());
            let checkbox = CreateWindowExW(
                Default::default(),
                w!("BUTTON"),
                w!("&Start test"),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_AUTOCHECKBOX as u32),
                0,
                0,
                536,
                30,
                hwnd,
                HMENU(AUTOSTART as *mut _),
                HINSTANCE::from(instance),
                None,
            )
            .unwrap();
            assert!(SetWindowSubclass(checkbox, Some(button_proc), AUTOSTART, 0).as_bool());
            for (id, label, x, y, width, height) in CONTROLS {
                if !matches!(id, MINIMIZE | CLOSE) {
                    continue;
                }
                let label = wide(label);
                let button = CreateWindowExW(
                    Default::default(),
                    w!("BUTTON"),
                    windows::core::PCWSTR(label.as_ptr()),
                    WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_PUSHBUTTON as u32),
                    x,
                    y,
                    width,
                    height,
                    hwnd,
                    HMENU(id as *mut _),
                    HINSTANCE::from(instance),
                    None,
                )
                .unwrap();
                assert!(SetWindowSubclass(button, Some(button_proc), id, 0).as_bool());
            }
            assert_ne!(
                SendMessageW(checkbox, WM_GETDLGCODE, WPARAM(0), LPARAM(0)).0 as u32 & DLGC_BUTTON,
                0
            );
            assert_eq!(
                GetNextDlgTabItem(hwnd, checkbox, false).unwrap(),
                GetDlgItem(hwnd, MINIMIZE as i32).unwrap()
            );
            SendMessageW(checkbox, BM_CLICK, WPARAM(0), LPARAM(0));
            assert_eq!(
                *CLICK_REPAINT_CHECKS.lock().unwrap(),
                [true],
                "BN_CLICKED callback must repaint while the native button is visible"
            );
            assert_eq!(
                SendMessageW(checkbox, BM_GETCHECK, WPARAM(0), LPARAM(0)).0,
                1
            );
            assert!(STATE.lock().unwrap().as_ref().unwrap().autostart);
            for checked in [false, true] {
                SendMessageW(checkbox, WM_KEYDOWN, WPARAM(0x20), LPARAM(0));
                SendMessageW(checkbox, WM_KEYUP, WPARAM(0x20), LPARAM(0));
                assert_eq!(STATE.lock().unwrap().as_ref().unwrap().autostart, checked);
                assert_eq!(
                    SendMessageW(checkbox, BM_GETCHECK, WPARAM(0), LPARAM(0)).0,
                    checked as isize
                );
            }
            assert_eq!(*CLICK_REPAINT_CHECKS.lock().unwrap(), [true, true, true]);
            let dib = Dib::new();
            for hot in [false, true] {
                paint_button(checkbox, dib.dc, AUTOSTART, hot);
                paint_button(checkbox, dib.dc, MINIMIZE, hot);
                paint_button(checkbox, dib.dc, CLOSE, hot);
            }
            drop(dib);
            assert_hidden_paint(hwnd);

            let (release, gate) = mpsc::channel();
            start_operation(hwnd, "Fake operation...", move || {
                gate.recv().unwrap();
                WorkerResult::Complete(Ok("Fake operation complete".into()))
            });
            assert!(STATE.lock().unwrap().as_ref().unwrap().busy);
            assert!(!IsWindowEnabled(checkbox).as_bool());
            assert_info_text(hwnd, STATUS, "Fake operation...");
            assert_info_text(hwnd, INSTALL_PATH, "isolated-ui-self-check");
            start_operation(hwnd, "Duplicate must not run", || {
                panic!("duplicate operation started")
            });
            SendMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            assert!(IsWindow(hwnd).as_bool());
            release.send(()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while STATE.lock().unwrap().as_ref().unwrap().busy {
                assert!(
                    Instant::now() < deadline,
                    "worker completion was not observed"
                );
                let mut message = MSG::default();
                assert!(GetMessageW(&mut message, hwnd, 0, 0).0 > 0);
                DispatchMessageW(&message);
            }
            assert_eq!(
                STATE.lock().unwrap().as_ref().unwrap().status,
                "Fake operation complete"
            );
            assert!(IsWindowEnabled(checkbox).as_bool());
            assert_info_text(hwnd, STATUS, "Fake operation complete");
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            let status_hwnd = GetDlgItem(hwnd, STATUS as i32).unwrap().0 as isize;
            for event in [EVENT_OBJECT_VALUECHANGE, EVENT_OBJECT_LIVEREGIONCHANGED] {
                assert!(
                    ACCESSIBILITY_EVENTS.lock().unwrap().contains(&(
                        event,
                        status_hwnd,
                        OBJID_CLIENT.0,
                        CHILDID_SELF as i32
                    )),
                    "missing accessibility event {event}"
                );
            }
            // Full strings (including literal ampersands) stay accessible despite visual clipping.
            let long_path = format!("C:\\Destination & data\\{}", "long-folder\\".repeat(60));
            let long_error = format!("Fake error & details: {}", "failure details ".repeat(80));
            for result in [
                WorkerResult::Browse(Some(PathBuf::from(&long_path))),
                WorkerResult::Complete(Err(anyhow::anyhow!(long_error.clone()))),
            ] {
                start_operation(hwnd, "Fake update...", move || result);
                let deadline = Instant::now() + Duration::from_secs(5);
                while STATE.lock().unwrap().as_ref().unwrap().busy {
                    assert!(Instant::now() < deadline);
                    let mut message = MSG::default();
                    assert!(GetMessageW(&mut message, hwnd, 0, 0).0 > 0);
                    DispatchMessageW(&message);
                }
                assert_info_text(hwnd, INSTALL_PATH, &long_path);
            }
            assert_info_text(hwnd, STATUS, &long_error);
            assert!(STATE.lock().unwrap().as_ref().unwrap().status_is_error);
            // A repaint without a text change must not repeatedly announce the status.
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            let count = ACCESSIBILITY_EVENTS.lock().unwrap().len();
            repaint_now(hwnd);
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&message);
            }
            assert_eq!(ACCESSIBILITY_EVENTS.lock().unwrap().len(), count);
            assert!(UnhookWinEvent(hook).as_bool());
            SendMessageW(checkbox, BM_CLICK, WPARAM(0), LPARAM(0));
            assert_eq!(
                *CLICK_REPAINT_CHECKS.lock().unwrap(),
                [true, true, true, true]
            );
            assert_eq!(
                SendMessageW(checkbox, BM_GETCHECK, WPARAM(0), LPARAM(0)).0,
                0
            );
            assert!(!STATE.lock().unwrap().as_ref().unwrap().autostart);
            SendMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            assert!(!IsWindow(hwnd).as_bool());
            UnregisterClassW(name, HINSTANCE::from(instance)).unwrap();
            CoUninitialize();
        }
        *STATE.lock().unwrap() = None;
    }

    #[test]
    fn disabled_controls_match_busy_uninstall_and_sandbox_states() {
        let mut state = AppState {
            install_dir: PathBuf::new(),
            autostart: false,
            status: String::new(),
            status_is_error: false,
            busy: false,
            sandbox_root: None,
            uninstall_mode: false,
            worker: None,
        };
        for (id, ..) in CONTROLS {
            assert!(state.control_enabled(id));
        }
        state.sandbox_root = Some(PathBuf::from("sandbox"));
        assert!(!state.control_enabled(BROWSE));
        assert!(state.control_enabled(INSTALL));
        state.uninstall_mode = true;
        for id in [BROWSE, AUTOSTART, INSTALL] {
            assert!(!state.control_enabled(id));
        }
        assert!(state.control_enabled(UNINSTALL));
        assert!(state.control_enabled(EXIT));
        assert!(state.control_enabled(CLOSE));
        state.busy = true;
        for id in [BROWSE, AUTOSTART, INSTALL, UNINSTALL, EXIT, CLOSE] {
            assert!(!state.control_enabled(id));
        }
        assert!(state.control_enabled(MINIMIZE));
    }

    #[test]
    fn themed_states_and_dpi_geometry_are_distinct() {
        for primary in [false, true] {
            let idle = button_colors(true, primary, false, false, false);
            let hot = button_colors(true, primary, false, true, false);
            let pressed = button_colors(true, primary, false, true, true);
            assert_ne!(idle, hot);
            assert_ne!(hot, pressed);
            assert_eq!(
                button_colors(false, primary, false, true, true),
                (SURFACE, DISABLED_TEXT)
            );
        }
        assert_eq!(button_colors(true, false, true, true, false), (ERROR, BG));
        for dpi in [96, 120, 144, 192, 240] {
            assert_eq!(scale(96, dpi), dpi as i32);
            assert_eq!(
                title_hit_test(scale(100, dpi), scale(20, dpi), dpi),
                HTCAPTION
            );
            assert_eq!(
                title_hit_test(scale(100, dpi), scale(100, dpi), dpi),
                HTCLIENT
            );
            for (id, _, x, y, width, height) in CONTROLS {
                assert!(scale(width, dpi) > 0 && scale(height, dpi) > 0);
                assert!(scale(x + width, dpi) <= scale(WIN_W, dpi));
                assert!(scale(y + height, dpi) <= scale(WIN_H + TITLE_H, dpi));
                if matches!(id, MINIMIZE | CLOSE) {
                    assert_eq!(
                        title_hit_test(scale(x + width / 2, dpi), scale(y + height / 2, dpi), dpi),
                        HTCLIENT
                    );
                }
            }
            for (_, x, y, width, height) in INFO_CONTROLS {
                assert!(scale(x + width, dpi) <= scale(WIN_W, dpi));
                assert!(scale(y + height, dpi) <= scale(WIN_H + TITLE_H, dpi));
            }
        }
    }
}
