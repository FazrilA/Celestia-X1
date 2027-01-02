//! Cosmic Indigo native GUI around the transactional installer core.
//!
//! The window is drawn with GDI so the installer has no runtime dependency beyond the
//! bundled Windows DLLs. All installation logic still lives in `main.rs`.

use crate::{
    backup_manifest_path, default_install_dir, pick_folder_via_dialog, run_install, run_uninstall,
    shell_path_text, with_operation_log, InstallManifest, OperationEvent,
};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::sync::Mutex;
use std::thread::JoinHandle;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW,
    CreateRoundRectRgn, CreateSolidBrush, DeleteDC, DeleteObject, EndPaint, FillRect, GetDC,
    GetMonitorInfoW, GetPixel, GetStockObject, InvalidateRect, LPtoDP, MonitorFromWindow,
    ReleaseDC, RestoreDC, SaveDC, SelectClipRgn, SelectObject, SetBkColor, SetBkMode,
    SetDCBrushColor, SetMapMode, SetPixelV, SetTextColor, SetViewportExtEx, SetViewportOrgEx,
    SetWindowExtEx, SetWindowOrgEx, UpdateWindow, CLEARTYPE_QUALITY, DC_BRUSH, DEFAULT_CHARSET,
    DRAW_TEXT_FORMAT, DT_CALCRECT, DT_CENTER, DT_HIDEPREFIX, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DT_WORDBREAK, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT, HGDIOBJ,
    MM_ANISOTROPIC, MM_TEXT, MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_TT_ONLY_PRECIS,
    PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Accessibility::NotifyWinEvent;
use windows::Win32::UI::Controls::{SetWindowTheme, EM_SETRECTNP};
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
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DispatchMessageW, DrawIconEx,
    DrawMenuBar, EnableMenuItem, GetClientRect, GetDlgCtrlID, GetDlgItem, GetMessageW,
    GetScrollInfo, GetSystemMenu, GetSystemMetrics, GetWindowLongW, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, IsDialogMessageW, IsWindow, KillTimer, LoadCursorW,
    LoadImageW, MessageBoxW, PostQuitMessage, RegisterClassExW, SendMessageW, SetTimer,
    SetWindowPos, SetWindowTextW, ShowWindow, SystemParametersInfoW, TranslateMessage, BM_GETCHECK,
    BM_GETSTATE, BM_SETCHECK, BM_SETSTATE, BM_SETSTYLE, BST_FOCUS, BST_PUSHED, BS_AUTOCHECKBOX,
    BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CHILDID_SELF, CS_HREDRAW, CS_VREDRAW, DC_HASDEFID, DI_NORMAL,
    DM_GETDEFID, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_MULTILINE, ES_READONLY,
    EVENT_OBJECT_LIVEREGIONCHANGED, EVENT_OBJECT_VALUECHANGE, GWL_STYLE, HICON, HMENU, HTCAPTION,
    HTCLIENT, IDC_ARROW, IDYES, IMAGE_ICON, LR_DEFAULTCOLOR, MB_DEFBUTTON2, MB_ICONQUESTION,
    MB_YESNO, MF_BYCOMMAND, MF_ENABLED, MF_GRAYED, OBJID_CLIENT, SB_VERT, SCROLLINFO, SC_CLOSE,
    SIF_ALL, SM_CXSCREEN, SM_CYSCREEN, SPI_GETWORKAREA, SWP_NOACTIVATE, SWP_NOZORDER, SW_HIDE,
    SW_MINIMIZE, SW_SHOW, UISF_HIDEACCEL, UISF_HIDEFOCUS, UIS_SET, WINDOW_STYLE, WM_CANCELMODE,
    WM_CAPTURECHANGED, WM_CHANGEUISTATE, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_DPICHANGED, WM_ENABLE, WM_ERASEBKGND, WM_GETFONT, WM_KEYDOWN, WM_KEYUP,
    WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCALCSIZE,
    WM_NCDESTROY, WM_NCHITTEST, WM_PAINT, WM_PRINT, WM_PRINTCLIENT, WM_QUERYUISTATE, WM_SETFOCUS,
    WM_SETFONT, WM_SETREDRAW, WM_SETTEXT, WM_SYSCOLORCHANGE, WM_THEMECHANGED, WM_TIMER,
    WM_UPDATEUISTATE, WNDCLASSEXW, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_MINIMIZEBOX,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

const WIN_W: i32 = 720;
const WIN_H: i32 = 492;
const TITLE_H: i32 = 58;

const BG: COLORREF = COLORREF(0x00261411);
const SURFACE: COLORREF = COLORREF(0x0032201B);
const TEXT: COLORREF = COLORREF(0x00FFE7E5);
const TEXT_MUTED: COLORREF = COLORREF(0x00CCAFA9);
const ACCENT: COLORREF = COLORREF(0x00FF8C9B);
const BLUE: COLORREF = COLORREF(0x00FFC965);
const SUCCESS: COLORREF = COLORREF(0x00A8DC83);
const SURFACE_HOVER: COLORREF = COLORREF(0x004B342D);
const SURFACE_PRESSED: COLORREF = COLORREF(0x00563E36);
const OUTLINE: COLORREF = COLORREF(0x00543A34);
const DISABLED_TEXT: COLORREF = COLORREF(0x00988485);
const ERROR: COLORREF = COLORREF(0x008571FF);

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
const LOG_TOGGLE: usize = 109;
const COPY_LOG: usize = 110;
const LOG_TEXT: usize = 111;
const LOG_LABEL: usize = 112;
const WORK_TIMER: usize = 1;
const FEEDBACK_TIMER: usize = 2;
const LOG_LIMIT: usize = 256 * 1024;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_RESTORE_BUTTON_REDRAW: u32 = 0x8001;
const BUTTON_HOT: usize = 1;
const BUTTON_REDRAW_SUSPENDED: usize = 2;

const CONTROLS: [(usize, &str, i32, i32, i32, i32); 8] = [
    (BROWSE, "&Browse...", 560, 178, 118, 34),
    (
        AUTOSTART,
        "&Start Celestia-X1 automatically when Windows starts",
        38,
        246,
        644,
        30,
    ),
    (INSTALL, "&Install Celestia-X1", 38, 380, 312, 44),
    (UNINSTALL, "&Uninstall (keep config)", 368, 380, 314, 44),
    (LOG_TOGGLE, "Sh&ow", 600, 450, 66, 28),
    (COPY_LOG, "Copy &Log", 462, 450, 124, 28),
    (MINIMIZE, "&Minimize", 620, 14, 34, 30),
    (CLOSE, "&Close", 666, 14, 34, 30),
];

const INFO_CONTROLS: [(usize, i32, i32, i32, i32); 5] = [
    (INSTALL_PATH_LABEL, 98, 169, 420, 18),
    (INSTALL_PATH, 98, 194, 446, 24),
    (STATUS_LABEL, 80, 321, 48, 34),
    (STATUS, 136, 321, 528, 34),
    (LOG_LABEL, 54, 448, 380, 32),
];

enum WorkerResult {
    Browse(Option<PathBuf>),
    Complete(Result<String>),
}

#[derive(Default)]
struct AppState {
    install_dir: PathBuf,
    autostart: bool,
    status: String,
    status_is_error: bool,
    busy: bool,
    sandbox_root: Option<PathBuf>,
    uninstall_mode: bool,
    worker: Option<JoinHandle<WorkerResult>>,
    log: String,
    log_expanded: bool,
    log_events: Option<Receiver<OperationEvent>>,
    log_dirty: bool,
    completed: bool,
    activity: String,
    progress_tick: u32,
}

impl AppState {
    fn control_enabled(&self, id: usize) -> bool {
        if matches!(id, MINIMIZE | LOG_TOGGLE | LOG_TEXT) {
            return true;
        }
        if id == COPY_LOG {
            return !self.log.is_empty();
        }
        !self.busy
            && (!self.uninstall_mode || matches!(id, UNINSTALL | EXIT | CLOSE))
            && (id != BROWSE || self.sandbox_root.is_none())
    }

