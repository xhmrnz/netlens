//! Pengirim ICMP asinkron lewat ICMP API Windows, tanpa hak administrator.
//!
//! Satu thread mengirim semua probe dan menerima balasan lewat APC, jadi ratusan probe
//! yang sedang berjalan tidak butuh thread tambahan. Waktu tempuh diukur sendiri dengan
//! QueryPerformanceCounter karena API-nya hanya melaporkan milidetik bulat.

use super::{Outcome, Reply, Tag};
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, GetLastError, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    ICMP_ECHO_REPLY, ICMPV6_ECHO_REPLY_LH, IP_OPTION_INFORMATION, Icmp6CreateFile, Icmp6ParseReplies,
    Icmp6SendEcho2, IcmpCloseHandle, IcmpCreateFile, IcmpParseReplies, IcmpSendEcho2,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET6, SOCKADDR_IN6};
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

const IP_SUCCESS: u32 = 0;
const IP_TTL_EXPIRED_TRANSIT: u32 = 11013;
const IP_TTL_EXPIRED_REASSEM: u32 = 11014;
const IP_REQ_TIMED_OUT: u32 = 11010;
const UNREACHABLE: std::ops::RangeInclusive<u32> = 11002..=11005;
const IP6_TIME_EXCEEDED: u32 = 11041;

const PAYLOAD: [u8; 32] = *b"NetLens latency probe 0123456789";
const REPLY_LEN: usize = 256;

#[repr(C, align(16))]
struct Slot {
    reply: [u8; REPLY_LEN],
    opts: IP_OPTION_INFORMATION,
    src6: SOCKADDR_IN6,
    dst6: SOCKADDR_IN6,
    tag: Tag,
    v6: bool,
    idx: usize,
    sent: Instant,
    got: Option<Instant>,
    done: *mut Vec<usize>,
}

pub struct IcmpProber {
    h4: HANDLE,
    h6: HANDLE,
    // Alamat tiap Slot dipegang kernel selama probe berjalan, jadi harus di dalam Box.
    #[allow(clippy::vec_box)]
    slots: Vec<Box<Slot>>,
    free: Vec<usize>,
    /// Slot yang gagal dikirim diistirahatkan dulu, untuk berjaga bila kernel masih memakainya.
    resting: Vec<(Instant, usize)>,
    done: *mut Vec<usize>,
}

unsafe extern "system" fn on_reply(ctx: *mut c_void, _: *mut IO_STATUS_BLOCK, _: u32) {
    let now = Instant::now();
    // SAFETY: ctx adalah Slot milik IcmpProber; APC hanya jalan di thread yang sama saat
    // thread itu menunggu, jadi tidak ada akses bersamaan.
    unsafe {
        let s = &mut *(ctx as *mut Slot);
        if s.got.is_none() {
            s.got = Some(now);
            (*s.done).push(s.idx);
        }
    }
}

impl IcmpProber {
    pub fn new() -> std::io::Result<Self> {
        // SAFETY: pemanggilan API tanpa argumen.
        let (h4, h6) = unsafe { (IcmpCreateFile(), Icmp6CreateFile()) };
        if h4 == INVALID_HANDLE_VALUE {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self {
            h4,
            h6,
            slots: Vec::new(),
            free: Vec::new(),
            resting: Vec::new(),
            done: Box::into_raw(Box::default()),
        })
    }

    fn slot(&mut self) -> usize {
        if let Some(i) = self.free.pop() {
            return i;
        }
        let idx = self.slots.len();
        // SAFETY: semua field struct Windows ini valid bila bernilai nol.
        let (opts, src6, dst6) = unsafe { (std::mem::zeroed(), std::mem::zeroed(), std::mem::zeroed()) };
        self.slots.push(Box::new(Slot {
            reply: [0; REPLY_LEN],
            opts,
            src6,
            dst6,
            tag: Tag { target: 0, gen_: 0, ttl: 0, sent_ms: 0 },
            v6: false,
            idx,
            sent: Instant::now(),
            got: None,
            done: self.done,
        }));
        idx
    }

    /// Kirim satu probe. `Err(kode)` bila Windows menolak mengirim (mis. kabel tercabut).
    pub fn send(&mut self, dst: IpAddr, ttl: u8, timeout: u32, tag: Tag) -> Result<(), u32> {
        let i = self.slot();
        let (h4, h6) = (self.h4, self.h6);
        let s: *mut Slot = &mut *self.slots[i];
        // SAFETY: `s` menunjuk Box yang hidup selama prober hidup; Drop membatalkan probe yang tersisa.
        let ret = unsafe {
            (*s).tag = tag;
            (*s).got = None;
            (*s).opts.Ttl = ttl;
            (*s).sent = Instant::now();
            let payload = PAYLOAD.as_ptr() as *const c_void;
            let (buf, len) = ((*s).reply.as_mut_ptr() as *mut c_void, REPLY_LEN as u32);
            match dst {
                IpAddr::V4(a) => {
                    (*s).v6 = false;
                    let addr = u32::from_ne_bytes(a.octets());
                    IcmpSendEcho2(
                        h4, std::ptr::null_mut(), Some(on_reply), s as *const c_void, addr, payload,
                        PAYLOAD.len() as u16, &(*s).opts, buf, len, timeout,
                    )
                }
                IpAddr::V6(a) => {
                    (*s).v6 = true;
                    (*s).src6.sin6_family = AF_INET6;
                    (*s).dst6.sin6_family = AF_INET6;
                    (*s).dst6.sin6_addr.u.Byte = a.octets();
                    Icmp6SendEcho2(
                        h6, std::ptr::null_mut(), Some(on_reply), s as *const c_void, &(*s).src6, &(*s).dst6,
                        payload, PAYLOAD.len() as u16, &(*s).opts, buf, len, timeout,
                    )
                }
            }
        };
        // SAFETY: membaca kode galat thread ini.
        let err = unsafe { GetLastError() };
        if ret == 0 && err != ERROR_IO_PENDING {
            self.resting.push((Instant::now() + Duration::from_millis(timeout as u64 + 2000), i));
            return Err(err);
        }
        Ok(())
    }

