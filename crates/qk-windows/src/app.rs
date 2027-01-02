use crate::{
    native::dark,
    render::{Bitmap, Renderer, Session, wide},
};
use qk_desktop::*;
use std::{
    cell::{Cell, RefCell},
    io,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::*, Gdi::*},
        System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const TRAY: u32 = WM_APP + 1;
const NOTIFY: u32 = WM_APP + 2;
thread_local! {static HOST:RefCell<Option<Host>>=const{RefCell::new(None)};}
pub struct Host {
    pub hwnd: HWND,
    app: RefCell<App>,
    renderer: Renderer,
    canvas: RefCell<Option<Bitmap>>,
    anchor: Cell<POINT>,
    scale: Cell<f64>,
    tray: Cell<bool>,
    settings: Cell<bool>,
    taskbar: u32,
    controls: RefCell<Controls>,
    probe: bool,
}
#[derive(Default)]
struct Controls {
    buttons: Vec<HWND>,
    tooltip: HWND,
    text: Vec<Vec<u16>>,
    entries: Vec<(Rect, String, usize)>,
    tips: Vec<(Rect, String)>,
    scale: f64,
}
impl Drop for Controls {
    fn drop(&mut self) {
        unsafe {
            if !self.tooltip.is_null() {
                DestroyWindow(self.tooltip);
            }
            for &hwnd in &self.buttons {
                DestroyWindow(hwnd);
            }
        }
    }
}
// Keep the system's native button accessibility provider and hit regions.
// The parent paints each button and handles pointer input on the same frame.
unsafe extern "system" fn child(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if msg == WM_NCHITTEST {
        return HTTRANSPARENT as isize;
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}
impl Controls {
    fn update(&mut self, hwnd: HWND, f: &Frame, scale: f64) {
        let entries: Vec<_> = f
            .hits
            .iter()
            .enumerate()
            .filter_map(|(i, h)| Some((f.visible_area(h)?, h.label.clone(), i)))
            .collect();
        if self.entries == entries && self.tips == f.tips && self.scale == scale {
            return;
        }
        *self = Self {
            entries,
            tips: f.tips.clone(),
            scale,
            buttons: vec![],
            tooltip: null_mut(),
            text: vec![],
        };
        let px = |n: f64| (n * scale).round() as i32;
        // SAFETY: all controls are children of this host and handle only main-thread messages.
        unsafe {
            let instance = GetModuleHandleW(null());
            for (r, label, i) in self.entries.iter().rev() {
                let button = CreateWindowExW(
                    WS_EX_TRANSPARENT,
                    w!("BUTTON"),
                    wide(label).as_ptr(),
                    WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
                    px(r.x),
                    px(r.y),
                    px(r.w),
                    px(r.h),
                    hwnd,
                    (i + 1) as HMENU,
                    instance,
                    null(),
                );
                if !button.is_null() {
                    SetWindowSubclass(button, Some(child), 1, 0);
                    self.buttons.push(button);
                }
            }
            self.tooltip = CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                null(),
                WS_POPUP | TTS_ALWAYSTIP | TTS_NOPREFIX,
                0,
                0,
                0,
                0,
                hwnd,
                null_mut(),
                instance,
                null(),
            );
            SendMessageW(self.tooltip, TTM_SETMAXTIPWIDTH, 0, px(360.) as isize);
            for (i, (r, text)) in self.tips.iter().enumerate() {
                self.text.push(wide(text));
                let tip = TTTOOLINFOW {
                    cbSize: size_of::<TTTOOLINFOW>() as _,
                    uFlags: TTF_SUBCLASS,
                    hwnd,
                    uId: i + 1,
                    rect: RECT {
                        left: px(r.x),
                        top: px(r.y),
                        right: px(r.x + r.w),
                        bottom: px(r.y + r.h),
                    },
                    lpszText: self.text[i].as_mut_ptr(),
                    ..Default::default()
                };
                SendMessageW(self.tooltip, TTM_ADDTOOLW, 0, &tip as *const _ as _);
            }
        }
    }
}
fn cursor() -> POINT {
    let mut p = POINT::default();
    unsafe {
        GetCursorPos(&mut p);
    }
    p
}
fn monitor(anchor: POINT) -> (RECT, f64) {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as _,
        ..Default::default()
    };
    let (mut x, mut y) = (96, 96);
    unsafe {
        let screen = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
        GetMonitorInfoW(screen, &mut info);
        GetDpiForMonitor(screen, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    }
    (info.rcWork, x.max(1) as f64 / 96.)
}
impl Host {
    fn tray_data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: TRAY,
            ..Default::default()
        }
    }
    fn status(&self, a: &App) -> io::Result<()> {
        let mut data = self.tray_data();
        let update = update::available(&a.desktop.settings).is_some();
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
        data.hIcon = self
            .renderer
            .tray(&a.desktop, size, dark(true), update)?
            .icon()?;
        let (_, tip) = a
            .desktop
            .status(now(), update, &self.renderer.measure(a.desktop.zh()));
        for (c, v) in data.szTip.iter_mut().take(127).zip(tip.encode_utf16()) {
            *c = v;
        }
        let registered = unsafe {
            let ok = Shell_NotifyIconW(if self.tray.get() { NIM_MODIFY } else { NIM_ADD }, &data);
            DestroyIcon(data.hIcon);
            ok != 0
        };
        self.tray.set(registered);
        if !registered && !self.probe {
            return Err(io::Error::other("tray registration failed"));
        }
        Ok(())
    }
    fn paint(&self, a: &mut App) -> io::Result<()> {
        if !a.open {
            return Ok(());
        }
        let anchor = self.anchor.get();
        let (area, scale) = monitor(anchor);
        self.scale.set(scale);
        let settings = matches!(a.view.page, Page::Settings(_));
        let changed = self.settings.replace(settings) != settings;
        let gap = (8. * scale).round() as i32;
        let limit = (area.bottom - area.top - 2 * gap) as f64 / scale;
        a.draw(
            if settings { limit.min(610.) } else { limit },
            &self.renderer.measure(a.desktop.zh()),
        );
        let f = &a.frame;
        let title = if a.view.page == Page::Usage {
            // The accessible window name also exposes the read-only token table.
            let labels = f
                .tips
                .iter()
                .map(|(_, s)| s.as_str())
                .collect::<Vec<_>>()
                .join(" · ");
            format!(
                "QuotaKite · {} · {labels}",
                a.desktop.l("Token Usage", "Token 用量")
            )
        } else if settings {
            a.desktop.l("QuotaKite Settings", "QuotaKite 设置").into()
        } else {
            "QuotaKite".into()
        };
        unsafe {
            SetWindowTextW(self.hwnd, wide(&title).as_ptr());
        }
        let (w, h) = (
            (f.width * scale).round() as i32,
            (f.height * scale).round() as i32,
        );
        let dark = dark(false);
        self.canvas.replace(Some(self.renderer.render(
            f,
            scale,
            dark,
            a.desktop.zh(),
        )?));
        let mut x = anchor.x - w / 2;
        let mut y = if anchor.y < (area.top + area.bottom) / 2 {
            area.top + gap
        } else {
            area.bottom - gap - h
        };
        // SAFETY: the popup, backing bitmap and control hierarchy share one thread.
        unsafe {
            let visible = IsWindowVisible(self.hwnd) != 0;
            if settings {
                x = (area.left + area.right - w) / 2;
                y = (area.top + area.bottom - h) / 2;
                if visible && !changed {
                    let mut r = RECT::default();
                    GetWindowRect(self.hwnd, &mut r);
                    x = r.left;
                    y = r.top;
                }
            }
            x = x.min(area.right - w - gap).max(area.left + gap);
            y = y.min(area.bottom - h - gap).max(area.top + gap);
            let mode = dark as i32;
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE as _,
                (&mode as *const i32).cast(),
                4,
            );
            let corner = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                self.hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE as _,
                (&corner as *const i32).cast(),
                4,
            );
            SetWindowPos(
                self.hwnd,
                if settings {
                    HWND_NOTOPMOST
                } else {
                    HWND_TOPMOST
                },
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE,
            );
            self.controls.borrow_mut().update(self.hwnd, f, scale);
            if !self.probe && (!visible || changed) {
                ShowWindow(self.hwnd, SW_SHOW);
                SetForegroundWindow(self.hwnd);
            }
            InvalidateRect(self.hwnd, null(), 0);
            UpdateWindow(self.hwnd);
        }
        Ok(())
    }
    fn update(&self, a: &mut App, outcome: Outcome) {
        match outcome {
            Outcome::Close => {
                a.open = false;
                unsafe {
                    ShowWindow(self.hwnd, SW_HIDE);
                }
            }
            Outcome::Quit => unsafe { PostQuitMessage(0) },
            Outcome::Render => {
                let _ = self.status(a);
                if self.paint(a).is_err() {
                    unsafe { PostQuitMessage(1) }
                }
            }
        }
    }
    fn on_action(&self, apply: impl FnOnce(&mut App) -> Outcome) {
        if let Ok(mut a) = self.app.try_borrow_mut() {
            let outcome = apply(&mut a);
            self.update(&mut a, outcome);
            if let Some(o) = a.poll(self) {
                self.update(&mut a, o)
            }
        }
    }
    fn show(&self, page: Page) {
        self.anchor.set(cursor());
        self.on_action(|a| {
            if a.open && a.view.page == page {
                return Outcome::Close;
            }
            a.show(page);
            Outcome::Render
        })
    }
    fn popup(&self) {
        self.anchor.set(cursor());
        self.on_action(|a| {
            if let Some(action) = self.menu(&a.desktop.menu()) {
                if matches!(action, Action::Settings | Action::Usage) {
                    a.open = true
                }
                return a.act(action, self);
            }
            Outcome::Render
        })
    }
    fn probe(&self) -> io::Result<()> {
        self.show(Page::Quotas);
        {
            let a = self.app.borrow();
            if self.canvas.borrow().is_none() || self.controls.borrow().buttons.is_empty() {
                return Err(io::Error::other("missing native controls"));
            }
            for scale in [1., 1.25, 1.5, 2.] {
                self.renderer
                    .render(&a.frame, scale, false, a.desktop.zh())?;
            }
        }
        let point = self
            .app
            .borrow()
            .frame
            .hits
            .iter()
            .find(|h| matches!(h.action, Action::Expand(_)))
            .map(|h| h.area);
        if let Some(r) = point {
            let scale = self.scale.get();
            let x = ((r.x + 10.) * scale) as isize;
            let y = ((r.y + 10.) * scale) as isize;
            unsafe {
                SendMessageW(self.hwnd, WM_LBUTTONUP, 0, x | (y << 16));
            }
            if self.app.borrow().view.expanded.is_empty() {
                return Err(io::Error::other("row did not expand"));
            }
        }
        self.on_action(|a| a.act(Action::Usage, self));
        self.on_action(|a| a.act(Action::Settings, self));
        for _ in 0..4 {
            unsafe {
                SendMessageW(self.hwnd, WM_KEYDOWN, VK_RIGHT as usize, 0);
                SendMessageW(self.hwnd, WM_KEYDOWN, VK_TAB as usize, 0);
            }
            if self.app.borrow().view.focus.is_none() {
                return Err(io::Error::other("missing focus"));
            }
        }
        self.on_action(|a| a.key(Key::Escape, self));
        Ok(())
    }
}

