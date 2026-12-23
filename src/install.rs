//! Memasang Pingcardia untuk satu pengguna: file program, pintasan menu Start, dan pendaftaran di Windows.
//! Semuanya berada di folder dan registry milik pengguna, jadi tidak perlu hak admin.

use crate::notify::{MAIN_CLASS, TITLE, wide};
use crate::{about, t, tf};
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

/// Penanda bahwa Pingcardia sedang berjalan pada folder data biasa.
pub const MUTEX: &str = "Local\\PingcardiaSingleInstance";
/// Nama aplikasi ini sebelum versi 0.4.0.
pub const OLD_NAME: &str = "NetLens";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Tempat pemasangan. Tes memakai tempat lain supaya tidak menyentuh pemasangan yang asli.
#[derive(Clone)]
pub struct Place {
    dir: PathBuf,
    link: PathBuf,
    key: String,
    /// Nama program: dipakai untuk file, judul jendela, dan ikon bakinya.
    name: &'static str,
    /// Pemasangan dengan nama lama, dicabut setelah yang baru terpasang.
    old: Option<Box<Place>>,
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
        Some(Place { old: Some(Box::new(Self::named(OLD_NAME)?)), ..Self::named(TITLE)? })
    }

    fn named(name: &'static str) -> Option<Place> {
        let var = |k| std::env::var_os(k).map(PathBuf::from).filter(|p| p.is_absolute());
        Some(Place {
            dir: var("LOCALAPPDATA")?.join("Programs").join(name),
            link: var("APPDATA")?.join("Microsoft\\Windows\\Start Menu\\Programs").join(format!("{name}.lnk")),
            key: format!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\{name}"),
            name,
            old: None,
        })
    }

    #[cfg(test)]
    pub fn test(d: &Path) -> Place {
        let name = d.file_name().unwrap().to_string_lossy();
        Place { dir: d.join("program"), link: d.join("menu").join("Pingcardia.lnk"), key: format!("Software\\Pingcardia-uji {name}"), name: TITLE, old: None }
    }

    pub fn exe(&self) -> PathBuf {
        self.dir.join(format!("{}.exe", self.name))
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
        if let Some(old) = self.old.as_ref().filter(|o| r.is_ok() && o.state() != State::Absent) {
            // Yang baru sudah terpasang, jadi kegagalan di sini tidak membatalkannya.
            let _ = old.remove(None);
        }
        r
    }

    fn put(&self, program: &Path) -> Result<(), String> {
        let text = |e: std::io::Error| e.to_string();
        let exe = self.exe();
        if !same(program, &exe) {
            std::fs::create_dir_all(&self.dir).map_err(text)?;
            let new = self.dir.join("Pingcardia.new");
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
        let open = || t!("Pingcardia is still open. Close it, then try again.", "Pingcardia masih terbuka. Tutup dulu, lalu coba lagi.").to_string();
        if !close_running(self.name, &self.exe()) || (history.is_some() && running(self.name)) {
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
    /// Hanya file Pingcardia yang dihapus; foldernya ikut terhapus bila memang kosong.
    fn delete_program(&self) -> std::io::Result<()> {
        use std::os::windows::process::CommandExt;
        let sys = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32");
        std::process::Command::new(sys.join("cmd.exe"))
            .raw_arg(r#"/d /s /c "for /l %i in (1,1,30) do @(del /f /q "%PC_FILE%" 2>nul & if exist "%PC_FILE%" (ping.exe -n 2 127.0.0.1 >nul) else (rd "%PC_DIR%" 2>nul & exit))""#)
            .env("PC_FILE", self.exe())
            .env("PC_DIR", &self.dir)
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

/// Pindahkan riwayat dari masa aplikasi ini masih bernama NetLens. Hanya terjadi sekali: riwayat baru tidak pernah ditimpa.
/// Bila gagal, file lamanya tetap utuh di tempatnya.
pub fn adopt_history(old: &Path, new: &Path) -> Result<(), String> {
    let (from, to) = (old.join("netlens.db"), new.join("pingcardia.db"));
    if to.exists() || !from.exists() {
        return Ok(());
    }
    let fail = |e: String| tf!("Cannot move the history from {}: {e}", "Riwayat dari {} tidak bisa dipindahkan: {e}", old.display());
    // Satukan dulu catatan yang masih di file -wal, supaya cukup satu file yang dipindahkan.
    let mode = rusqlite::Connection::open_with_flags(&from, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE)
        .and_then(|c| c.query_row("PRAGMA journal_mode=DELETE", [], |r| r.get::<_, String>(0)))
        .map_err(|e| fail(e.to_string()))?;
    if mode != "delete" {
        return Err(fail(mode));
    }
    std::fs::create_dir_all(new).and_then(|_| patient(|| std::fs::rename(&from, &to))).map_err(|e| fail(e.to_string()))?;
    let _ = std::fs::remove_dir(old);
    Ok(())
}

/// Hanya file riwayat Pingcardia; file lain di folder itu dibiarkan.
fn delete_history(dir: &Path) -> std::io::Result<()> {
    for f in ["pingcardia.db", "pingcardia.db-wal", "pingcardia.db-shm"] {
        patient(|| gone(std::fs::remove_file(dir.join(f))))?;
    }
    let _ = std::fs::remove_dir(dir);
    Ok(())
}

pub fn running(name: &str) -> bool {
    // SAFETY: handle langsung ditutup lagi.
    unsafe {
        let h = OpenMutexW(PROCESS_SYNCHRONIZE, 0, wide(&format!("Local\\{name}SingleInstance")).as_ptr());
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

/// Minta Pingcardia yang berjalan dari `exe` menutup diri seperti biasa, supaya datanya tersimpan.
/// `false` bila masih terbuka setelah 20 detik. Program lain tidak disentuh.
fn close_running(name: &str, exe: &Path) -> bool {
    let mut all = true;
    // SAFETY: handle proses hanya dipakai untuk membaca nama dan menunggu, lalu ditutup.
    unsafe {
        for (_, pid) in windows_of(&format!("{name}Tray"), None).into_iter().filter(|w| w.1 != GetCurrentProcessId()) {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid);
            if p.is_null() {
                continue;
            }
            let mut b = [0u16; 1024];
            let mut n = b.len() as u32;
            if QueryFullProcessImageNameW(p, 0, b.as_mut_ptr(), &mut n) != 0
                && same(Path::new(&String::from_utf16_lossy(&b[..n as usize])), exe)
            {
                for (h, _) in windows_of(MAIN_CLASS, Some(name)).into_iter().filter(|w| w.1 == pid) {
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
        let d = std::env::temp_dir().join(format!("pingcardia-pasang {name} & 100% {}", std::process::id()));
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
        let name: Vec<u8> = "Pingcardia.exe".encode_utf16().flat_map(u16::to_le_bytes).collect();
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
        for f in [p.dir.join("catatan.txt"), data.join("pingcardia.db"), data.join("pingcardia.db-wal"), data.join("foto.jpg")] {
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
        assert!(!data.join("pingcardia.db").exists() && !data.join("pingcardia.db-wal").exists() && data.join("foto.jpg").exists());
        assert!(program.exists());
        // Menghapus yang sudah tidak ada bukan kesalahan.
        p.remove(None).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn installing_replaces_the_app_under_its_old_name() {
        let d = folder("ganti nama");
        let old = Place { name: OLD_NAME, link: d.join("menu").join("NetLens.lnk"), key: "Software\\Pingcardia-uji nama lama".into(), ..Place::test(&d.join("lama")) };
        let new = Place { old: Some(Box::new(old.clone())), ..Place::test(&d) };
        let program = d.join("unduhan.exe");
        std::fs::write(&program, b"x").unwrap();
        old.install(&program).unwrap();
        assert!(old.exe().ends_with("NetLens.exe") && old.exe().exists() && old.link.exists());
        // Pemasangan yang gagal tidak menyentuh yang lama.
        assert!(new.install(&d.join("tidak-ada.exe")).is_err());
        assert_eq!(old.state(), State::Installed(about::VERSION.into()));
        new.install(&program).unwrap();
        assert_eq!((new.state(), old.state()), (State::Installed(about::VERSION.into()), State::Absent));
        assert!(new.exe().exists() && new.link.exists() && !old.link.exists());
        let t = std::time::Instant::now();
        while old.exe().exists() && t.elapsed().as_secs() < 20 {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(!old.exe().exists());
        new.unregister().unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn history_moves_once_and_is_never_overwritten() {
        let d = folder("riwayat");
        let (old, new) = (d.join("NetLens"), d.join("Pingcardia"));
        adopt_history(&old, &new).unwrap();
        assert!(!new.exists());

        std::fs::create_dir_all(&old).unwrap();
        let count = |f: &Path| rusqlite::Connection::open(f).unwrap().query_row("SELECT COUNT(*) FROM targets", [], |r| r.get::<_, i64>(0)).unwrap();
        let c = crate::store::open(&old.join("netlens.db")).unwrap();
        c.execute_batch("INSERT INTO targets VALUES(1,'a','a','icmp',1000,0),(2,'b','b','icmp',1000,0)").unwrap();
        // Masih dipakai: ditolak, dan datanya tetap di tempat lama.
        assert!(old.join("netlens.db-wal").exists() && adopt_history(&old, &new).is_err());
        assert!(old.join("netlens.db").exists() && !new.join("pingcardia.db").exists());
        // Program berhenti mendadak: catatan di file -wal ikut pindah.
        let crash = d.join("mendadak");
        std::fs::create_dir_all(&crash).unwrap();
        for f in ["netlens.db", "netlens.db-wal"] {
            std::fs::copy(old.join(f), crash.join(f)).unwrap();
        }
        drop(c);
        adopt_history(&crash, &d.join("dari mendadak")).unwrap();
        assert_eq!(count(&d.join("dari mendadak").join("pingcardia.db")), 2);

        adopt_history(&old, &new).unwrap();
        assert_eq!(count(&new.join("pingcardia.db")), 2);
        assert!(!old.exists());

        // Riwayat lama yang muncul lagi tidak menimpa yang baru.
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("netlens.db"), b"lain").unwrap();
        adopt_history(&old, &new).unwrap();
        assert_eq!(count(&new.join("pingcardia.db")), 2);
        assert!(old.join("netlens.db").exists());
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
        p.link = d.join("bukan-folder").join("Pingcardia.lnk");
        std::fs::write(d.join("a.exe"), b"x").unwrap();
        assert!(p.install(&d.join("a.exe")).is_err());
        assert!(!p.dir.exists() && p.read("DisplayName").is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