    /// Ambil semua hasil yang sudah tiba. Dipanggil setelah thread selesai menunggu (alertable).
    pub fn drain(&mut self, out: &mut Vec<Reply>) {
        // SAFETY: APC tidak sedang berjalan karena thread ini tidak sedang menunggu.
        let done = unsafe { std::mem::take(&mut *self.done) };
        for i in done {
            if self.resting.iter().any(|r| r.1 == i) {
                continue;
            }
            out.push(Self::parse(&mut self.slots[i]));
            self.free.push(i);
        }
        if !self.resting.is_empty() {
            let now = Instant::now();
            let free = &mut self.free;
            self.resting.retain(|&(t, i)| {
                if t <= now {
                    free.push(i);
                }
                t > now
            });
        }
    }

    fn parse(s: &mut Slot) -> Reply {
        let took = s.got.unwrap_or_else(Instant::now) - s.sent;
        let buf = s.reply.as_mut_ptr() as *mut c_void;
        // SAFETY: buffer diisi kernel; Parse* memeriksa isinya dan mengembalikan jumlah balasan.
        let (status, from, kernel_ms) = unsafe {
            if s.v6 {
                if Icmp6ParseReplies(buf, REPLY_LEN as u32) == 0 {
                    (GetLastError(), None, 0)
                } else {
                    let r = std::ptr::read_unaligned(buf as *const ICMPV6_ECHO_REPLY_LH);
                    let words = r.Address.sin6_addr;
                    let ip = Ipv6Addr::from(words.map(u16::from_be));
                    (r.Status, Some(IpAddr::V6(ip)), r.RoundTripTime)
                }
            } else if IcmpParseReplies(buf, REPLY_LEN as u32) == 0 {
                (GetLastError(), None, 0)
            } else {
                let r = std::ptr::read_unaligned(buf as *const ICMP_ECHO_REPLY);
                let ip = Ipv4Addr::from(r.Address.to_ne_bytes());
                (r.Status, (!ip.is_unspecified()).then_some(IpAddr::V4(ip)), r.RoundTripTime)
            }
        };
        let outcome = match status {
            IP_SUCCESS => Outcome::Reply,
            IP_TTL_EXPIRED_TRANSIT | IP_TTL_EXPIRED_REASSEM | IP6_TIME_EXCEEDED => Outcome::Expired,
            x if UNREACHABLE.contains(&x) => Outcome::Unreachable,
            IP_REQ_TIMED_OUT => Outcome::Timeout,
            _ => Outcome::Timeout,
        };
        let mut us = took.as_micros().min(u32::MAX as u128 - 1) as u32;
        // Bila thread ini terlambat dibangunkan, angka kernel lebih bisa dipercaya.
        if outcome == Outcome::Reply && us > (kernel_ms + 3) * 1000 {
            us = kernel_ms * 1000 + 500;
        }
        Reply { tag: s.tag, outcome, from, rtt_us: us }
    }
}

impl Drop for IcmpProber {
    fn drop(&mut self) {
        // SAFETY: menutup handle membatalkan probe. Slot sengaja dibiarkan (leak) karena kernel
        // mungkin masih menulis ke dalamnya; ini hanya terjadi saat aplikasi ditutup.
        unsafe {
            IcmpCloseHandle(self.h4);
            if self.h6 != INVALID_HANDLE_VALUE {
                IcmpCloseHandle(self.h6);
            }
        }
        std::mem::forget(std::mem::take(&mut self.slots));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::System::Threading::SleepEx;

    fn collect(p: &mut IcmpProber, want: usize) -> Vec<Reply> {
        let (mut out, end) = (Vec::new(), Instant::now() + Duration::from_secs(4));
        while out.len() < want && Instant::now() < end {
            // SAFETY: tidur alertable supaya APC berjalan.
            unsafe { SleepEx(50, 1) };
            p.drain(&mut out);
        }
        out
    }

    #[test]
    fn loopback_v4_and_v6_many_in_flight() {
        let mut p = IcmpProber::new().unwrap();
        for k in 0..200i64 {
            let ip: IpAddr = if k % 2 == 0 { "127.0.0.1" } else { "::1" }.parse().unwrap();
            p.send(ip, 64, 2000, Tag { target: k, gen_: 0, ttl: 0, sent_ms: 0 }).unwrap();
        }
        let r = collect(&mut p, 200);
        assert_eq!(r.len(), 200);
        assert!(r.iter().all(|r| r.outcome == Outcome::Reply && r.from.unwrap().is_loopback()), "{:?}", r[0]);
        let mut ids: Vec<_> = r.iter().map(|r| r.tag.target).collect();
        ids.sort_unstable();
        assert_eq!(ids, (0..200).collect::<Vec<_>>());
        // Slot dipakai ulang, tidak bertambah.
        let n = p.slots.len();
        p.send("127.0.0.1".parse().unwrap(), 64, 2000, Tag { target: 1, gen_: 0, ttl: 0, sent_ms: 0 }).unwrap();
        assert_eq!(collect(&mut p, 1).len(), 1);
        assert_eq!(p.slots.len(), n);
    }
}
