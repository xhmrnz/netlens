//! Bahasa tampilan. Setiap teks ditulis dua bahasa berdampingan di tempat ia dipakai:
//! `t!("English", "Indonesia")` untuk teks tetap, `tf!("{n} lost", "{n} hilang")` untuk teks berisi angka.
//! Text in the interface is written in both languages side by side, right where it is used.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    En,
    Id,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Id];

    /// Nama bahasa dalam bahasanya sendiri, supaya selalu bisa dikenali.
    pub fn name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Id => "Bahasa Indonesia",
        }
    }
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "EN",
            Lang::Id => "ID",
        }
    }
    pub fn parse(s: &str) -> Option<Lang> {
        Lang::ALL.into_iter().find(|l| l.code().eq_ignore_ascii_case(s))
    }
}

#[macro_export]
macro_rules! t {
    ($en:literal, $id:literal) => {
        match $crate::lang::get() {
            $crate::lang::Lang::En => $en,
            $crate::lang::Lang::Id => $id,
        }
    };
}

#[macro_export]
macro_rules! tf {
    ($en:literal, $id:literal $(, $a:expr)* $(,)?) => {
        match $crate::lang::get() {
            $crate::lang::Lang::En => format!($en $(, $a)*),
            $crate::lang::Lang::Id => format!($id $(, $a)*),
        }
    };
}

#[cfg(not(test))]
mod current {
    use super::Lang;
    use std::sync::atomic::{AtomicBool, Ordering};

    static INDONESIAN: AtomicBool = AtomicBool::new(false);

    pub fn get() -> Lang {
        if INDONESIAN.load(Ordering::Relaxed) { Lang::Id } else { Lang::En }
    }
    pub fn set(l: Lang) {
        INDONESIAN.store(l == Lang::Id, Ordering::Relaxed);
    }
    pub fn region() -> Option<String> {
        let mut b = [0u16; 16];
        // SAFETY: buffer dan panjangnya sesuai; Windows menulis paling banyak sepanjang itu.
        let n = unsafe { windows_sys::Win32::Globalization::GetUserDefaultGeoName(b.as_mut_ptr(), b.len() as i32) };
        (n > 1).then(|| String::from_utf16_lossy(&b[..n as usize - 1]))
    }
}

/// Tes berjalan paralel, jadi tiap thread tes punya bahasa dan lokasinya sendiri.
#[cfg(test)]
pub mod current {
    use super::Lang;
    use std::cell::{Cell, RefCell};

    thread_local! {
        static LANG: Cell<Lang> = const { Cell::new(Lang::Id) };
        static REGION: RefCell<Option<String>> = RefCell::new(Some("ID".into()));
    }

    pub fn get() -> Lang {
        LANG.get()
    }
    pub fn set(l: Lang) {
        LANG.set(l);
    }
    pub fn region() -> Option<String> {
        REGION.with_borrow(|r| r.clone())
    }
    pub fn set_region(r: Option<&str>) {
        REGION.set(r.map(Into::into));
    }
}

pub use current::{get, set};

/// Bahasa menurut lokasi di setelan Region Windows. Tidak ada data yang dikirim ke mana pun.
/// Hanya dipakai sebagai saran; pengguna selalu memilih sendiri. `None` = lokasinya tidak diketahui.
pub fn detect() -> Option<Lang> {
    from_region(&current::region()?)
}

fn from_region(r: &str) -> Option<Lang> {
    match r {
        "ID" => Some(Lang::Id),
        // Kode semu: tidak diketahui. Selain itu, negara selalu dua huruf ("001" = dunia).
        "XX" | "ZZ" => None,
        _ if r.len() == 2 && r.chars().all(|c| c.is_ascii_uppercase()) => Some(Lang::En),
        _ => None,
    }
}

/// Tanda desimal: titik dalam bahasa Inggris, koma dalam bahasa Indonesia.
pub fn num(s: String) -> String {
    match get() {
        Lang::En => s,
        Lang::Id => s.replace('.', ","),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_decides_only_when_known() {
        assert_eq!(from_region("ID"), Some(Lang::Id));
        assert_eq!(from_region("US"), Some(Lang::En));
        assert_eq!(from_region("DE"), Some(Lang::En));
        for unknown in ["", "001", "XX", "ZZ"] {
            assert_eq!(from_region(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn text_and_numbers_follow_the_language() {
        let n = 3;
        set(Lang::En);
        assert_eq!((t!("lost", "hilang"), tf!("{n} of {}", "{n} dari {}", 5), num("1.5".into())), ("lost", "3 of 5".into(), "1.5".into()));
        set(Lang::Id);
        assert_eq!((t!("lost", "hilang"), tf!("{n} of {}", "{n} dari {}", 5), num("1.5".into())), ("hilang", "3 dari 5".into(), "1,5".into()));
    }
}