fn keyboard(v: u16) -> Option<Key> {
    let down = |key: u16| unsafe { GetKeyState(key as i32) < 0 };
    match v {
        VK_W if down(VK_CONTROL) => Some(Key::Escape),
        VK_ESCAPE => Some(Key::Escape),
        VK_RETURN | VK_SPACE => Some(Key::Enter),
        VK_F5 => Some(Key::Refresh),
        VK_TAB => Some(if down(VK_SHIFT) {
            Key::Previous
        } else {
            Key::Tab
        }),
        VK_LEFT | VK_BACK => Some(Key::Left),
        VK_RIGHT | VK_T => Some(Key::Right),
        VK_UP => Some(if down(VK_MENU) { Key::MoveUp } else { Key::Up }),
        VK_DOWN => Some(if down(VK_MENU) {
            Key::MoveDown
        } else {
            Key::Down
        }),
        VK_APPS => Some(Key::Menu),
        VK_F10 if down(VK_SHIFT) => Some(Key::Menu),
        _ => None,
    }
}
impl Host {
    fn message(&self, msg: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        let scale = self.scale.get();
        let x = l as i16 as f64 / scale;
        let y = (l >> 16) as i16 as f64 / scale;
        match msg {
            TRAY => match l as u32 {
                WM_LBUTTONUP => self.show(Page::Quotas),
                WM_CONTEXTMENU | WM_RBUTTONUP => self.popup(),
                _ => {}
            },
            WM_LBUTTONUP | WM_RBUTTONUP | WM_COMMAND => self.on_action(|a| {
                let hit = if msg == WM_COMMAND {
                    (w & 0xffff)
                        .checked_sub(1)
                        .and_then(|i| a.frame.hits.get(i))
                } else {
                    a.frame.hit(x, y)
                };
                let mut action = hit.map(|hit| hit.action.clone());
                if msg == WM_RBUTTONUP && !matches!(action, Some(Action::Account(_))) {
                    action = Some(Action::Menu)
                }
                a.view.focus = None;
                action.map_or(Outcome::Render, |v| a.act(v, self))
            }),
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                let key = keyboard(w as u16)?;
                self.on_action(|a| a.key(key, self))
            }
            WM_MOUSEMOVE | WM_MOUSELEAVE | WM_MOUSEWHEEL => {
                let Ok(mut a) = self.app.try_borrow_mut() else {
                    return Some(0);
                };
                let changed = if msg == WM_MOUSEWHEEL {
                    a.scroll(-((w >> 16) as i16 as f64) * 0.4)
                } else if msg == WM_MOUSELEAVE {
                    a.pointer(-1., -1.)
                } else {
                    let mut track = TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        ..Default::default()
                    };
                    unsafe {
                        TrackMouseEvent(&mut track);
                    }
                    a.pointer(x, y)
                };
                if changed {
                    let _ = self.paint(&mut a);
                }
            }
            WM_PAINT => unsafe {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(self.hwnd, &mut ps);
                if let Some(b) = self.canvas.borrow().as_ref() {
                    b.display(dc);
                }
                EndPaint(self.hwnd, &ps);
            },
            WM_DRAWITEM | WM_ERASEBKGND => return Some(1),
            WM_ACTIVATE if w & 0xffff == 0 && !self.settings.get() => {
                if let Ok(mut a) = self.app.try_borrow_mut()
                    && a.open
                {
                    self.update(&mut a, Outcome::Close)
                }
            }
            WM_CLOSE => self.on_action(|_| Outcome::Close),
            WM_POWERBROADCAST if w == PBT_APMRESUMEAUTOMATIC as usize => {
                if let Ok(a) = self.app.try_borrow() {
                    a.wake()
                }
                return Some(1);
            }
            WM_TIMER if w == 2 => {
                if let Ok(mut a) = self.app.try_borrow_mut()
                    && a.session_tick()
                {
                    let _ = self.paint(&mut a);
                }
            }
            WM_DPICHANGED | WM_SETTINGCHANGE | WM_THEMECHANGED | WM_DISPLAYCHANGE | WM_TIMER
            | NOTIFY => {
                if let Ok(mut a) = self.app.try_borrow_mut() {
                    if msg == WM_TIMER {
                        a.tick()
                    }
                    if msg == WM_DPICHANGED {
                        self.anchor.set(cursor())
                    }
                    let result = a.poll(self);
                    if msg != NOTIFY || result.is_some() {
                        self.update(&mut a, result.unwrap_or(Outcome::Render))
                    }
                }
            }
            n if n == self.taskbar && n != 0 => {
                self.tray.set(false);
                if let Ok(a) = self.app.try_borrow() {
                    let _ = self.status(&a);
                }
            }
            _ => return None,
        }
        Some(0)
    }
}
unsafe extern "system" fn window(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let result = HOST.with(|cell| cell.try_borrow().ok()?.as_ref()?.message(msg, w, l));
    result.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, w, l) })
}
fn events(host: &Host) -> io::Result<()> {
    host.app.borrow_mut().initialize(host);
    host.status(&host.app.borrow())?;
    if host.probe {
        return host.probe();
    }
    let flag = |name: &str| std::env::args_os().any(|a| a == name);
    if flag("--open-panel") || flag("--open-tokens") {
        host.show(if flag("--open-tokens") {
            Page::Usage
        } else {
            Page::Quotas
        })
    }
    unsafe {
        SetTimer(host.hwnd, 1, 30000, None);
        SetTimer(host.hwnd, 2, 1000, None);
        let mut msg = MSG::default();
        loop {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                -1 => return Err(io::Error::last_os_error()),
                0 if msg.wParam == 0 => return Ok(()),
                0 => return Err(io::Error::other("could not display panel")),
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
}
pub fn run() -> io::Result<()> {
    if command()? {
        return Ok(());
    }
    let flag = |name: &str| std::env::args_os().any(|a| a == name);
    let probe = flag("--probe") || flag("--ui-test");
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _session = Session::start()?;
    let renderer = Renderer::new()?;
    if let Some(folder) = std::env::args_os().skip_while(|a| a != "--png").nth(1) {
        return renderer.export(&App::start(|| {})?.desktop, Path::new(&folder));
    }
    // SAFETY: this thread owns the single-instance mutex, class, window,
    // message queue, child controls and tray icon until teardown.
    unsafe {
        let _guard = if probe || flag("--demo") || flag("--data-root") || flag("--empty") {
            None
        } else {
            use std::os::windows::io::{FromRawHandle, OwnedHandle};
            let mutex = CreateMutexW(null(), 0, w!(r"Local\QuotaKite"));
            if mutex.is_null() {
                return Err(io::Error::last_os_error());
            }
            let guard = OwnedHandle::from_raw_handle(mutex);
            if GetLastError() == ERROR_ALREADY_EXISTS {
                return Ok(());
            }
            Some(guard)
        };
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_WIN95_CLASSES,
        });
        let class = WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("QuotaKite"),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            style: CS_DROPSHADOW,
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
            372,
            200,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        if hwnd.is_null() {
            return Err(io::Error::last_os_error());
        }
        let handle = hwnd as usize;
        let app = App::start(move || {
            PostMessageW(handle as HWND, NOTIFY, 0, 0);
        })?;
        let result = HOST.with(|slot| {
            slot.replace(Some(Host {
                hwnd,
                app: RefCell::new(app),
                renderer,
                canvas: RefCell::new(None),
                anchor: Cell::new(cursor()),
                scale: Cell::new(1.),
                tray: Cell::new(false),
                settings: Cell::new(false),
                taskbar: RegisterWindowMessageW(w!("TaskbarCreated")),
                controls: RefCell::default(),
                probe,
            }));
            let result = events(slot.borrow().as_ref().unwrap());
            let host = slot.take().unwrap();
            if host.tray.get() {
                Shell_NotifyIconW(NIM_DELETE, &host.tray_data());
            }
            result
        });
        DestroyWindow(hwnd);
        result
    }
}
