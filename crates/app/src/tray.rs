//! Hidden top-level window on Slint's existing UI thread. No polling thread.
use crate::ui::Lab;
use slint::ComponentHandle;
use std::{cell::RefCell, ptr::null_mut};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
thread_local! {
    static VIEW:RefCell<Option<slint::Weak<Lab>>>=const{RefCell::new(None)};
}
const CLICK: u32 = WM_APP + 12;
pub struct Tray {
    pub(super) hwnd: HWND,
}
pub fn restore_existing(offline: bool) -> Result<bool, &'static str> {
    // Only contact a previous IGMP tray window in this interactive desktop.
    unsafe {
        let hwnd = FindWindowW(crate::ui::TRAY_CLASS, w!("IGMP.Tray"));
        if hwnd.is_null() {
            return Ok(false);
        }
        if offline {
            return Err(
                "已有 IGMP 正在运行，可能仍在联网。请先从系统托盘退出，再用 --offline 启动。\nIGMP is already running and may still be online. Exit IGMP from the system tray, then restart with --offline.",
            );
        }
        if PostMessageW(hwnd, CLICK, 0, WM_LBUTTONUP as isize) == 0 {
            return Err("无法唤起已运行的 IGMP。\nCould not restore the running IGMP window.");
        }
        Ok(true)
    }
}
fn icon(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: CLICK,
        // Both handles are shared. Portable builds contain the launcher icon.
        hIcon: unsafe {
            let icon = LoadIconW(
                GetModuleHandleW(null_mut()),
                std::ptr::without_provenance(1),
            );
            if icon.is_null() {
                LoadIconW(null_mut(), IDI_APPLICATION)
            } else {
                icon
            }
        },
        ..Default::default()
    };
    data.szTip[..4].copy_from_slice(&[73, 71, 77, 80]);
    data
}
impl Tray {
    pub fn open(view: &Lab) -> Option<Self> {
        // The registered callback and class name both have process lifetime.
        unsafe {
            let instance = GetModuleHandleW(null_mut());
            let class = WNDCLASSW {
                lpfnWndProc: Some(dispatch),
                hInstance: instance,
                lpszClassName: crate::ui::TRAY_CLASS,
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 {
                return None;
            }
            let hwnd = CreateWindowExW(
                0,
                class.lpszClassName,
                w!("IGMP.Tray"),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            );
            if hwnd.is_null() {
                return None;
            }
            if Shell_NotifyIconW(NIM_ADD, &icon(hwnd)) == 0 {
                DestroyWindow(hwnd);
                return None;
            }
            VIEW.with(|v| v.replace(Some(view.as_weak())));
            Some(Self { hwnd })
        }
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        VIEW.with(|v| v.replace(None));
        // Owns the window until this point; called on the creating thread.
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &icon(self.hwnd));
            DestroyWindow(self.hwnd);
        }
    }
}
fn show(view: &Lab) {
    crate::ui::restored(view);
    let _ = view.show();
    view.window().set_minimized(false);
}
unsafe extern "system" fn dispatch(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(view) = VIEW.with(|v| v.borrow().as_ref().and_then(|w| w.upgrade())) {
        match msg {
            CLICK => {
                if lp as u32 == WM_LBUTTONUP {
                    show(&view);
                }
                if lp as u32 == WM_RBUTTONUP {
                    // Menu lives only during this synchronous invocation.
                    unsafe {
                        let menu = CreatePopupMenu();
                        if menu.is_null() {
                            return 0;
                        }
                        let zh = view.get_zh();
                        AppendMenuW(menu, MF_STRING, 1, if zh { w!("打开") } else { w!("Open") });
                        if view.get_accepted() {
                            AppendMenuW(
                                menu,
                                MF_STRING,
                                2,
                                match (zh, view.get_active()) {
                                    (true, true) => w!("暂停"),
                                    (true, false) => w!("播放"),
                                    (false, true) => w!("Pause"),
                                    _ => w!("Play"),
                                },
                            );
                        }
                        if view.get_accepted() {
                            AppendMenuW(
                                menu,
                                MF_STRING,
                                4,
                                if zh { w!("下一首") } else { w!("Next") },
                            );
                        }
                        AppendMenuW(menu, MF_STRING, 3, if zh { w!("退出") } else { w!("Exit") });
                        let mut p = POINT::default();
                        GetCursorPos(&mut p);
                        SetForegroundWindow(hwnd);
                        let id = TrackPopupMenu(
                            menu,
                            TPM_RETURNCMD | TPM_RIGHTBUTTON,
                            p.x,
                            p.y,
                            0,
                            hwnd,
                            null_mut(),
                        );
                        DestroyMenu(menu);
                        match id {
                            1 => show(&view),
                            4 => view.invoke_action(3, false),
                            2 => view.invoke_action(if view.get_active() { 2 } else { 1 }, false),
                            3 => {
                                let _ = slint::quit_event_loop();
                            }
                            _ => {}
                        }
                    }
                }
                return 0;
            }
            WM_POWERBROADCAST if wp == PBT_APMSUSPEND as usize && view.get_active() => {
                view.invoke_action(2, false);
                return 1;
            }
            WM_ENDSESSION if wp != 0 => {
                let _ = slint::quit_event_loop();
                return 0;
            }
            _ => {}
        }
        if msg >= 0xc000
            && msg == unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }
            && unsafe { Shell_NotifyIconW(NIM_ADD, &icon(hwnd)) } == 0
        {
            show(&view);
        }
    }
    // Pass through all messages not consumed above.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}
