//! HTTPS lewat WinHTTP bawaan Windows, jadi proxy dan sertifikat mengikuti setelan komputer.
//! Dipakai hanya saat pengguna menekan "Cek pembaruan" atau "Tes kecepatan".

use crate::notify::wide;
use core::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::*;

struct Handle(*mut c_void);
// SAFETY: handle WinHTTP boleh dipakai dari thread mana pun; di sini selalu oleh satu thread pada satu waktu.
unsafe impl Send for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: handle dibuka di file ini dan hanya ditutup di sini.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}
fn handle(h: *mut c_void) -> Option<Handle> {
    (!h.is_null()).then_some(Handle(h))
}

/// Sambungan ke satu server. Permintaan berurutan memakai koneksi TCP yang sama.
pub struct Conn {
    // Urutan penting: koneksi ditutup sebelum sesinya.
    conn: Handle,
    _session: Handle,
}

impl Conn {
    pub fn open(host: &str) -> Option<Conn> {
        // SAFETY: semua teks berakhiran nol dan hidup selama panggilan.
        unsafe {
            let s = handle(WinHttpOpen(wide("Pingcardia").as_ptr(), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, null(), null(), 0))?;
            WinHttpSetTimeouts(s.0, 5000, 5000, 5000, 8000);
            let conn = handle(WinHttpConnect(s.0, wide(host).as_ptr(), 443, 0))?;
            Some(Conn { conn, _session: s })
        }
    }

    fn request(&self, verb: &str, path: &str) -> Option<Handle> {
        // SAFETY: seperti di atas; handle koneksi masih terbuka selama `self` ada.
        handle(unsafe { WinHttpOpenRequest(self.conn.0, wide(verb).as_ptr(), wide(path).as_ptr(), null(), null(), null(), WINHTTP_FLAG_SECURE) })
    }

    /// Menunggu jawaban; `Some` hanya bila statusnya 200.
    fn answered(req: &Handle) -> Option<()> {
        let (mut status, mut len) = (0u32, 4u32);
        // SAFETY: `status` cukup untuk angka 4 byte yang diminta.
        unsafe {
            if WinHttpReceiveResponse(req.0, null_mut()) == 0 {
                return None;
            }
            WinHttpQueryHeaders(req.0, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, null(), (&raw mut status).cast(), &mut len, null_mut());
        }
        (status == 200).then_some(())
    }

    /// Mengalirkan isi jawaban ke `each`; berhenti lebih awal bila `each` mengembalikan `false`.
    pub fn get(&self, path: &str, mut each: impl FnMut(&[u8]) -> bool) -> Option<()> {
        let req = self.request("GET", path)?;
        // SAFETY: permintaan tanpa isi.
        if unsafe { WinHttpSendRequest(req.0, null(), 0, null(), 0, 0, 0) } == 0 {
            return None;
        }
        Self::answered(&req)?;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut n = 0;
            // SAFETY: buffer dan panjangnya sesuai.
            if unsafe { WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) } == 0 {
                return None;
            }
            if n == 0 || !each(&buf[..n as usize]) {
                return Some(());
            }
        }
    }

    /// Mengirim `len` byte yang diambil berulang dari `data`. Selesai setelah server menerima semuanya.
    pub fn post(&self, path: &str, data: &[u8], len: usize, go: impl Fn() -> bool) -> Option<()> {
        let req = self.request("POST", path)?;
        // SAFETY: panjang isi disebutkan di sini dan dipenuhi oleh perulangan di bawah.
        if unsafe { WinHttpSendRequest(req.0, null(), 0, null(), 0, len as u32, 0) } == 0 {
            return None;
        }
        let mut left = len;
        while left > 0 {
            let (n, mut sent) = (left.min(data.len()), 0);
            // SAFETY: `data` hidup selama panggilan dan panjangnya sesuai.
            if !go() || unsafe { WinHttpWriteData(req.0, data.as_ptr().cast(), n as u32, &mut sent) } == 0 || sent == 0 {
                return None;
            }
            left -= sent as usize;
        }
        Self::answered(&req)
    }
}

/// Teks pendek; `None` bila gagal atau lebih dari 64 KB.
pub fn text(host: &str, path: &str) -> Option<String> {
    let mut out = Vec::new();
    Conn::open(host)?.get(path, |b| {
        out.extend_from_slice(b);
        out.len() <= 64 * 1024
    })?;
    (out.len() <= 64 * 1024).then(|| String::from_utf8(out).ok())?
}
