//! Ikon baki sistem dan notifikasi Windows, berjalan di thread kecil sendiri.

use crate::engine::Alert;
use crate::{t, tf};
use crate::ui::chart::duration;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

pub const TITLE: &str = "Pingcardia";
/// Kelas jendela utama (winit) dan jendela baki, supaya jendela lain yang berjudul sama tidak ikut terpilih.
pub const MAIN_CLASS: &str = "Window Class";
pub const TRAY_CLASS: &str = "PingcardiaTray";
const MSG_ALERT: u32 = wm::WM_APP + 1;
const MSG_TRAY: u32 = wm::WM_APP + 2;
const MSG_QUIT: u32 = wm::WM_APP + 3;
const MSG_TIP: u32 = wm::WM_APP + 4;
const NIN_BALLOONUSERCLICK: u32 = wm::WM_USER + 5;

#[derive(Clone, Copy)]
pub struct Tray(u32);

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn put(dst: &mut [u16], s: &str) {
    let n = dst.len() - 1;
    for (d, c) in dst.iter_mut().zip(s.encode_utf16().take(n).chain([0])) {
        *d = c;
    }
}

/// Tampilkan jendela utama. Mengembalikan false bila belum ada.
pub fn focus_main() -> bool {
    // SAFETY: hanya mencari dan memunculkan jendela milik aplikasi ini.
    unsafe {
        let h = wm::FindWindowW(wide(MAIN_CLASS).as_ptr(), wide(TITLE).as_ptr());
        if h.is_null() {
            return false;
        }
        if wm::IsIconic(h) != 0 {
            wm::ShowWindow(h, wm::SW_RESTORE);
        }
        wm::SetForegroundWindow(h);
        true
    }
}

unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == MSG_TRAY {
        if matches!(l as u32 & 0xffff, wm::WM_LBUTTONUP | NIN_BALLOONUSERCLICK) {
            focus_main();
        }
        return 0;
    }
    // SAFETY: meneruskan pesan bawaan.
    unsafe { wm::DefWindowProcW(h, m, w, l) }
}

fn tip() -> &'static str {
    t!("Pingcardia is monitoring the network", "Pingcardia sedang memantau jaringan")
}

impl Tray {
    // Angka 1 adalah nomor resource ikon (MAKEINTRESOURCE), bukan alamat memori.
    #[allow(clippy::manual_dangling_ptr)]
    pub fn start() -> Tray {
        let (tx, rx) = std::sync::mpsc::channel();
        let _ = std::thread::Builder::new().name("tray".into()).stack_size(256 * 1024).spawn(move || {
            // SAFETY: jendela pesan tersembunyi dan ikon baki; semuanya dibuat dan dipakai di thread ini.
            unsafe {
                let inst = GetModuleHandleW(std::ptr::null());
                let class = wide(TRAY_CLASS);
                let mut wc: wm::WNDCLASSW = std::mem::zeroed();
                wc.lpfnWndProc = Some(proc_);
                (wc.hInstance, wc.lpszClassName) = (inst, class.as_ptr());
                wm::RegisterClassW(&wc);
                let h = wm::CreateWindowExW(0, class.as_ptr(), std::ptr::null(), 0, 0, 0, 0, 0, std::ptr::null_mut(),
                    std::ptr::null_mut(), inst, std::ptr::null());
                let mut d: NOTIFYICONDATAW = std::mem::zeroed();
                d.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
                d.hWnd = h;
                d.uID = 1;
                d.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
                d.uCallbackMessage = MSG_TRAY;
                d.hIcon = wm::LoadIconW(inst, 1 as *const u16);
                put(&mut d.szTip, tip());
                Shell_NotifyIconW(NIM_ADD, &d);
                let mut m: wm::MSG = std::mem::zeroed();
                wm::PeekMessageW(&mut m, std::ptr::null_mut(), 0, 0, wm::PM_NOREMOVE);
                let _ = tx.send(GetCurrentThreadId());
                while wm::GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
                    match m.message {
                        MSG_ALERT => {
                            let a = Box::from_raw(m.lParam as *mut Alert);
                            let (t, s, f) = match &*a {
                                Alert::Down { name, detail } => (tf!("{name} is down", "{name} terputus"), detail.to_string(), NIIF_WARNING),
                                Alert::Up { name, secs } => (tf!("{name} is back", "{name} tersambung lagi"),
                                    tf!("It was down for {}.", "Terputus selama {}.", duration(secs * 1000)), NIIF_INFO),
                            };
                            d.uFlags = NIF_INFO;
                            d.dwInfoFlags = f;
                            put(&mut d.szInfoTitle, &t);
                            put(&mut d.szInfo, &s);
                            Shell_NotifyIconW(NIM_MODIFY, &d);
                        }
                        MSG_TIP => {
                            d.uFlags = NIF_TIP;
                            put(&mut d.szTip, tip());
                            Shell_NotifyIconW(NIM_MODIFY, &d);
                        }
                        MSG_QUIT => break,
                        _ => {
                            wm::DispatchMessageW(&m);
                        }
                    }
                }
                Shell_NotifyIconW(NIM_DELETE, &d);
            }
        });
        Tray(rx.recv().unwrap_or(0))
    }

    #[cfg(test)]
    pub fn none() -> Tray {
        Tray(0)
    }

    pub fn alert(self, a: Alert) {
        let p = Box::into_raw(Box::new(a));
        // SAFETY: kepemilikan Box berpindah ke thread baki; diambil kembali bila gagal dikirim.
        unsafe {
            if wm::PostThreadMessageW(self.0, MSG_ALERT, 0, p as isize) == 0 {
                drop(Box::from_raw(p));
            }
        }
    }

    /// Bahasa berubah: perbarui keterangan ikon.
    pub fn relabel(self) {
        // SAFETY: pesan tanpa pointer.
        unsafe { wm::PostThreadMessageW(self.0, MSG_TIP, 0, 0) };
    }

    pub fn quit(self) {
        // SAFETY: pesan tanpa pointer.
        unsafe { wm::PostThreadMessageW(self.0, MSG_QUIT, 0, 0) };
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}
