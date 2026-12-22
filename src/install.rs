//! Memasang NetLens untuk satu pengguna: file program, pintasan menu Start, dan pendaftaran di Windows.
//! Semuanya berada di folder dan registry milik pengguna, jadi tidak perlu hak admin.

use crate::notify::{MAIN_CLASS, TITLE, TRAY_CLASS, wide};
use crate::{about, t};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, HWND, WAIT_OBJECT_0};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows_sys::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcessId, OpenMutexW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
    QueryFullProcessImageNameW, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, PostMessageW, WM_CLOSE};
use windows_sys::core::{GUID, HRESULT, PCWSTR};

/// Penanda bahwa NetLens sedang berjalan pada folder data biasa.
pub const MUTEX: &str = "Local\\NetLensSingleInstance";
const EXE: &str = "NetLens.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Tempat pemasangan. Tes memakai tempat lain supaya tidak menyentuh pemasangan yang asli.
#[derive(Clone)]
pub struct Place {
    dir: PathBuf,
    link: PathBuf,
    key: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Absent,
    /// Versi yang terpasang lebih lama daripada yang sedang dibuka.
    Old(String),
    Installed(String),
}

impl Place {
    pub fn user() -> Option<Place> {
        let var = |k| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
        Some(Place {
            dir: var("LOCALAPPDATA")?.join("Programs").join(TITLE),
            link: var("APPDATA")?.join("Microsoft\\Windows\\Start Menu\\Programs\\NetLens.lnk"),
            key: "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\NetLens".into(),
        })
    }

    #[cfg(test)]
    pub fn test(d: &Path) -> Place {
        let name = d.file_name().unwrap().to_string_lossy();
        Place { dir: d.join("program"), link: d.join("menu").join("NetLens.lnk"), key: format!("Software\\NetLens-uji {name}") }
    }

    pub fn exe(&self) -> PathBuf {
        self.dir.join(EXE)
    }

    pub fn state(&self) -> State {
        match self.read("DisplayVersion") {
            Some(v) if self.exe().is_file() => if about::newer(about::VERSION, &v) { State::Old(v) } else { State::Installed(v) },
            _ => State::Absent,
        }
    }

    /// Salin `program` ke tempatnya lalu daftarkan. Dipakai juga untuk memperbarui.
    pub fn install(&self, program: &Path) -> Result<(), String> {
        let fresh = self.state() == State::Absent;
        let r = self.put(program);
        if r.is_err() && fresh {
            // Jangan tinggalkan pemasangan setengah jadi.
            let _ = self.unregister();
            let _ = patient(|| gone(std::fs::remove_file(self.exe())));
            let _ = patient(|| gone(std::fs::remove_dir(&self.dir)));
        }
        r
    }

