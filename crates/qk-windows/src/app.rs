use qk_core::demo::{BARS, CLAUDE_ICON, CODEX_ICON, DETAIL, EN, ZH};
use std::io;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Shell::*, WindowsAndMessaging::*},
};
use windows_sys::core::w;

const TRAY: u32 = WM_APP + 1;
const EXPANDED: isize = 1;
const CHINESE: isize = 2;
const EMPTY: isize = 4;
const APP_ICON: &[u8] = include_bytes!("../../../windows/Resources/QuotaKite.ico");

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn icon(png: &[u8], size: i32) -> HICON {
    // SAFETY: the embedded assets are complete PNG resources.
    unsafe { CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x30000, size, size, 0) }
}

unsafe fn paint(hwnd: HWND, state: isize) {
    // SAFETY: called during WM_PAINT on the owning thread. Every selected GDI
    // object is restored before deletion, and BeginPaint is paired with EndPaint.
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(hwnd, &mut ps);
        let labels = if state & CHINESE != 0 { ZH } else { EN };
        let dpi = GetDpiForWindow(hwnd) as i32;
        let px = |n: i32| (n * dpi + 48) / 96;
        let font = CreateFontW(
            -px(14),
            0,
            0,
            0,
            400,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            w!("Segoe UI"),
        );
        let old = SelectObject(dc, font);
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, GetSysColor(COLOR_WINDOWTEXT));
        let text = |s: &str, x, y| {
            let mut bounds = RECT {
                left: px(x),
                top: px(y),
                right: px(353),
                bottom: px(y + 23),
            };
            DrawTextW(
                dc,
                wide(s).as_ptr(),
                -1,
                &mut bounds,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX,
            );
        };
        text(labels.title, 18, 12);
        text(labels.quit, 303, 12);
        if state & EMPTY != 0 {
            text(labels.empty, 18, 52);
        } else {
            for (png, y) in [(CLAUDE_ICON, 43), (CODEX_ICON, 103)] {
                let image = icon(png, px(22));
                DrawIconEx(
                    dc,
                    px(18),
                    px(y),
                    image,
                    px(22),
                    px(22),
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
                DestroyIcon(image);
            }
            let expanded = state & EXPANDED != 0;
            text(
                if expanded {
                    "▾  Claude"
                } else {
                    "▸  Claude"
                },
                52,
                43,
            );
            text("65%", 306, 43);
            if expanded {
                text(DETAIL, 20, 72);
            }
            text("Codex", 52, 103);
            text("85%", 306, 103);
            text(labels.usage, 18, 145);
            let brush = GetSysColorBrush(COLOR_HIGHLIGHT);
            for (i, height) in BARS.into_iter().enumerate() {
                let x = 20 + i as i32 * 23;
                let bar = RECT {
                    left: px(x),
                    right: px(x + 19),
                    top: px(226 - height as i32),
                    bottom: px(226),
                };
                FillRect(dc, &bar, brush);
            }
        }
        SelectObject(dc, old);
        DeleteObject(font);
        EndPaint(hwnd, &ps);
    }
}

unsafe fn show(hwnd: HWND, state: isize) {
    // SAFETY: position the app-owned popup within the selected monitor's work area.
    unsafe {
        let mut point = POINT::default();
        GetCursorPos(&mut point);
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(monitor, &mut info);
        let work = info.rcWork;
        let dpi = GetDpiForWindow(hwnd) as i32;
        let width = 360 * dpi / 96;
        let height = (if state & EMPTY == 0 { 246 } else { 96 }) * dpi / 96;
        let x = (point.x - width / 2).min(work.right - width).max(work.left);
        let y = (point.y - height).min(work.bottom - height).max(work.top);
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, width, height, SWP_SHOWWINDOW);
        SetForegroundWindow(hwnd);
        UpdateWindow(hwnd);
    }
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Win32 supplies a live HWND and message arguments. User data is a bitset.
    unsafe {
        let state = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
        match msg {
            TRAY if lparam as u32 == WM_LBUTTONUP || lparam as u32 == WM_RBUTTONUP => {
                if IsWindowVisible(hwnd) == 0 {
                    show(hwnd, state);
                } else {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
            WM_PAINT => paint(hwnd, state),
            WM_LBUTTONUP => {
                let dpi = GetDpiForWindow(hwnd).max(1) as i32;
                let x = (lparam as u16 as i32) * 96 / dpi;
                let y = ((lparam >> 16) as u16 as i32) * 96 / dpi;
                if x >= 294 && y <= 39 {
                    PostQuitMessage(0);
                } else if (40..=70).contains(&y) && state & EMPTY == 0 {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, state ^ EXPANDED);
                    InvalidateRect(hwnd, null(), 1);
                }
            }
            WM_CLOSE => PostQuitMessage(0),
            WM_KEYDOWN if wparam == 27 => {
                ShowWindow(hwnd, SW_HIDE);
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        0
    }
}

pub fn run() -> io::Result<()> {
    let flag = |name| std::env::args().any(|arg| arg == name);
    let mut state = 0;
    if flag("--zh") {
        state |= CHINESE;
    }
    if flag("--empty") {
        state |= EMPTY;
    }
    // Read the first icon directory entry from the bundled ICO.
    let length = u32::from_le_bytes(APP_ICON[14..18].try_into().unwrap()) as usize;
    let offset = u32::from_le_bytes(APP_ICON[18..22].try_into().unwrap()) as usize;
    // SAFETY: class, tray icon, popup and message loop all live on this thread.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let class = WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("QuotaKitePreview"),
            hbrBackground: GetSysColorBrush(COLOR_WINDOW),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        if RegisterClassW(&class) == 0 {
            return Err(io::Error::last_os_error());
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.lpszClassName,
            w!("QuotaKite"),
            WS_POPUP,
            0,
            0,
            360,
            246,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, state);
        let mut tray = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            hIcon: icon(&APP_ICON[offset..offset + length], 16),
            ..Default::default()
        };
        let tip = wide(if state & EMPTY != 0 {
            "QuotaKite"
        } else {
            "QuotaKite  ·  Claude 65%  ·  Codex 85%"
        });
        tray.szTip[..tip.len()].copy_from_slice(&tip);
        let probe = flag("--probe");
        let registered = Shell_NotifyIconW(NIM_ADD, &tray) != 0;
        let result = if tray.hIcon.is_null() || (!registered && !probe) {
            Err(io::Error::other("Tray registration failed"))
        } else if probe {
            // Hosted runners can lack Explorer. Exercise the native panel either way.
            show(hwnd, state);
            SendMessageW(
                hwnd,
                WM_LBUTTONUP,
                0,
                (50 * GetDpiForWindow(hwnd) as isize / 96) << 16,
            );
            UpdateWindow(hwnd);
            if state & EMPTY == 0 && GetWindowLongPtrW(hwnd, GWLP_USERDATA) & EXPANDED == 0 {
                Err(io::Error::other("Row did not expand"))
            } else {
                Ok(())
            }
        } else {
            let mut msg = MSG::default();
            loop {
                match GetMessageW(&mut msg, null_mut(), 0, 0) {
                    -1 => break Err(io::Error::last_os_error()),
                    0 => break Ok(()),
                    _ => {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            }
        };
        if registered {
            Shell_NotifyIconW(NIM_DELETE, &tray);
        }
        DestroyIcon(tray.hIcon);
        DestroyWindow(hwnd);
        result
    }
}