    fn append_log(&mut self, message: &str) {
        for line in message.lines() {
            self.log.push_str(&format!(
                "[{}] {}\r\n",
                chrono::Local::now().format("%H:%M:%S"),
                line
            ));
        }
        if self.log.len() > LOG_LIMIT {
            let excess = self.log.len() - LOG_LIMIT;
            let cut = self
                .log
                .char_indices()
                .find(|(i, c)| *i >= excess && *c == '\n')
                .map(|(i, _)| i + 1)
                .unwrap_or(self.log.len());
            self.log.drain(..cut);
        }
        self.log_dirty = true;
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
                COLORREF(0x00D67887)
            } else if hot {
                COLORREF(0x00FFA8B4)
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
    let dpi = control_dpi(hwnd);
    let px = |v| scale(v, dpi);
    let mut r = RECT::default();
    let _ = GetClientRect(hwnd, &mut r);
    let (width, height) = (r.right, r.bottom);
    let bg = CreateSolidBrush(
        if matches!(id, MINIMIZE | CLOSE | BROWSE | LOG_TOGGLE | COPY_LOG) {
            SURFACE
        } else {
            BG
        },
    );
    FillRect(hdc, &r, bg);
    let _ = DeleteObject(bg);
    let state = SendMessageW(hwnd, BM_GETSTATE, WPARAM(0), LPARAM(0)).0 as u32;
    let enabled = IsWindowEnabled(hwnd).as_bool();
    let ui_state = SendMessageW(hwnd, WM_QUERYUISTATE, WPARAM(0), LPARAM(0)).0 as u32;
    let keyboard_focus = enabled && state & BST_FOCUS != 0 && ui_state & UISF_HIDEFOCUS == 0;
    let primary = STATE
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| id == if s.uninstall_mode { UNINSTALL } else { INSTALL })
        .unwrap_or(false);
    let (fill, text) = button_colors(enabled, primary, id == CLOSE, hot, state & BST_PUSHED != 0);
    let body = rect(px(1), px(1), width - px(1), height - px(1));
    let mut flags = DT_SINGLELINE | DT_VCENTER;
    if ui_state & UISF_HIDEACCEL != 0 {
        flags |= DT_HIDEPREFIX;
    }
    if id == AUTOSTART {
        if keyboard_focus {
            rounded_rect(hdc, body, ACCENT, px(10));
            rounded_rect(
                hdc,
                rect(px(3), px(3), width - px(3), height - px(3)),
                SURFACE,
                px(6),
            );
        } else if hot && enabled {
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
            let glyph = icon_font(14, dpi);
            draw_text(
                hdc,
                "\u{E73E}",
                check,
                DT_CENTER | DT_SINGLELINE | DT_VCENTER,
                if enabled { BG } else { DISABLED_TEXT },
                glyph,
            );
            let _ = DeleteObject(glyph);
        }
    } else {
        let inset = if keyboard_focus && primary {
            px(4)
        } else if keyboard_focus {
            px(3)
        } else {
            px(2)
        };
        let inner = rect(inset, inset, width - inset, height - inset);
        let diameter = (px(14) - 2 * (inset - px(1))).max(0);
        rounded_rect(
            hdc,
            body,
            if keyboard_focus {
                ACCENT
            } else if primary || hot || !enabled {
                fill
            } else {
                OUTLINE
            },
            px(14),
        );
        if keyboard_focus && primary {
            // Separate the lavender focus ring from the primary button's matching gradient.
            rounded_rect(
                hdc,
                rect(px(2), px(2), width - px(2), height - px(2)),
                BG,
                px(12),
            );
        }
        rounded_rect(hdc, inner, fill, diameter);
        if primary && enabled {
            gradient(
                hdc,
                inner,
                fill,
                if state & BST_PUSHED != 0 {
                    ACCENT
                } else {
                    BLUE
                },
                diameter,
            );
        }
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
        let text_font = font(15, FW_SEMIBOLD.0 as i32, dpi);
        let mut label = [0u16; 128];
        let len = GetWindowTextW(hwnd, &mut label) as usize;
        draw_text(
            hdc,
            &String::from_utf16_lossy(&label[..len]),
            if id == AUTOSTART {
                rect(px(34), 0, width - px(4), height)
            } else if id == COPY_LOG {
                rect(px(38), 0, width - px(4), height)
            } else if matches!(id, INSTALL | UNINSTALL | BROWSE) {
                rect(px(24), 0, width, height)
            } else {
                body
            },
            flags | if id == AUTOSTART { DT_LEFT } else { DT_CENTER },
            text,
            text_font,
        );
        let _ = DeleteObject(text_font);
        if let Some(icon) = match id {
            INSTALL => Some("\u{E896}"),
            UNINSTALL => Some("\u{E74D}"),
            BROWSE => Some("\u{E8B7}"),
            COPY_LOG => Some("\u{E8C8}"),
            _ => None,
        } {
            let icon_font = icon_font(16, dpi);
            let left = if matches!(id, INSTALL | UNINSTALL) {
                px(38)
            } else {
                px(10)
            };
            draw_text(
                hdc,
                icon,
                rect(left, 0, left + px(22), height),
                DT_CENTER | DT_SINGLELINE | DT_VCENTER,
                text,
                icon_font,
            );
            let _ = DeleteObject(icon_font);
        }
    }
    let _ = RestoreDC(hdc, saved);
}

unsafe fn icon_font(height: i32, dpi: u32) -> HFONT {
    CreateFontW(
        -scale(height, dpi),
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
    )
}

unsafe fn control_dpi(hwnd: HWND) -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::GetParent;
    let parent = GetParent(hwnd).unwrap_or(hwnd);
    let mut bounds = RECT::default();
    let _ = GetClientRect(parent, &mut bounds);
    if bounds.right > 0 {
        ((bounds.right * 96 + WIN_W / 2) / WIN_W) as u32
    } else {
        GetDpiForWindow(hwnd).max(96)
    }
}

unsafe fn gradient(hdc: HDC, bounds: RECT, from: COLORREF, to: COLORREF, diameter: i32) {
    let mut points = [
        POINT {
            x: bounds.left,
            y: bounds.top,
        },
        POINT {
            x: bounds.right,
            y: bounds.bottom,
        },
        POINT {
            x: bounds.left + diameter,
            y: bounds.top + diameter,
        },
    ];
    let _ = LPtoDP(hdc, &mut points);
    let saved = SaveDC(hdc);
    SetMapMode(hdc, MM_TEXT);
    let _ = SetWindowOrgEx(hdc, 0, 0, None);
    let _ = SetViewportOrgEx(hdc, 0, 0, None);
    let bounds = rect(points[0].x, points[0].y, points[1].x, points[1].y);
    let diameter = points[2].x - points[0].x;
    let clip = CreateRoundRectRgn(
        bounds.left,
        bounds.top,
        bounds.right + 1,
        bounds.bottom + 1,
        diameter,
        diameter,
    );
    SelectClipRgn(hdc, clip);
    let width = (bounds.right - bounds.left).max(1) as u32;
    for x in 0..width {
        let mut color = 0;
        for shift in [0, 8, 16] {
            color |= ((((from.0 >> shift) & 255) * (width - x) + ((to.0 >> shift) & 255) * x)
                / width)
                << shift;
        }
        SetDCBrushColor(hdc, COLORREF(color));
        FillRect(
            hdc,
            &rect(
                bounds.left + x as i32,
                bounds.top,
                bounds.left + x as i32 + 1,
                bounds.bottom,
            ),
            windows::Win32::Graphics::Gdi::HBRUSH(GetStockObject(DC_BRUSH).0),
        );
    }
    let _ = RestoreDC(hdc, saved);
    let _ = DeleteObject(clip);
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
                    15,
                    if matches!(id, INSTALL_PATH_LABEL | LOG_LABEL) {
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
    let (expanded, extra) = log_geometry(hwnd, dpi);
    if !expanded && matches!(GetDlgCtrlID(GetFocus()) as usize, LOG_TEXT | COPY_LOG) {
        if let Ok(toggle) = GetDlgItem(hwnd, LOG_TOGGLE as i32) {
            let _ = SetFocus(toggle);
        }
    }
    if let Ok(control) = GetDlgItem(hwnd, LOG_TEXT as i32) {
        let _ = SetWindowPos(
            control,
            None,
            scale(54, dpi),
            scale(536, dpi),
            scale(612, dpi),
            scale((extra - 64).max(24), dpi),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let text_font = font(13, FW_NORMAL.0 as i32, dpi);
        SendMessageW(control, WM_SETFONT, WPARAM(text_font.0 as usize), LPARAM(1));
        if !SetWindowSubclass(control, Some(info_proc), LOG_TEXT, text_font.0 as usize).as_bool() {
            SendMessageW(control, WM_SETFONT, WPARAM(0), LPARAM(0));
            let _ = DeleteObject(text_font);
        }
        let _ = ShowWindow(control, if expanded { SW_SHOW } else { SW_HIDE });
    }
    if let Ok(control) = GetDlgItem(hwnd, COPY_LOG as i32) {
        let _ = ShowWindow(control, if expanded { SW_SHOW } else { SW_HIDE });
    }
}

unsafe fn work_area(hwnd: Option<HWND>) -> RECT {
    if let Some(hwnd) = hwnd {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            return info.rcWork;
        }
    }
    let mut work = RECT::default();
    if SystemParametersInfoW(
        SPI_GETWORKAREA,
        0,
        Some((&mut work as *mut RECT).cast()),
        Default::default(),
    )
    .is_err()
    {
        work = rect(
            0,
            0,
            GetSystemMetrics(SM_CXSCREEN),
            GetSystemMetrics(SM_CYSCREEN),
        );
    }
    work
}

fn fit_dpi(work: RECT, dpi: u32) -> u32 {
    dpi.min(((work.right - work.left - 24).max(1) * 96 / WIN_W) as u32)
        .min(((work.bottom - work.top - 24).max(1) * 96 / (WIN_H + TITLE_H + 88)) as u32)
        .max(72)
}

fn log_extra_height(available_height: i32, dpi: u32) -> i32 {
    ((available_height - scale(WIN_H + TITLE_H + 24, dpi)) * 96 / dpi as i32).clamp(88, 210)
}

unsafe fn log_geometry(hwnd: HWND, dpi: u32) -> (bool, i32) {
    let expanded = STATE
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| s.log_expanded)
        .unwrap_or(false);
    let mut bounds = RECT::default();
    let _ = GetClientRect(hwnd, &mut bounds);
    (
        expanded,
        if expanded {
            ((bounds.bottom * 96 + dpi as i32 / 2) / dpi as i32 - WIN_H - TITLE_H).max(88)
        } else {
            0
        },
    )
}