    fn put(&self, program: &Path) -> Result<(), String> {
        let text = |e: std::io::Error| e.to_string();
        let exe = self.exe();
        if !same(program, &exe) {
            std::fs::create_dir_all(&self.dir).map_err(text)?;
            let new = self.dir.join("NetLens.new");
            let data = std::fs::read(program).map_err(text)?;
            // Tulis dulu ke nama lain, supaya versi lama tetap utuh bila gagal di tengah jalan.
            if let Err(e) = std::fs::write(&new, data).and_then(|_| patient(|| std::fs::rename(&new, &exe))) {
                let _ = patient(|| gone(std::fs::remove_file(&new)));
                return Err(e.to_string());
            }
        }
        if let Some(d) = self.link.parent() {
            std::fs::create_dir_all(d).map_err(text)?;
        }
        shortcut(&self.link, &exe, t!("Network monitor", "Pemantau jaringan"))?;

        let path = exe.display();
        let size = std::fs::metadata(&exe).map_or(0, |m| m.len().div_ceil(1024)) as u32;
        let d = crate::ui::chart::local(crate::stats::now_ms());
        for (k, v) in [
            ("DisplayName", TITLE.to_string()),
            ("DisplayVersion", about::VERSION.into()),
            ("Publisher", about::AUTHOR.into()),
            ("DisplayIcon", format!("{path},0")),
            ("InstallLocation", self.dir.display().to_string()),
            ("InstallDate", format!("{:04}{:02}{:02}", d.wYear, d.wMonth, d.wDay)),
            ("URLInfoAbout", about::REPO.into()),
            ("UninstallString", format!("\"{path}\" --uninstall")),
            ("QuietUninstallString", format!("\"{path}\" --uninstall --quiet")),
        ] {
            let v = wide(&v);
            self.write(k, REG_SZ, v.as_ptr().cast(), v.len() * 2)?;
        }
        for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
            self.write(k, REG_DWORD, (&raw const v).cast(), 4)?;
        }
        Ok(())
    }

    /// Hapus pemasangan. `history` = folder data yang ikut dihapus.
    /// File programnya dihapus sesaat setelah proses ini selesai, karena mungkin sedang dipakai.
    pub fn remove(&self, history: Option<&Path>) -> Result<(), String> {
        let open = || t!("NetLens is still open. Close it, then try again.", "NetLens masih terbuka. Tutup dulu, lalu coba lagi.").to_string();
        if !close_running(&self.exe()) || (history.is_some() && running()) {
            return Err(open());
        }
        if let Some(d) = history {
            delete_history(d).map_err(|e| e.to_string())?;
        }
        self.unregister()?;
        self.delete_program().map_err(|e| e.to_string())
    }

    fn unregister(&self) -> Result<(), String> {
        patient(|| gone(std::fs::remove_file(&self.link))).map_err(|e| e.to_string())?;
        // SAFETY: teks berakhiran nol yang hidup selama pemanggilan.
        match unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&self.key).as_ptr()) } {
            0 | ERROR_FILE_NOT_FOUND => Ok(()),
            e => Err(std::io::Error::from_raw_os_error(e as i32).to_string()),
        }
    }

    /// Program yang sedang berjalan tidak bisa menghapus dirinya, jadi cmd yang menghapusnya sesudah selesai.
    /// Hanya file NetLens yang dihapus; foldernya ikut terhapus bila memang kosong.
    fn delete_program(&self) -> std::io::Result<()> {
        use std::os::windows::process::CommandExt;
        let sys = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32");
        std::process::Command::new(sys.join("cmd.exe"))
            .raw_arg(r#"/d /s /c "for /l %i in (1,1,30) do @(del /f /q "%NL_FILE%" 2>nul & if exist "%NL_FILE%" (ping.exe -n 2 127.0.0.1 >nul) else (rd "%NL_DIR%" 2>nul & exit))""#)
            .env("NL_FILE", self.exe())
            .env("NL_DIR", &self.dir)
            .current_dir(sys)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map(|_| ())
    }

    fn write(&self, name: &str, kind: u32, data: *const c_void, bytes: usize) -> Result<(), String> {
        // SAFETY: `data` menunjuk `bytes` byte yang sah; kuncinya dibuat bila belum ada.
        match unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(&self.key).as_ptr(), wide(name).as_ptr(), kind, data, bytes as u32) } {
            0 => Ok(()),
            e => Err(std::io::Error::from_raw_os_error(e as i32).to_string()),
        }
    }

    fn read(&self, name: &str) -> Option<String> {
        let mut b = [0u16; 512];
        let mut n = size_of_val(&b) as u32;
        // SAFETY: panjang penampung disebutkan dalam byte.
        let r = unsafe {
            RegGetValueW(HKEY_CURRENT_USER, wide(&self.key).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), b.as_mut_ptr().cast(), &mut n)
        };
        (r == 0).then(|| String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
    }
}

/// Antivirus bisa menahan file yang baru ditulis selama sesaat, jadi coba lagi sampai 3 detik.
fn patient(mut f: impl FnMut() -> std::io::Result<()>) -> std::io::Result<()> {
    // Akses ditolak, sedang dipakai, terkunci, dan folder yang isinya belum selesai terhapus.
    const HELD: [i32; 4] = [5, 32, 33, 145];
    for _ in 0..30 {
        match f() {
            Err(e) if e.raw_os_error().is_some_and(|c| HELD.contains(&c)) => std::thread::sleep(std::time::Duration::from_millis(100)),
            r => return r,
        }
    }
    f()
}

