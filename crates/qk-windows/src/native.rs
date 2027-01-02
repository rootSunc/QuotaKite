use crate::{app::Host, render::wide};
use qk_desktop::{Action, Dialog, Input, Item, Native};
use std::ptr::{null, null_mut};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{LibraryLoader::GetModuleHandleW, Registry::*},
        UI::WindowsAndMessaging::*,
    },
    core::w,
};

pub fn dark(taskbar: bool) -> bool {
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let name = if taskbar {
        w!("SystemUsesLightTheme")
    } else {
        w!("AppsUseLightTheme")
    };
    let mut value = 1u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            name,
            RRF_RT_REG_DWORD,
            null_mut(),
            (&mut value as *mut u32).cast(),
            &mut 4,
        );
    }
    value == 0
}
fn menu(items: &[Item], actions: &mut Vec<Action>) -> HMENU {
    // SAFETY: submenus transfer to the root HMENU and are destroyed with it.
    unsafe {
        let root = CreatePopupMenu();
        for item in items {
            let (flags, id) = if item.title.is_empty() {
                (MF_SEPARATOR, 0)
            } else if !item.children.is_empty() {
                (MF_POPUP, menu(&item.children, actions) as usize)
            } else if let Some(action) = &item.action {
                actions.push(action.clone());
                (
                    if item.checked { MF_CHECKED } else { MF_STRING },
                    actions.len(),
                )
            } else {
                (MF_GRAYED, 0)
            };
            AppendMenuW(
                root,
                flags,
                id,
                wide(&item.title.replace('&', "&&")).as_ptr(),
            );
        }
        root
    }
}
// A classic dialog template stores UTF-16 strings inline, with DWORD-aligned
// item records. Dialog units let Windows scale the edit box and buttons.
fn template(d: &Dialog) -> Vec<u32> {
    let edit = !matches!(d.input, Input::Confirm);
    let y = if edit { 86 } else { 64 };
    let style =
        WS_POPUP | WS_CAPTION | WS_SYSMENU | (DS_MODALFRAME | DS_CENTER | DS_SETFONT) as u32;
    let mut data = vec![
        style as u16,
        (style >> 16) as u16,
        0,
        0,
        if edit { 4 } else { 3 },
        0,
        0,
        260,
        y + 26,
        0,
        0,
    ];
    data.extend(wide(&d.title));
    data.push(9);
    data.extend(wide("Segoe UI"));
    let mut add = |id: u16, class: u16, style: u32, frame: [u16; 4], text: &str| {
        if data.len() % 2 != 0 {
            data.push(0)
        }
        let s = WS_VISIBLE | WS_CHILD | style;
        data.extend([s as u16, (s >> 16) as u16, 0, 0]);
        data.extend(frame);
        data.extend([id, 0xffff, class]);
        data.extend(wide(text));
        data.push(0);
    };
    add(10, 0x82, 0x80, [10, 9, 240, 51], &d.detail);
    if edit {
        let flags = WS_TABSTOP
            | WS_BORDER
            | ES_AUTOHSCROLL as u32
            | if matches!(d.input, Input::Secret) {
                ES_PASSWORD as u32
            } else {
                0
            };
        add(11, 0x81, flags, [10, 61, 240, 16], "");
    }
    add(
        IDOK as _,
        0x80,
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [62, y, 110, 16],
        &d.accept,
    );
    add(IDCANCEL as _, 0x80, WS_TABSTOP, [178, y, 72, 16], &d.cancel);
    data.push(0);
    data.as_chunks::<2>()
        .0
        .iter()
        .map(|p| p[0] as u32 | ((p[1] as u32) << 16))
        .collect()
}
unsafe extern "system" fn dialog(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> isize {
    // SAFETY: DialogBoxIndirectParamW retains this stack-owned String only
    // during the synchronous call. The edit control may contain a secret.
    unsafe {
        match msg {
            WM_INITDIALOG => {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, l);
                let initial = &*(l as *const String);
                if !initial.is_empty() {
                    SetDlgItemTextW(hwnd, 11, wide(initial).as_ptr());
                }
                1
            }
            WM_COMMAND if w as u16 as i32 == IDOK => {
                let value = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut String;
                if !value.is_null() {
                    let mut data = [0u16; 4099];
                    let n = GetDlgItemTextW(hwnd, 11, data.as_mut_ptr(), data.len() as i32);
                    *value = String::from_utf16_lossy(&data[..n as usize]);
                }
                EndDialog(hwnd, IDOK as isize);
                1
            }
            WM_COMMAND if w as u16 as i32 == IDCANCEL => {
                EndDialog(hwnd, IDCANCEL as isize);
                1
            }
            WM_CLOSE => {
                EndDialog(hwnd, IDCANCEL as isize);
                1
            }
            _ => 0,
        }
    }
}
impl Native for Host {
    fn ask(&self, d: &Dialog) -> Option<String> {
        let form = template(d);
        let mut result = match &d.input {
            Input::Text(s) => s.clone(),
            _ => String::new(),
        };
        let id = unsafe {
            DialogBoxIndirectParamW(
                GetModuleHandleW(null()),
                form.as_ptr().cast(),
                self.hwnd,
                Some(dialog),
                &mut result as *mut String as isize,
            )
        };
        (id == IDOK as isize).then_some(result)
    }
    fn alert(&self, title: &str, detail: &str) {
        unsafe {
            MessageBoxW(
                self.hwnd,
                wide(detail).as_ptr(),
                wide(title).as_ptr(),
                MB_OK | MB_ICONWARNING,
            );
        }
    }
    fn menu(&self, items: &[Item]) -> Option<Action> {
        let mut actions = vec![];
        let root = menu(items, &mut actions);
        let id = unsafe {
            let mut cursor = POINT::default();
            GetCursorPos(&mut cursor);
            SetForegroundWindow(self.hwnd);
            let id = TrackPopupMenu(
                root,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                cursor.x,
                cursor.y,
                0,
                self.hwnd,
                null(),
            );
            PostMessageW(self.hwnd, WM_NULL, 0, 0);
            DestroyMenu(root);
            id
        };
        actions.get((id as usize).checked_sub(1)?).cloned()
    }
    fn login(&self, set: Option<bool>) -> Option<bool> {
        let path = std::env::current_exe().ok()?;
        let command = wide(&format!("\"{}\"", path.to_str()?));
        let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let name = w!("QuotaKite");
        // SAFETY: strings are NUL terminated, registry sizes are in bytes.
        unsafe {
            match set {
                Some(true) => {
                    RegSetKeyValueW(
                        HKEY_CURRENT_USER,
                        key,
                        name,
                        REG_SZ,
                        command.as_ptr().cast(),
                        (command.len() * 2) as u32,
                    );
                }
                Some(false) => {
                    RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name);
                }
                None => {}
            }
            let mut data = vec![0u16; command.len() + 1];
            let mut bytes = (data.len() * 2) as u32;
            let status = RegGetValueW(
                HKEY_CURRENT_USER,
                key,
                name,
                RRF_RT_REG_SZ,
                null_mut(),
                data.as_mut_ptr().cast(),
                &mut bytes,
            );
            Some(status == 0 && data[..bytes as usize / 2] == command)
        }
    }
}