unsafe fn resize_for_log(hwnd: HWND) {
    let work = work_area(Some(hwnd));
    let dpi = fit_dpi(work, control_dpi_for_window(hwnd));
    let expanded = STATE
        .lock()
        .unwrap()
        .as_ref()
        .map(|s| s.log_expanded)
        .unwrap_or(false);
    let extra = if expanded {
        log_extra_height(work.bottom - work.top, dpi)
    } else {
        0
    };
    let mut bounds = RECT::default();
    let _ = GetWindowRect(hwnd, &mut bounds);
    let height = scale(WIN_H + TITLE_H + extra, dpi);
    let top = bounds.top.min(work.bottom - height).max(work.top);
    let _ = SetWindowPos(
        hwnd,
        None,
        bounds.left,
        top,
        scale(WIN_W, dpi),
        height,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
    layout_controls(hwnd, dpi);
}

unsafe fn control_dpi_for_window(hwnd: HWND) -> u32 {
    let mut bounds = RECT::default();
    let _ = GetClientRect(hwnd, &mut bounds);
    ((bounds.right.max(1) * 96 + WIN_W / 2) / WIN_W).max(72) as u32
}

unsafe fn window_text(hwnd: HWND) -> String {
    let mut text = vec![0u16; GetWindowTextLengthW(hwnd).max(0) as usize + 1];
    let len = GetWindowTextW(hwnd, &mut text) as usize;
    String::from_utf16_lossy(&text[..len])
}

unsafe fn create_info_controls(hwnd: HWND, instance: HINSTANCE) -> Result<()> {
    let dpi = control_dpi_for_window(hwnd);
    for (id, x, y, width, height) in INFO_CONTROLS {
        let (class, label, style) = match id {
            INSTALL_PATH_LABEL => (w!("STATIC"), w!("INSTALL FOLDER"), 0),
            STATUS_LABEL => (w!("STATIC"), w!("Status:"), 0),
            LOG_LABEL => (w!("STATIC"), w!("Installation Log"), 0),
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
            WS_CHILD
                | WS_VISIBLE
                | if id == INSTALL_PATH {
                    WS_TABSTOP
                } else {
                    WINDOW_STYLE(0)
                }
                | WINDOW_STYLE(style),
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
    let log = CreateWindowExW(
        Default::default(),
        w!("EDIT"),
        w!(""),
        WS_CHILD
            | WS_TABSTOP
            | WS_VSCROLL
            | WINDOW_STYLE((ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32),
        0,
        0,
        0,
        0,
        hwnd,
        HMENU(LOG_TEXT as *mut _),
        instance,
        None,
    )?;
    let _ = SetWindowTheme(log, w!("DarkMode_Explorer"), None);
    if !SetWindowSubclass(log, Some(info_proc), LOG_TEXT, 0).as_bool() {
        return Err(windows::core::Error::from_win32()).context("Could not style installation log");
    }
    SendMessageW(log, 0x00C5, WPARAM(LOG_LIMIT), LPARAM(0));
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
        WM_PAINT | WM_PRINTCLIENT | WM_PRINT
            if matches!(id, INSTALL_PATH_LABEL | STATUS_LABEL | LOG_LABEL) =>
        {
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
                DT_LEFT | DT_NOPREFIX | DT_SINGLELINE | DT_VCENTER,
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
            if id == STATUS {
                center_status_text(hwnd);
            }
            if owned_font != 0 && owned_font != wp.0 {
                let _ = SetWindowSubclass(hwnd, Some(info_proc), id, 0);
                let _ = DeleteObject(HFONT(owned_font as *mut _));
            }
            result
        }
        WM_SETTEXT if id == STATUS => {
            let result = DefSubclassProc(hwnd, msg, wp, lp);
            center_status_text(hwnd);
            result
        }
        WM_ERASEBKGND if matches!(id, INSTALL_PATH_LABEL | STATUS_LABEL | LOG_LABEL) => LRESULT(1),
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

unsafe fn center_status_text(hwnd: HWND) {
    let dc = GetDC(hwnd);
    if dc.is_invalid() {
        return;
    }
    let saved = SaveDC(dc);
    let font = HFONT(SendMessageW(hwnd, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as *mut _);
    SelectObject(dc, font);
    let mut bounds = RECT::default();
    let _ = GetClientRect(hwnd, &mut bounds);
    let mut measured = bounds;
    let mut text = wide(&window_text(hwnd));
    let length = text.len().saturating_sub(1);
    windows::Win32::Graphics::Gdi::DrawTextW(
        dc,
        &mut text[..length],
        &mut measured,
        DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX,
    );
    bounds.top = ((bounds.bottom - measured.bottom).max(0)) / 2;
    SendMessageW(
        hwnd,
        EM_SETRECTNP,
        WPARAM(0),
        LPARAM((&bounds as *const RECT) as isize),
    );
    let _ = RestoreDC(dc, saved);
    ReleaseDC(hwnd, dc);
}

fn info_text_color(id: usize) -> COLORREF {
    match id {
        INSTALL_PATH => TEXT,
        LOG_LABEL => TEXT,
        INSTALL_PATH_LABEL => ACCENT,
        STATUS => match STATE.lock().unwrap().as_ref() {
            Some(state) if state.status_is_error => ERROR,
            Some(state) if state.completed => SUCCESS,
            _ => ACCENT,
        },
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

unsafe fn sync_log_control(hwnd: HWND) {
    let text = {
        let mut guard = STATE.lock().unwrap();
        let Some(state) = guard.as_mut() else { return };
        if !state.log_dirty || !state.log_expanded {
            return;
        }
        state.log_dirty = false;
        state.log.clone()
    };
    let Ok(control) = GetDlgItem(hwnd, LOG_TEXT as i32) else {
        return;
    };
    let old = window_text(control);
    if old == text {
        return;
    }
    let mut scroll = SCROLLINFO {
        cbSize: std::mem::size_of::<SCROLLINFO>() as u32,
        fMask: SIF_ALL,
        ..Default::default()
    };
    let at_bottom = GetScrollInfo(control, SB_VERT, &mut scroll).is_err()
        || scroll.nPos + scroll.nPage as i32 >= scroll.nMax;
    let first = SendMessageW(control, 0x00CE, WPARAM(0), LPARAM(0)).0;
    let mut start = 0u32;
    let mut end = 0u32;
    SendMessageW(
        control,
        0x00B0,
        WPARAM((&mut start as *mut u32) as usize),
        LPARAM((&mut end as *mut u32) as isize),
    );
    SendMessageW(control, WM_SETREDRAW, WPARAM(0), LPARAM(0));
    let removed = if text.starts_with(&old) {
        let end = old.encode_utf16().count();
        SendMessageW(control, 0x00B1, WPARAM(end), LPARAM(end as isize));
        let suffix = wide(&text[old.len()..]);
        SendMessageW(control, 0x00C2, WPARAM(0), LPARAM(suffix.as_ptr() as isize));
        String::new()
    } else {
        let prefix = text.lines().next().unwrap_or("");
        let removed = old
            .find(prefix)
            .map(|i| old[..i].to_owned())
            .unwrap_or_default();
        let value = wide(&text);
        let _ = SetWindowTextW(control, windows::core::PCWSTR(value.as_ptr()));
        removed
    };
    if at_bottom {
        let end = text.encode_utf16().count();
        SendMessageW(control, 0x00B1, WPARAM(end), LPARAM(end as isize));
        SendMessageW(control, 0x00B7, WPARAM(0), LPARAM(0));
    } else {
        let removed_chars = removed.encode_utf16().count() as u32;
        SendMessageW(
            control,
            0x00B1,
            WPARAM(start.saturating_sub(removed_chars) as usize),
            LPARAM(end.saturating_sub(removed_chars) as isize),
        );
        let current = SendMessageW(control, 0x00CE, WPARAM(0), LPARAM(0)).0;
        let target = first
            .saturating_sub(removed.lines().count() as isize)
            .max(0);
        SendMessageW(control, 0x00B6, WPARAM(0), LPARAM(target - current));
    }
    SendMessageW(control, WM_SETREDRAW, WPARAM(1), LPARAM(0));
    let _ = InvalidateRect(control, None, false);
}

fn copy_log_to_clipboard(hwnd: HWND, text: &str) -> Result<()> {
    use windows::Win32::Foundation::{GlobalFree, HANDLE};
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
    unsafe {
        let text = wide(text);
        let memory = GlobalAlloc(GMEM_MOVEABLE, text.len() * 2)?;
        let data = GlobalLock(memory);
        if data.is_null() {
            let _ = GlobalFree(memory);
            anyhow::bail!("Could not allocate clipboard memory.");
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), data.cast::<u16>(), text.len());
        let _ = GlobalUnlock(memory);
        if let Err(error) = OpenClipboard(hwnd) {
            let _ = GlobalFree(memory);
            return Err(error).context("Clipboard is busy. Try Copy Log again.");
        }
        let result = (|| {
            EmptyClipboard()?;
            SetClipboardData(13, HANDLE(memory.0))?;
            Ok(())
        })();
        let _ = CloseClipboard();
        if result.is_err() {
            let _ = GlobalFree(memory);
        }
        result
    }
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
    #[cfg(test)]
    {
        use windows::Win32::Graphics::Gdi::{GetObjectW, GetTextFaceW, LOGFONTW};
        let mut face = [0u16; 80];
        let n = GetTextFaceW(hdc, Some(&mut face));
        let mut requested = LOGFONTW::default();
        GetObjectW(
            font,
            std::mem::size_of::<LOGFONTW>() as i32,
            Some((&mut requested as *mut LOGFONTW).cast()),
        );
        let end = requested
            .lfFaceName
            .iter()
            .position(|c| *c == 0)
            .unwrap_or(requested.lfFaceName.len());
        let requested_name = String::from_utf16_lossy(&requested.lfFaceName[..end]);
        assert!(!old.is_invalid(), "Could not select font for {text:?}");
        assert_eq!(
            String::from_utf16_lossy(&face[..n.max(0) as usize]).trim_end_matches('\0'),
            requested_name.trim_end_matches('\0'),
            "Font fallback for {text:?}"
        );
    }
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

unsafe fn draw_title_badge(hdc: HDC, badge_font: HFONT) {
    use windows::Win32::Graphics::Gdi::{
        GetGlyphOutlineW, GetTextMetricsW, FIXED, GGO_METRICS, GLYPHMETRICS, MAT2, TEXTMETRICW,
    };
    let badge = rect(18, 11, 54, 47);
    rounded_rect(hdc, badge, ACCENT, 12);
    let mut points = [
        POINT {
            x: badge.left,
            y: badge.top,
        },
        POINT {
            x: badge.right,
            y: badge.bottom,
        },
    ];
    let _ = LPtoDP(hdc, &mut points);
    let saved = SaveDC(hdc);
    SetMapMode(hdc, MM_TEXT);
    let _ = SetWindowOrgEx(hdc, 0, 0, None);
    let _ = SetViewportOrgEx(hdc, 0, 0, None);
    SelectObject(hdc, badge_font);
    let device = rect(points[0].x, points[0].y, points[1].x, points[1].y);
    let ink_position = (|| {
        let identity = MAT2 {
            eM11: FIXED { value: 1, fract: 0 },
            eM22: FIXED { value: 1, fract: 0 },
            ..Default::default()
        };
        let mut metrics = TEXTMETRICW::default();
        if !GetTextMetricsW(hdc, &mut metrics).as_bool() {
            return None;
        }
        let mut ink = rect(i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        let mut advance = 0;
        for character in ['X', '1'] {
            let mut glyph = GLYPHMETRICS::default();
            if GetGlyphOutlineW(
                hdc,
                character as u32,
                GGO_METRICS,
                &mut glyph,
                0,
                None,
                &identity,
            ) == u32::MAX
            {
                return None;
            }
            let left = advance + glyph.gmptGlyphOrigin.x;
            let top = -glyph.gmptGlyphOrigin.y;
            ink.left = ink.left.min(left);
            ink.top = ink.top.min(top);
            ink.right = ink.right.max(left + glyph.gmBlackBoxX as i32);
            ink.bottom = ink.bottom.max(top + glyph.gmBlackBoxY as i32);
            advance += i32::from(glyph.gmCellIncX);
        }
        // Center visible glyphs rather than the font's unequal ascent and descent space.
        let left = device.left + (device.right - device.left - ink.right + ink.left) / 2 - ink.left;
        let top = device.top + (device.bottom - device.top - ink.bottom + ink.top) / 2
            - ink.top
            - metrics.tmAscent;
        Some(rect(
            left,
            top,
            left + advance + 1,
            top + metrics.tmHeight + 1,
        ))
    })();
    draw_text(
        hdc,
        "X1",
        ink_position.unwrap_or(device),
        DT_SINGLELINE
            | DT_NOPREFIX
            | if ink_position.is_some() {
                DT_LEFT
            } else {
                DT_CENTER | DT_VCENTER
            },
        BG,
        badge_font,
    );
    let _ = RestoreDC(hdc, saved);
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

    let dpi = control_dpi_for_window(hwnd);
    let extra = if st.log_expanded {
        ((rc.bottom * 96 + dpi as i32 / 2) / dpi as i32 - WIN_H - TITLE_H).max(88)
    } else {
        0
    };
    logical_dc(hdc, dpi);
    let font_title = font(30, FW_BOLD.0 as i32, dpi);
    let font_sub = font(15, FW_NORMAL.0 as i32, dpi);
    let font_bold = font(15, FW_SEMIBOLD.0 as i32, dpi);
    let glyph = icon_font(24, dpi);
    let titlebar = CreateSolidBrush(COLORREF(0x00301B17));
    FillRect(hdc, &rect(0, 0, WIN_W, TITLE_H), titlebar);
    let _ = DeleteObject(titlebar);
    gradient(hdc, rect(0, TITLE_H, WIN_W, TITLE_H + 2), ACCENT, BLUE, 0);
    draw_title_badge(hdc, font_bold);
    draw_text(
        hdc,
        if st.uninstall_mode {
            "Uninstall"
        } else {
            "Setup"
        },
        rect(68, 8, 510, 31),
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        TEXT,
        font_bold,
    );
    draw_text(
        hdc,
        "Celestia-X1 Desktop Shell",
        rect(68, 29, 510, 49),
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        TEXT_MUTED,
        font_sub,
    );
    let icon = LoadImageW(
        GetModuleHandleW(None)
            .ok()
            .map(HINSTANCE::from)
            .unwrap_or_default(),
        windows::core::PCWSTR(1usize as *const u16),
        IMAGE_ICON,
        scale(64, dpi),
        scale(64, dpi),
        LR_DEFAULTCOLOR,
    );
    if let Ok(icon) = icon {
        let saved = SaveDC(hdc);
        SetMapMode(hdc, MM_TEXT);
        let _ = DrawIconEx(
            hdc,
            scale(42, dpi),
            scale(82, dpi),
            HICON(icon.0),
            scale(64, dpi),
            scale(64, dpi),
            0,
            None,
            DI_NORMAL,
        );
        let _ = RestoreDC(hdc, saved);
        let _ = DestroyIcon(HICON(icon.0));
    }
    draw_text(
        hdc,
        if st.uninstall_mode {
            "Celestia-X1 Uninstall"
        } else {
            "Celestia-X1 Setup"
        },
        rect(126, 82, 686, 121),
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        TEXT,
        font_title,
    );
    draw_text(
        hdc,
        "Your desktop shell, with a fresh start.",
        rect(128, 122, 686, 146),
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        TEXT_MUTED,
        font_sub,
    );
    for bounds in [
        rect(38, 158, 682, 232),
        rect(38, 310, 682, 364),
        rect(38, 442, 682, 486 + extra),
    ] {
        rounded_rect(hdc, bounds, OUTLINE, 18);
        rounded_rect(
            hdc,
            rect(
                bounds.left + 1,
                bounds.top + 1,
                bounds.right - 1,
                bounds.bottom - 1,
            ),
            SURFACE,
            16,
        );
    }
    draw_text(
        hdc,
        "\u{E8B7}",
        rect(51, 177, 89, 214),
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        ACCENT,
        glyph,
    );
    draw_text(
        hdc,
        "Launch Celestia-X1 after you log in to Windows.",
        rect(76, 278, 682, 299),
        DT_LEFT | DT_SINGLELINE | DT_VCENTER,
        TEXT_MUTED,
        font_sub,
    );
    let status_color = if st.status_is_error {
        ERROR
    } else if st.completed {
        SUCCESS
    } else {
        ACCENT
    };
    draw_text(
        hdc,
        if st.status_is_error {
            "\u{E783}"
        } else if st.completed {
            "\u{E73E}"
        } else if st.busy {
            "\u{E895}"
        } else {
            "\u{E946}"
        },
        // Fluent icon ink sits above text caps when their font line boxes are centered equally.
        rect(50, 324, 75, 357),
        DT_CENTER | DT_SINGLELINE | DT_VCENTER,
        status_color,
        glyph,
    );
    if st.log_expanded {
        draw_text(
            hdc,
            if st.activity.is_empty() {
                "Operation details will appear here."
            } else {
                &st.activity
            },
            rect(54, 496, 666, 520),
            DT_LEFT | DT_SINGLELINE | DT_VCENTER,
            if st.status_is_error {
                ERROR
            } else {
                TEXT_MUTED
            },
            font_sub,
        );
        rounded_rect(hdc, rect(54, 524, 666, 529), OUTLINE, 5);
        if st.busy {
            let x = 54 + ((st.progress_tick % 70) as i32 * 500 / 70);
            rounded_rect(hdc, rect(x, 524, x + 112, 529), ACCENT, 5);
        } else if st.completed {
            rounded_rect(hdc, rect(54, 524, 666, 529), SUCCESS, 5);
        }
    }
    let footer = 502 + extra;
    SetDCBrushColor(hdc, OUTLINE);
    FillRect(
        hdc,
        &rect(38, footer - 3, 682, footer - 2),
        windows::Win32::Graphics::Gdi::HBRUSH(GetStockObject(DC_BRUSH).0),
    );
    draw_text(hdc, "Settings are per user. Program Files changes and the keyboard/network usage helper require administrator approval.", rect(38, footer + 5, 682, footer + 43), DT_LEFT | DT_WORDBREAK, TEXT_MUTED, font_sub);
    for object in [font_title, font_sub, font_bold, glyph] {
        let _ = DeleteObject(object);
    }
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
            if INFO_CONTROLS.iter().any(|c| c.0 == id) || id == LOG_TEXT {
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
            LRESULT(title_hit_test(x, y, control_dpi_for_window(hwnd)) as isize)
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
            resize_for_log(hwnd);
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == WORK_TIMER => {
            poll_operation(hwnd);
            finish_operation(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == FEEDBACK_TIMER => {
            let _ = KillTimer(hwnd, FEEDBACK_TIMER);
            if let Ok(button) = GetDlgItem(hwnd, COPY_LOG as i32) {
                let _ = SetWindowTextW(button, w!("Copy &Log"));
            }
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
            } else {
                if let Some(state) = STATE.lock().unwrap().as_mut() {
                    state.status = "Setup is still working. Please wait before closing.".into();
                    state.append_log("Setup is still working. Wait for the operation to finish before closing this window.");
                }
                repaint_now(hwnd);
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
                    start_operation_inner(hwnd, "Choosing install folder...", false, move || {
                        WorkerResult::Browse(pick_folder_via_dialog(&dir))
                    });
                }
                AUTOSTART => {
                    if let Some(s) = STATE.lock().unwrap().as_mut() {
                        s.autostart = !s.autostart;
                    }
                }
                INSTALL => start_install(hwnd),
                LOG_TOGGLE => {
                    if let Some(state) = STATE.lock().unwrap().as_mut() {
                        state.log_expanded = !state.log_expanded;
                    }
                    resize_for_log(hwnd);
                    repaint_now(hwnd);
                }
                COPY_LOG => {
                    let log = STATE
                        .lock()
                        .unwrap()
                        .as_ref()
                        .map(|s| s.log.clone())
                        .unwrap_or_default();
                    match copy_log_to_clipboard(hwnd, &log) {
                        Ok(()) => {
                            if let Ok(button) = GetDlgItem(hwnd, COPY_LOG as i32) {
                                let _ = SetWindowTextW(button, w!("Copied"));
                            }
                            SetTimer(hwnd, FEEDBACK_TIMER, 2000, None);
                        }
                        Err(error) => {
                            if let Some(state) = STATE.lock().unwrap().as_mut() {
                                state.append_log(&format!("Copy Log failed. {error:#}"));
                                state.log_expanded = true;
                            }
                            resize_for_log(hwnd);
                            repaint_now(hwnd);
                        }
                    }
                }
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
                shell_path_text(&s.install_dir),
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
        let expanded = STATE
            .lock()
            .unwrap()
            .as_ref()
            .map(|s| s.log_expanded)
            .unwrap_or(false);
        if let Ok(button) = GetDlgItem(hwnd, LOG_TOGGLE as i32) {
            let label = if expanded { "&Hide" } else { "Sh&ow" };
            if window_text(button) != label {
                let label = wide(label);
                let _ = SetWindowTextW(button, windows::core::PCWSTR(label.as_ptr()));
            }
        }
        sync_log_control(hwnd);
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
            .map(|()| format!("Installed to {}", shell_path_text(&dir)))
            .map_err(|e| anyhow::anyhow!("Install failed: {e:#}")),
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
                .map(|()| "Uninstall completed. Configuration was kept. Setup removal finishes when this window closes if it is in the installation folder.".into())
                .map_err(|e| anyhow::anyhow!("Uninstall failed: {e:#}")),
        )
    });
}

fn start_operation(
    hwnd: HWND,
    status: &str,
    operation: impl FnOnce() -> WorkerResult + Send + 'static,
) {
    start_operation_inner(hwnd, status, true, operation);
}

fn start_operation_inner(
    hwnd: HWND,
    status: &str,
    record_log: bool,
    operation: impl FnOnce() -> WorkerResult + Send + 'static,
) {
    {
        let mut g = STATE.lock().unwrap();
        let Some(s) = g.as_mut() else { return };
        if s.busy {
            return;
        }
        // Start notification first: no operation may run if the UI cannot observe its completion.
        if unsafe { SetTimer(hwnd, WORK_TIMER, 100, None) } == 0 {
            s.status = "Could not start the operation completion timer.".into();
            s.status_is_error = true;
            s.append_log("Could not start the operation completion timer. No installation changes were made.");
            s.log_expanded = true;
        } else {
            let (sender, receiver) = mpsc::channel();
            match std::thread::Builder::new()
                .name("installer-operation".into())
                .spawn(move || with_operation_log(sender, operation))
            {
                Ok(worker) => {
                    s.worker = Some(worker);
                    s.busy = true;
                    s.status = status.into();
                    s.status_is_error = false;
                    s.completed = false;
                    if record_log {
                        s.log_expanded = true;
                        s.append_log(status);
                        s.activity = status.into();
                    }
                    s.log_events = Some(receiver);
                }
                Err(error) => {
                    unsafe {
                        let _ = KillTimer(hwnd, WORK_TIMER);
                    }
                    s.status = format!("Could not start the operation: {error}");
                    s.status_is_error = true;
                    s.append_log(&format!("Could not start the operation. {error}"));
                    s.log_expanded = true;
                }
            }
        }
    }
    unsafe {
        resize_for_log(hwnd);
    }
    repaint_now(hwnd);
}

fn poll_operation(hwnd: HWND) {
    let changed = {
        let mut guard = STATE.lock().unwrap();
        let Some(state) = guard.as_mut() else { return };
        let messages = state
            .log_events
            .as_ref()
            .map(|events| events.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        let changed = !messages.is_empty();
        for event in messages {
            if let Some(line) = event
                .message
                .lines()
                .filter(|line| !line.trim().is_empty())
                .last()
            {
                state.activity = line.trim().into();
            }
            state.append_log(&event.message);
        }
        state.progress_tick = state.progress_tick.wrapping_add(1);
        changed
    };
    if changed {
        repaint_now(hwnd);
    } else {
        unsafe {
            let expanded = STATE
                .lock()
                .unwrap()
                .as_ref()
                .map(|s| s.log_expanded)
                .unwrap_or(false);
            if expanded {
                let dpi = control_dpi_for_window(hwnd);
                let _ = InvalidateRect(
                    hwnd,
                    Some(&rect(
                        scale(54, dpi),
                        scale(523, dpi),
                        scale(666, dpi),
                        scale(530, dpi),
                    )),
                    false,
                );
            }
        }
    }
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
    poll_operation(hwnd);
    unsafe {
        let _ = KillTimer(hwnd, WORK_TIMER);
    }
    if let Some(s) = STATE.lock().unwrap().as_mut() {
        s.busy = false;
        s.status_is_error = false;
        s.log_events = None;
        match result {
            WorkerResult::Browse(picked) => {
                if let Some(dir) = picked {
                    s.install_dir = dir;
                }
                s.status.clear();
            }
            WorkerResult::Complete(Ok(status)) => {
                s.append_log(&status);
                s.activity = status.clone();
                s.status = status;
                s.completed = true;
            }
            WorkerResult::Complete(Err(error)) => {
                s.status = format!("{error:#}");
                s.status_is_error = true;
                s.log_expanded = true;
                let error = format!("Operation failed. {error:#}");
                s.append_log(&error);
                s.activity =
                    "Operation failed. Review the log, resolve the problem, then try again.".into();
            }
        }
    }
    unsafe {
        resize_for_log(hwnd);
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

fn initial_state(
    sandbox_root: Option<&Path>,
    uninstall_mode: bool,
    manifest: Option<InstallManifest>,
    current_run: Option<&str>,
) -> AppState {
    let manifest = manifest.filter(|m| {
        m.sandbox_mode == sandbox_root.is_some()
            && crate::validate_manifest_paths(m, sandbox_root).is_ok()
    });
    let install_dir = manifest
        .as_ref()
        .map(|m| PathBuf::from(&m.install_dir))
        .unwrap_or_else(|| {
            sandbox_root
                .map(|sb| sb.join("InstalledApp"))
                .unwrap_or_else(default_install_dir)
        });
    let autostart = current_run.is_some_and(|command| {
        let command = command.trim();
        let executable = command
            .strip_prefix('"')
            .and_then(|command| command.strip_suffix('"'))
            .unwrap_or(command);
        match (
            crate::canonical_destination(Path::new(executable)),
            crate::canonical_destination(&install_dir.join("Celestia-X1.exe")),
        ) {
            (Ok(actual), Ok(expected)) => actual
                .as_os_str()
                .eq_ignore_ascii_case(expected.as_os_str()),
            _ => false,
        }
    });
    AppState {
        install_dir,
        autostart,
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
        ..Default::default()
    }
}

pub fn run_gui(sandbox_root: Option<&Path>, uninstall_mode: bool) -> Result<()> {
    let manifest = std::fs::read_to_string(backup_manifest_path(sandbox_root))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok());
    let current_run = sandbox_root
        .is_none()
        .then(|| crate::reg_get_sz(crate::RUN_SUBKEY, crate::RUN_VALUE_NAME))
        .flatten();
    *STATE.lock().unwrap() = Some(initial_state(
        sandbox_root,
        uninstall_mode,
        manifest,
        current_run.as_deref(),
    ));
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
        let work = work_area(None);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        let dpi = fit_dpi(work, GetDpiForSystem().max(96));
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
            work.left + (work.right - work.left - width) / 2,
            work.top + (work.bottom - work.top - height) / 2,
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
        if STATE
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|state| state.autostart)
        {
            SendMessageW(
                GetDlgItem(hwnd, AUTOSTART as i32)?,
                BM_SETCHECK,
                WPARAM(1),
                LPARAM(0),
            );
        }
        if let Err(error) = create_info_controls(hwnd, HINSTANCE::from(instance)) {
            let _ = DestroyWindow(hwnd);
            return Err(error);
        }
        layout_controls(hwnd, dpi);
        SendMessageW(
            hwnd,
            WM_CHANGEUISTATE,
            WPARAM((UIS_SET | ((UISF_HIDEACCEL | UISF_HIDEFOCUS) << 16)) as usize),
            LPARAM(0),
        );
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
    use windows::Win32::UI::Controls::EM_GETRECT;
    static UI_TEST_LOCK: Mutex<()> = Mutex::new(());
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
    fn title_badge_centers_visible_ink_at_common_dpi() {
        unsafe {
            let mut dib = Dib::new();
            let background = ((ACCENT.0 & 0xff) << 16) | (ACCENT.0 & 0xff00) | (ACCENT.0 >> 16);
            for dpi in [96, 120, 144, 192] {
                dib.pixels().fill(background);
                let saved = SaveDC(dib.dc);
                logical_dc(dib.dc, dpi);
                let badge_font = font(15, FW_SEMIBOLD.0 as i32, dpi);
                draw_title_badge(dib.dc, badge_font);
                let _ = RestoreDC(dib.dc, saved);
                assert!(DeleteObject(badge_font).as_bool());
                let mut ink = rect(i32::MAX, i32::MAX, i32::MIN, i32::MIN);
                let pixels = dib.pixels();
                for y in scale(11, dpi)..scale(47, dpi) {
                    for x in scale(18, dpi)..scale(54, dpi) {
                        if pixels[(y * 1240 + x) as usize] & 0xffffff != background {
                            ink.left = ink.left.min(x);
                            ink.right = ink.right.max(x);
                            ink.top = ink.top.min(y);
                            ink.bottom = ink.bottom.max(y);
                        }
                    }
                }
                assert!(
                    ink.left <= ink.right && ink.top <= ink.bottom,
                    "X1 ink is missing"
                );
                assert!(
                    (ink.left + ink.right - scale(18, dpi) - scale(54, dpi) + 1).abs() <= 2,
                    "X1 horizontal ink center drifted at {dpi} DPI: {ink:?}"
                );
                assert!(
                    (ink.top + ink.bottom - scale(11, dpi) - scale(47, dpi) + 1).abs() <= 2,
                    "X1 vertical ink center drifted at {dpi} DPI: {ink:?}"
                );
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
        let _ui_lock = UI_TEST_LOCK.lock().unwrap();
        *STATE.lock().unwrap() = Some(AppState::default());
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
                windows::Win32::UI::WindowsAndMessaging::WS_POPUP,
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
                STATE.lock().unwrap().as_mut().unwrap().uninstall_mode = id == UNINSTALL;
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
                    SetWindowPos(
                        hwnd,
                        None,
                        0,
                        0,
                        scale(WIN_W, dpi),
                        scale(WIN_H + TITLE_H, dpi),
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    )
                    .unwrap();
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
                    SendMessageW(button, WM_SETFOCUS, WPARAM(0), LPARAM(0));
                    assert_ne!(
                        SendMessageW(button, BM_GETSTATE, WPARAM(0), LPARAM(0)).0 as u32
                            & BST_FOCUS,
                        0
                    );
                    SendMessageW(
                        button,
                        WM_UPDATEUISTATE,
                        WPARAM((UIS_SET | (UISF_HIDEFOCUS << 16)) as usize),
                        LPARAM(0),
                    );
                    dib.pixels().fill(0);
                    paint_button(button, dib.dc, id, false);
                    let mouse_focus = dib.pixels().to_vec();
                    SendMessageW(button, WM_KILLFOCUS, WPARAM(0), LPARAM(0));
                    dib.pixels().fill(0);
                    paint_button(button, dib.dc, id, false);
                    assert_eq!(
                        dib.pixels(),
                        mouse_focus,
                        "mouse focus changed {id} at {dpi} DPI"
                    );
                    SendMessageW(button, WM_SETFOCUS, WPARAM(0), LPARAM(0));
                    SendMessageW(
                        button,
                        WM_UPDATEUISTATE,
                        WPARAM(
                            (windows::Win32::UI::WindowsAndMessaging::UIS_CLEAR
                                | (UISF_HIDEFOCUS << 16)) as usize,
                        ),
                        LPARAM(0),
                    );
                    dib.pixels().fill(0);
                    SendMessageW(button, WM_PRINTCLIENT, WPARAM(dib.dc.0 as usize), LPARAM(0));
                    let primary = matches!(id, INSTALL | UNINSTALL);
                    let ring_y = scale(if primary { 1 } else { 2 }, dpi);
                    for x in scale(12, dpi)..scale(width - 12, dpi).min(1240) {
                        assert_eq!(
                            GetPixel(dib.dc, x, ring_y),
                            ACCENT,
                            "keyboard focus is not solid on {id} at {dpi} DPI"
                        );
                    }
                    if primary {
                        assert_eq!(
                            GetPixel(dib.dc, scale(width / 2, dpi), scale(2, dpi)),
                            BG,
                            "primary focus ring has no contrast gap"
                        );
                    }
                    SendMessageW(button, WM_KILLFOCUS, WPARAM(0), LPARAM(0));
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
                assert_font(dib.dc, text_font, 15, dpi);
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
                        assert_eq!(
                            dib.pixels()[0] & 0xffffff,
                            ((SURFACE.0 & 255) << 16) | (SURFACE.0 & 0xff00) | (SURFACE.0 >> 16)
                        );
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
        let _ui_lock = UI_TEST_LOCK.lock().unwrap();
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
            ..Default::default()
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
            for (input, expected) in [
                (r"\\?\E:\Apps\Celestia-X1", r"E:\Apps\Celestia-X1"),
                (
                    r"\\?\C:\Program Files\Celestia-X1",
                    r"C:\Program Files\Celestia-X1",
                ),
                (
                    r"\\?\UNC\server\共有\Celestia-X1",
                    r"\\server\共有\Celestia-X1",
                ),
                (r"C:\アプリ\Celestia-X1", r"C:\アプリ\Celestia-X1"),
            ] {
                STATE.lock().unwrap().as_mut().unwrap().install_dir = PathBuf::from(input);
                repaint_now(hwnd);
                assert_info_text(hwnd, INSTALL_PATH, expected);
                assert_eq!(
                    STATE.lock().unwrap().as_ref().unwrap().install_dir,
                    Path::new(input)
                );
            }
            STATE.lock().unwrap().as_mut().unwrap().install_dir =
                PathBuf::from("isolated-ui-self-check");
            repaint_now(hwnd);
            let status_control = GetDlgItem(hwnd, STATUS as i32).unwrap();
            for dpi in [96, 120, 144, 192] {
                layout_controls(hwnd, dpi);
                for text in ["Ready to install.", "A long error message "] {
                    let text = if text.starts_with("A long") {
                        text.repeat(40)
                    } else {
                        text.into()
                    };
                    let wide = wide(&text);
                    SetWindowTextW(status_control, windows::core::PCWSTR(wide.as_ptr())).unwrap();
                    let mut format = RECT::default();
                    SendMessageW(
                        status_control,
                        EM_GETRECT,
                        WPARAM(0),
                        LPARAM((&mut format as *mut RECT) as isize),
                    );
                    let mut client = RECT::default();
                    GetClientRect(status_control, &mut client).unwrap();
                    assert!(format.bottom <= client.bottom);
                    if text.starts_with("Ready") {
                        assert!(
                            format.top > 0,
                            "single-line status was not centered at {dpi} DPI"
                        );
                    } else {
                        assert_eq!(format.top, 0, "long error lost vertical space at {dpi} DPI");
                    }
                }
            }
            layout_controls(hwnd, GetDpiForWindow(hwnd).max(96));
            repaint_now(hwnd);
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
                crate::operation_log(format_args!("Actual worker event"));
                gate.recv().unwrap();
                WorkerResult::Complete(Ok("Fake operation complete".into()))
            });
            assert!(STATE.lock().unwrap().as_ref().unwrap().busy);
            assert!(!IsWindowEnabled(checkbox).as_bool());
            assert_info_text(hwnd, STATUS, "Fake operation...");
            assert!(STATE.lock().unwrap().as_ref().unwrap().log_expanded);
            STATE.lock().unwrap().as_mut().unwrap().log_expanded = false;
            resize_for_log(hwnd);
            assert_info_text(hwnd, INSTALL_PATH, "isolated-ui-self-check");
            start_operation(hwnd, "Duplicate must not run", || {
                panic!("duplicate operation started")
            });
            SendMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            assert!(IsWindow(hwnd).as_bool());
            assert_info_text(
                hwnd,
                STATUS,
                "Setup is still working. Please wait before closing.",
            );
            assert!(!STATE.lock().unwrap().as_ref().unwrap().log_expanded);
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
            {
                let guard = STATE.lock().unwrap();
                let state = guard.as_ref().unwrap();
                assert!(
                    !state.log_expanded,
                    "manual collapse must survive completion"
                );
                assert!(state.completed);
                assert!(state.log.contains("Actual worker event"));
                assert!(state.log.contains("Fake operation complete"));
            }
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
            assert!(
                STATE.lock().unwrap().as_ref().unwrap().log_expanded,
                "failure must reveal its diagnostic log"
            );
            assert!(!STATE.lock().unwrap().as_ref().unwrap().completed);
            let log = GetDlgItem(hwnd, LOG_TEXT as i32).unwrap();
            {
                let mut guard = STATE.lock().unwrap();
                let state = guard.as_mut().unwrap();
                for line in 0..100 {
                    state.append_log(&format!("scroll check {line}"));
                }
            }
            sync_log_control(hwnd);
            assert!(window_text(log).contains("scroll check 99"));
            SendMessageW(log, EM_SETSEL, WPARAM(4), LPARAM(12));
            SendMessageW(log, EM_LINESCROLL, WPARAM(0), LPARAM(-1000));
            let first = SendMessageW(log, EM_GETFIRSTVISIBLELINE, WPARAM(0), LPARAM(0));
            STATE
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .append_log("new event while reading old details");
            sync_log_control(hwnd);
            assert_eq!(
                SendMessageW(log, EM_GETFIRSTVISIBLELINE, WPARAM(0), LPARAM(0)),
                first,
                "new logs must preserve reading position"
            );
            let mut selected_start = 0u32;
            let mut selected_end = 0u32;
            SendMessageW(
                log,
                EM_GETSEL,
                WPARAM((&mut selected_start as *mut u32) as usize),
                LPARAM((&mut selected_end as *mut u32) as isize),
            );
            assert_eq!((selected_start, selected_end), (4, 12));
            STATE.lock().unwrap().as_mut().unwrap().log_expanded = false;
            STATE
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .append_log("event while collapsed");
            sync_log_control(hwnd);
            assert!(!window_text(log).contains("event while collapsed"));
            STATE.lock().unwrap().as_mut().unwrap().log_expanded = true;
            sync_log_control(hwnd);
            assert!(window_text(log).contains("event while collapsed"));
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
    fn initial_state_preserves_custom_install_and_current_startup_preference() {
        let sandbox = std::env::temp_dir().join("cx1-gui-preferences-fixture");
        let target = sandbox.join("Custom Celestia");
        let mut manifest = InstallManifest {
            version: "test".into(),
            installed_at_utc: String::new(),
            install_dir: target.to_string_lossy().into_owned(),
            config_dir: sandbox.join("UserConfig").to_string_lossy().into_owned(),
            start_menu_dir: sandbox.join("StartMenu").to_string_lossy().into_owned(),
            sandbox_mode: true,
            helper_registered: false,
            original_taskbar_state: 0,
            previous_run_value: None,
            written_run_value: None,
            previous_winlogon_shell: None,
            created_shortcuts: Vec::new(),
            installed_entries: vec![target.join("missing.dll").to_string_lossy().into_owned()],
        };
        let startup = format!("\"{}\"", target.join("Celestia-X1.exe").display());
        let state = initial_state(
            Some(&sandbox),
            false,
            Some(manifest.clone()),
            Some(&startup),
        );
        assert_eq!(state.install_dir, target);
        assert!(
            state.autostart,
            "Current Run entry takes precedence over stale manifest metadata"
        );
        manifest.written_run_value = Some(startup);
        for current_run in [None, Some("C:\\Other\\Celestia-X1.exe")] {
            let state = initial_state(Some(&sandbox), false, Some(manifest.clone()), current_run);
            assert_eq!(state.install_dir, target);
            assert!(
                !state.autostart,
                "Disabled or retargeted startup must stay disabled"
            );
        }
        let state = initial_state(Some(&sandbox), true, Some(manifest.clone()), None);
        assert_eq!(state.install_dir, target);
        assert!(state.uninstall_mode);
        let canonical_target = crate::canonical_destination(&target).unwrap();
        manifest.install_dir = canonical_target.to_string_lossy().into_owned();
        let state = initial_state(Some(&sandbox), false, Some(manifest.clone()), None);
        assert_eq!(state.install_dir, canonical_target);
        assert_eq!(
            shell_path_text(&state.install_dir),
            shell_path_text(&target)
        );
        manifest.install_dir = sandbox
            .parent()
            .unwrap()
            .join("outside-sandbox")
            .to_string_lossy()
            .into_owned();
        let state = initial_state(Some(&sandbox), false, Some(manifest), None);
        assert_eq!(state.install_dir, sandbox.join("InstalledApp"));
        assert!(!state.autostart);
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
            ..Default::default()
        };
        for (id, ..) in CONTROLS {
            assert_eq!(state.control_enabled(id), id != COPY_LOG);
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
        assert!(state.control_enabled(LOG_TOGGLE));
        assert!(!state.control_enabled(COPY_LOG));
        state.log = "diagnostic".into();
        assert!(state.control_enabled(COPY_LOG));
    }

    #[test]
    fn diagnostic_buffer_is_timestamped_bounded_and_unicode_safe() {
        let mut state = AppState::default();
        state.append_log("Preparing installation\nChecking target");
        assert_eq!(state.log.lines().count(), 2);
        assert!(state
            .log
            .lines()
            .all(|line| line.starts_with('[') && line.as_bytes()[9] == b']'));
        assert!(state.log_dirty);
        for _ in 0..5000 {
            state.append_log("エラー — diagnostic that remains valid after trimming");
        }
        assert!(state.log.len() <= LOG_LIMIT);
        assert!(state.log.starts_with('['));
        assert!(state.log.ends_with("after trimming\r\n"));
        assert!(!state.log.contains("Preparing installation"));
        let clipboard = wide(&state.log);
        assert_eq!(clipboard.last(), Some(&0));
        assert_eq!(
            String::from_utf16(&clipboard[..clipboard.len() - 1]).unwrap(),
            state.log
        );
    }

    #[test]
    fn log_height_preserves_actions_and_footer_at_common_dpi() {
        for dpi in [96, 120, 144] {
            let extra = log_extra_height(1040, dpi);
            assert!(extra >= 88 && extra <= 210);
            assert!(scale(WIN_H + TITLE_H + extra, dpi) <= 1040);
            assert!(536 + extra - 64 < WIN_H + TITLE_H + extra);
            assert!(CONTROLS
                .iter()
                .all(|(_, _, _, y, _, height)| y + height <= 486));
        }
    }

    #[test]
    fn cosmic_layout_review_captures() {
        let Some(output) = std::env::var_os("CELESTIA_INSTALLER_REVIEW_DIR").map(PathBuf::from)
        else {
            return;
        };
        let _ui_lock = UI_TEST_LOCK.lock().unwrap();
        std::fs::create_dir_all(&output).unwrap();
        unsafe {
            let instance = GetModuleHandleW(None).unwrap();
            let class = w!("CelestiaInstallerCosmicReviewFixture");
            assert_ne!(
                RegisterClassExW(&WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(wnd_proc),
                    hInstance: instance.into(),
                    lpszClassName: class,
                    ..Default::default()
                }),
                0
            );
            for dpi in [96, 120, 144] {
                for (name, expanded, busy, completed, failed) in [
                    ("ready", false, false, false, false),
                    ("working", true, true, false, false),
                    ("completed", true, false, true, false),
                    ("failed", true, false, false, true),
                ] {
                    *STATE.lock().unwrap() = Some(AppState {
                        install_dir: output.join("IsolatedApp"),
                        status: if failed {
                            "Fixture failure. Resolve the problem and try again."
                        } else if completed {
                            "Installation completed."
                        } else if busy {
                            "Installing Celestia-X1..."
                        } else {
                            "Ready to install."
                        }
                        .into(),
                        log_expanded: expanded,
                        busy,
                        completed,
                        status_is_error: failed,
                        activity: if failed {
                            "Fixture failure. Review the log for details."
                        } else if completed {
                            "Installation completed."
                        } else {
                            "Preparing installation..."
                        }
                        .into(),
                        ..Default::default()
                    });
                    if expanded {
                        let mut guard = STATE.lock().unwrap();
                        let state = guard.as_mut().unwrap();
                        state
                            .append_log("UI review fixture. No installation operation is running.");
                        state.append_log(if failed {
                            "Simulated error state for visual review."
                        } else if completed {
                            "Simulated completed state for visual review."
                        } else {
                            "Simulated worker stage for visual review."
                        });
                    }
                    let extra = if expanded {
                        log_extra_height(1040, dpi)
                    } else {
                        0
                    };
                    let width = scale(WIN_W, dpi);
                    let height = scale(WIN_H + TITLE_H + extra, dpi);
                    let hwnd = CreateWindowExW(
                        Default::default(),
                        class,
                        w!("Isolated installer review fixture"),
                        windows::Win32::UI::WindowsAndMessaging::WS_POPUP | WS_CLIPCHILDREN,
                        0,
                        0,
                        width,
                        height,
                        None,
                        None,
                        HINSTANCE::from(instance),
                        None,
                    )
                    .unwrap();
                    for (id, label, x, y, width, height) in CONTROLS {
                        let label = wide(label);
                        let control = CreateWindowExW(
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
                            scale(x, dpi),
                            scale(y, dpi),
                            scale(width, dpi),
                            scale(height, dpi),
                            hwnd,
                            HMENU(id as *mut _),
                            HINSTANCE::from(instance),
                            None,
                        )
                        .unwrap();
                        assert!(SetWindowSubclass(control, Some(button_proc), id, 0).as_bool());
                    }
                    create_info_controls(hwnd, HINSTANCE::from(instance)).unwrap();
                    layout_controls(hwnd, dpi);
                    SendMessageW(
                        hwnd,
                        WM_CHANGEUISTATE,
                        WPARAM((UIS_SET | ((UISF_HIDEACCEL | UISF_HIDEFOCUS) << 16)) as usize),
                        LPARAM(0),
                    );
                    repaint_now(hwnd);
                    let dc = CreateCompatibleDC(None);
                    let mut data = std::ptr::null_mut();
                    let bitmap = CreateDIBSection(
                        dc,
                        &BITMAPINFO {
                            bmiHeader: BITMAPINFOHEADER {
                                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                                biWidth: width,
                                biHeight: -height,
                                biPlanes: 1,
                                biBitCount: 32,
                                biCompression: BI_RGB.0,
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                        DIB_RGB_COLORS,
                        &mut data,
                        None,
                        0,
                    )
                    .unwrap();
                    let old = SelectObject(dc, bitmap);
                    let saved = SaveDC(dc);
                    paint_window(hwnd, dc);
                    let _ = RestoreDC(dc, saved);
                    for (id, _, x, y, _, _) in CONTROLS {
                        if id == COPY_LOG && !expanded {
                            continue;
                        }
                        let control = GetDlgItem(hwnd, id as i32).unwrap();
                        let saved = SaveDC(dc);
                        let _ = SetViewportOrgEx(dc, scale(x, dpi), scale(y, dpi), None);
                        paint_button(control, dc, id, false);
                        let _ = RestoreDC(dc, saved);
                    }
                    for (id, x, y, width, height) in INFO_CONTROLS
                        .into_iter()
                        .chain(expanded.then_some((LOG_TEXT, 54, 536, 612, extra - 64)))
                    {
                        let control = GetDlgItem(hwnd, id as i32).unwrap();
                        let font = HFONT(
                            SendMessageW(control, WM_GETFONT, WPARAM(0), LPARAM(0)).0 as *mut _,
                        );
                        let mut bounds = rect(
                            scale(x, dpi),
                            scale(y, dpi),
                            scale(x + width, dpi),
                            scale(y + height, dpi),
                        );
                        if id == STATUS {
                            let mut format = RECT::default();
                            SendMessageW(
                                control,
                                EM_GETRECT,
                                WPARAM(0),
                                LPARAM((&mut format as *mut RECT) as isize),
                            );
                            bounds.top += format.top;
                        }
                        draw_text(
                            dc,
                            &window_text(control),
                            bounds,
                            DT_LEFT
                                | DT_NOPREFIX
                                | if matches!(id, STATUS | LOG_TEXT) {
                                    DT_WORDBREAK
                                } else {
                                    DT_SINGLELINE | DT_VCENTER
                                },
                            info_text_color(id),
                            font,
                        );
                    }
                    assert!(GdiFlush().as_bool());
                    let size = (width * height * 4) as usize;
                    let pixels = std::slice::from_raw_parts(data.cast::<u8>(), size);
                    if name == "ready" {
                        let mut centers = Vec::new();
                        for (left, right, color) in [(50, 75, ACCENT), (80, 128, TEXT_MUTED)] {
                            let (mut top, mut bottom) = (height, 0);
                            for y in scale(321, dpi)..scale(361, dpi) {
                                for x in scale(left, dpi)..scale(right, dpi) {
                                    let offset = ((y * width + x) * 4) as usize;
                                    let distance = (0..3)
                                        .map(|i| {
                                            (i32::from(pixels[offset + 2 - i])
                                                - ((color.0 >> (8 * i)) & 255) as i32)
                                                .abs()
                                        })
                                        .sum::<i32>();
                                    if distance < 50 {
                                        top = top.min(y);
                                        bottom = bottom.max(y);
                                    }
                                }
                            }
                            assert!(top <= bottom, "status ink missing at {dpi} DPI");
                            centers.push(top + bottom);
                        }
                        assert!(
                            (centers[0] - centers[1]).abs() <= 4,
                            "status icon and caption are not aligned at {dpi} DPI"
                        );
                    }
                    let mut bmp = Vec::with_capacity(54 + size);
                    bmp.extend_from_slice(b"BM");
                    bmp.extend_from_slice(&((54 + size) as u32).to_le_bytes());
                    bmp.extend_from_slice(&[0; 4]);
                    bmp.extend_from_slice(&54u32.to_le_bytes());
                    bmp.extend_from_slice(&40u32.to_le_bytes());
                    bmp.extend_from_slice(&width.to_le_bytes());
                    bmp.extend_from_slice(&(-height).to_le_bytes());
                    bmp.extend_from_slice(&1u16.to_le_bytes());
                    bmp.extend_from_slice(&32u16.to_le_bytes());
                    bmp.extend_from_slice(&[0; 24]);
                    bmp.extend_from_slice(pixels);
                    std::fs::write(output.join(format!("{name}-{dpi}dpi.bmp")), bmp).unwrap();
                    SelectObject(dc, old);
                    let _ = DeleteObject(bitmap);
                    let _ = DeleteDC(dc);
                    DestroyWindow(hwnd).unwrap();
                }
            }
            windows::Win32::UI::WindowsAndMessaging::UnregisterClassW(
                class,
                HINSTANCE::from(instance),
            )
            .unwrap();
        }
        *STATE.lock().unwrap() = None;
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
