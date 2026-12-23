//! Informasi tentang aplikasi ini: versi, pemakaian memori, dan pengecekan pembaruan.

use crate::http;
use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX};
use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

pub const AUTHOR: &str = "xhmrnz";
pub const REPO: &str = "https://github.com/xhmrnz/pingcardia";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Versi terbaru dibaca dari Cargo.toml di cabang utama, karena Pingcardia dibagikan sebagai kode sumber.
const LATEST: (&str, &str) = ("raw.githubusercontent.com", "/xhmrnz/pingcardia/main/Cargo.toml");

/// Waktu perubahan terakhir (ms), diisi oleh build.rs.
pub fn updated() -> i64 {
    env!("PINGCARDIA_UPDATED").parse::<i64>().unwrap_or(0) * 1000
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Update {
    #[default]
    Unknown,
    Checking,
    Latest,
    New(String),
    Failed,
}

/// Memori yang hanya dipakai proses ini, dalam byte.
pub fn memory() -> u64 {
    // SAFETY: struct kosong yang ukurannya disebutkan; handle proses sendiri selalu sah.
    unsafe {
        let mut m: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
        m.cb = size_of_val(&m) as u32;
        GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut m).cast::<PROCESS_MEMORY_COUNTERS>(), m.cb);
        m.PrivateUsage as u64
    }
}

/// Waktu prosesor yang sudah dipakai proses ini, dalam detik.
pub fn cpu_seconds() -> f64 {
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut a, mut b, mut kernel, mut user) = (z, z, z, z);
    // SAFETY: keempat struct sah dan handle proses sendiri selalu sah.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut kernel, &mut user) };
    let s = |t: FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7;
    s(kernel) + s(user)
}

pub fn program_size() -> u64 {
    std::env::current_exe().and_then(std::fs::metadata).map_or(0, |m| m.len())
}

/// Hanya dipanggil saat pengguna menekan tombolnya; Pingcardia tidak pernah mengecek sendiri.
pub fn check() -> Update {
    match http::text(LATEST.0, LATEST.1).as_deref().and_then(version_in) {
        Some(v) if newer(&v, VERSION) => Update::New(v),
        Some(_) => Update::Latest,
        None => Update::Failed,
    }
}

fn version_in(toml: &str) -> Option<String> {
    let v = toml.lines().find_map(|l| l.strip_prefix("version = \"")?.strip_suffix('"'))?;
    parts(v).map(|_| v.to_string())
}

fn parts(v: &str) -> Option<[u32; 3]> {
    let p: Vec<u32> = v.split('.').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    p.try_into().ok()
}

pub fn newer(a: &str, b: &str) -> bool {
    parts(a) > parts(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_and_compared_as_numbers() {
        assert_eq!(version_in("[package]\nname = \"pingcardia\"\nversion = \"1.2.3\"\n[dependencies]\nx = { version = \"9\" }"), Some("1.2.3".into()));
        assert_eq!(version_in("<html>login</html>"), None);
        assert!(newer("0.10.0", "0.9.9") && !newer("0.2.0", "0.2.0") && !newer("0.1.9", "0.2.0"));
        assert_eq!(version_in(include_str!("../Cargo.toml")).as_deref(), Some(VERSION));
    }

    #[test]
    fn own_facts_are_plausible() {
        assert!(memory() > 1_000_000 && program_size() > 1_000_000 && updated() > 1_700_000_000_000);
    }

    /// Butuh internet: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn published_version_can_be_read() {
        assert!(http::text(LATEST.0, LATEST.1).as_deref().and_then(version_in).is_some());
        assert_eq!(http::text(LATEST.0, "/xhmrnz/pingcardia/main/tidak-ada"), None);
    }
}