/// Yang memang sudah tidak ada dianggap terhapus.
fn gone(r: std::io::Result<()>) -> std::io::Result<()> {
    match r {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

fn same(a: &Path, b: &Path) -> bool {
    let f = |p: &Path| std::fs::canonicalize(p).ok();
    f(a).is_some_and(|x| Some(x) == f(b))
}

/// Hanya file riwayat NetLens; file lain di folder itu dibiarkan.
fn delete_history(dir: &Path) -> std::io::Result<()> {
    for f in ["netlens.db", "netlens.db-wal", "netlens.db-shm"] {
        patient(|| gone(std::fs::remove_file(dir.join(f))))?;
    }
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

fn running() -> bool {
    // SAFETY: handle langsung ditutup lagi.
    unsafe {
        let h = OpenMutexW(PROCESS_SYNCHRONIZE, 0, wide(MUTEX).as_ptr());
        !h.is_null() && CloseHandle(h) != 0
    }
}

fn windows_of(class: &str, title: Option<&str>) -> Vec<(HWND, u32)> {
    let (class, title) = (wide(class), title.map(wide));
    let (mut v, mut h) = (vec![], null_mut());
    // SAFETY: hanya menelusuri daftar jendela.
    unsafe {
        loop {
            h = FindWindowExW(null_mut(), h, class.as_ptr(), title.as_ref().map_or(null(), |t| t.as_ptr()));
            if h.is_null() || v.len() > 500 {
                return v;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            v.push((h, pid));
        }
    }
}

/// Minta NetLens yang berjalan dari `exe` menutup diri seperti biasa, supaya datanya tersimpan.
/// `false` bila masih terbuka setelah 20 detik. Program lain tidak disentuh.
fn close_running(exe: &Path) -> bool {
    let mut all = true;
    // SAFETY: handle proses hanya dipakai untuk membaca nama dan menunggu, lalu ditutup.
    unsafe {
        for (_, pid) in windows_of(TRAY_CLASS, None).into_iter().filter(|w| w.1 != GetCurrentProcessId()) {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid);
            if p.is_null() {
                continue;
            }
            let mut b = [0u16; 1024];
            let mut n = b.len() as u32;
            if QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n) != 0
                && same(Path::new(&String::from_utf16_lossy(&b[..n as usize])), exe)
            {
                for (h, _) in windows_of(MAIN_CLASS, Some(TITLE)).into_iter().filter(|w| w.1 == pid) {
                    PostMessageW(h, WM_CLOSE, 0, 0);
                }
                all &= WaitForSingleObject(p, 20_000) == WAIT_OBJECT_0;
            }
            CloseHandle(p);
        }
    }
    all
}

/// Pintasan `.lnk` lewat IShellLinkW. windows-sys tidak menyediakan antarmuka COM, jadi metodenya
/// dipanggil menurut urutannya di tabel, yang tetap sejak Windows 95.
fn shortcut(link: &Path, target: &Path, about: &str) -> Result<(), String> {
    const fn id(a: u32) -> GUID {
        GUID { data1: a, data2: 0, data3: 0, data4: [0xc0, 0, 0, 0, 0, 0, 0, 0x46] }
    }
    const SHELL_LINK: GUID = id(0x0002_1401);
    const I_SHELL_LINK_W: GUID = id(0x0002_14f9);
    const I_PERSIST_FILE: GUID = id(0x0000_010b);
    const QUERY: usize = 0;
    const RELEASE: usize = 2;
    const SAVE: usize = 6;
    const SET_ABOUT: usize = 7;
    const SET_DIR: usize = 9;
    const SET_PATH: usize = 20;

    type Obj = *mut *const *const c_void;
    type SetText = unsafe extern "system" fn(Obj, PCWSTR) -> HRESULT;
    /// Metode ke-`n` dari tabel milik `o`.
    unsafe fn method<F: Copy>(o: Obj, n: usize) -> F {
        // SAFETY: pemanggil menjamin `o` sah, `n` ada di tabelnya, dan `F` adalah tipe metodenya.
        unsafe { std::mem::transmute_copy(&*(*o).add(n)) }
    }
    fn ok(r: HRESULT) -> Result<(), String> {
        if r >= 0 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(r).to_string()) }
    }

    let dir = target.parent().unwrap_or(target);
    let text = |p: &Path| wide(&p.to_string_lossy());
    // SAFETY: setiap objek dilepas tepat sekali, dan CoUninitialize hanya bila CoInitializeEx berhasil.
    unsafe {
        let init = CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let mut o: Obj = null_mut();
        let mut r = ok(CoCreateInstance(&SHELL_LINK, null_mut(), CLSCTX_INPROC_SERVER, &I_SHELL_LINK_W, (&raw mut o).cast()));
        if r.is_ok() {
            let release: unsafe extern "system" fn(Obj) -> u32 = method(o, RELEASE);
            for (n, s) in [(SET_PATH, text(target)), (SET_DIR, text(dir)), (SET_ABOUT, wide(about))] {
                r = r.and_then(|_| ok(method::<SetText>(o, n)(o, s.as_ptr())));
            }
            let mut f: Obj = null_mut();
            let query: unsafe extern "system" fn(Obj, *const GUID, *mut Obj) -> HRESULT = method(o, QUERY);
            r = r.and_then(|_| ok(query(o, &I_PERSIST_FILE, &mut f)));
            if !f.is_null() {
                let save: unsafe extern "system" fn(Obj, PCWSTR, i32) -> HRESULT = method(f, SAVE);
                r = r.and_then(|_| ok(save(f, text(link).as_ptr(), 1)));
                let release: unsafe extern "system" fn(Obj) -> u32 = method(f, RELEASE);
                release(f);
            }
            release(o);
        }
        if init >= 0 {
            CoUninitialize();
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("netlens-pasang {name} & 100% {}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn install_registers_updates_and_removes_only_its_own_files() {
        let d = folder("siklus");
        let p = Place::test(&d);
        let program = d.join("unduhan.exe");
        std::fs::write(&program, vec![7u8; 3000]).unwrap();
        assert_eq!(p.state(), State::Absent);
        p.install(&program).unwrap();
        assert_eq!(p.state(), State::Installed(about::VERSION.into()));
        assert_eq!(std::fs::read(p.exe()).unwrap(), vec![7u8; 3000]);
        assert_eq!(p.read("Publisher").as_deref(), Some("xhmrnz"));
        assert_eq!(p.read("UninstallString"), Some(format!("\"{}\" --uninstall", p.exe().display())));
        let link = std::fs::read(&p.link).unwrap();
        let name: Vec<u8> = EXE.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(link.starts_with(&[0x4c, 0, 0, 0]) && link.windows(name.len()).any(|w| w == name));

        // Versi lama di registry: tawarkan pembaruan, lalu file lamanya terganti.
        let v = wide("0.0.1");
        p.write("DisplayVersion", REG_SZ, v.as_ptr().cast(), v.len() * 2).unwrap();
        assert_eq!(p.state(), State::Old("0.0.1".into()));
        std::fs::write(&program, b"baru").unwrap();
        p.install(&program).unwrap();
        assert_eq!((p.state(), std::fs::read(p.exe()).unwrap()), (State::Installed(about::VERSION.into()), b"baru".to_vec()));
        // Memasang dari salinan yang sudah terpasang tidak merusaknya.
        p.install(&p.exe()).unwrap();
        assert_eq!(std::fs::read(p.exe()).unwrap(), b"baru");

        // File lain di folder program dan folder riwayat tidak ikut terhapus.
        let data = d.join("data");
        std::fs::create_dir_all(&data).unwrap();
        for f in [p.dir.join("catatan.txt"), data.join("netlens.db"), data.join("netlens.db-wal"), data.join("foto.jpg")] {
            std::fs::write(f, b"x").unwrap();
        }
        delete_history(&data).unwrap();
        p.remove(None).unwrap();
        assert_eq!((p.state(), p.link.exists(), p.read("DisplayName")), (State::Absent, false, None));
        let t = std::time::Instant::now();
        while p.exe().exists() && t.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(!p.exe().exists() && p.dir.join("catatan.txt").exists());
        assert!(!data.join("netlens.db").exists() && !data.join("netlens.db-wal").exists() && data.join("foto.jpg").exists());
        assert!(program.exists());
        // Menghapus yang sudah tidak ada bukan kesalahan.
        p.remove(None).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    /// File yang sedang dibuka program lain (seperti saat dipindai antivirus) tidak menggagalkan pembaruan.
    #[test]
    fn briefly_locked_file_does_not_stop_an_update() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = folder("terkunci");
        let p = Place::test(&d);
        let program = d.join("a.exe");
        std::fs::write(&program, b"lama").unwrap();
        p.install(&program).unwrap();
        std::fs::write(&program, b"baru").unwrap();
        let held = patient_open(|| std::fs::OpenOptions::new().read(true).share_mode(1).open(p.exe()));
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            drop(held);
        });
        p.install(&program).unwrap();
        t.join().unwrap();
        assert_eq!(std::fs::read(p.exe()).unwrap(), b"baru");
        p.unregister().unwrap();
        patient(|| gone(std::fs::remove_file(p.exe()))).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    fn patient_open(mut f: impl FnMut() -> std::io::Result<std::fs::File>) -> std::fs::File {
        let mut file = None;
        patient(|| f().map(|x| file = Some(x))).unwrap();
        file.unwrap()
    }

    #[test]
    fn failed_install_leaves_nothing_behind() {
        let d = folder("gagal");
        let mut p = Place::test(&d);
        assert!(p.install(&d.join("tidak-ada.exe")).is_err());
        assert!(!p.dir.exists());
        // Pintasan tidak bisa dibuat karena "folder"-nya ternyata sebuah file.
        std::fs::write(d.join("bukan-folder"), b"x").unwrap();
        p.link = d.join("bukan-folder").join("NetLens.lnk");
        std::fs::write(d.join("a.exe"), b"x").unwrap();
        assert!(p.install(&d.join("a.exe")).is_err());
        assert!(!p.dir.exists() && p.read("DisplayName").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
