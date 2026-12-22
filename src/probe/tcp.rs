//! Pengukuran lewat jabat tangan TCP, untuk target yang memblokir ping.
//!
//! Setiap target juga diuji dengan TTL=1. Bila koneksi ber-TTL 1 tetap berhasil padahal
//! targetnya jauh, berarti ada firewall/proxy/antivirus yang menjawab atas nama target,
//! dan angka TCP-nya tidak menggambarkan jarak yang sebenarnya.

use super::{Outcome, Reply, Tag};
use std::net::{IpAddr, SocketAddr};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinSock as ws;

/// SYN dikirim ulang Windows setelah 1 detik; di atas itu paket pertama pasti hilang.
const TCP_TIMEOUT: Duration = Duration::from_millis(990);

/// TCP_INITIAL_RTO_NO_SYN_RETRANSMISSIONS
const NO_SYN_RETRY: u8 = 0xFE;

pub struct TcpProbe {
    pub tag: Tag,
    pub addr: SocketAddr,
    /// 0 = TTL bawaan sistem.
    pub ttl: u8,
}

struct Flight {
    sock: ws::SOCKET,
    tag: Tag,
    ip: IpAddr,
    sent: Instant,
}

impl Drop for Flight {
    fn drop(&mut self) {
        // SAFETY: soket milik struct ini. Linger 0 supaya tidak menumpuk TIME_WAIT.
        unsafe {
            let l = ws::LINGER { l_onoff: 1, l_linger: 0 };
            ws::setsockopt(self.sock, ws::SOL_SOCKET, ws::SO_LINGER, &l as *const _ as *const u8, size_of_val(&l) as i32);
            ws::closesocket(self.sock);
        }
    }
}

pub fn run(rx: Receiver<TcpProbe>, on_result: impl Fn(Reply)) {
    // SAFETY: inisialisasi Winsock standar.
    unsafe {
        let mut d: ws::WSADATA = std::mem::zeroed();
        ws::WSAStartup(0x0202, &mut d);
    }
    let mut fly: Vec<Flight> = Vec::new();
    loop {
        // Tidur penuh bila tidak ada soket yang ditunggu.
        let first = if fly.is_empty() {
            match rx.recv_timeout(Duration::from_secs(3600)) {
                Ok(p) => Some(p),
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            rx.try_recv().ok()
        };
        for p in first.into_iter().chain(std::iter::from_fn(|| rx.try_recv().ok())) {
            let tag = p.tag;
            match start(p) {
                Some(f) => fly.push(f),
                None => on_result(Reply { tag, outcome: Outcome::Unreachable, from: None, rtt_us: 0 }),
            }
        }
        if fly.is_empty() {
            continue;
        }
        let mut fds: Vec<ws::WSAPOLLFD> =
            fly.iter().map(|f| ws::WSAPOLLFD { fd: f.sock, events: ws::POLLWRNORM, revents: 0 }).collect();
        // SAFETY: fds valid selama pemanggilan.
        unsafe { ws::WSAPoll(fds.as_mut_ptr(), fds.len() as u32, 10) };
        let now = Instant::now();
        for i in (0..fly.len()).rev() {
            let (re, f) = (fds[i].revents, &fly[i]);
            let took = now - f.sent;
            let outcome = if re & (ws::POLLHUP | ws::POLLERR) != 0 {
                // Koneksi ditolak (RST) tetap bukti bahwa target hidup dan menjawab.
                if so_error(f.sock) == ws::WSAECONNREFUSED { Outcome::Reply } else { Outcome::Unreachable }
            } else if re & ws::POLLWRNORM != 0 {
                Outcome::Reply
            } else if took >= TCP_TIMEOUT {
                Outcome::Timeout
            } else {
                continue;
            };
            let f = fly.swap_remove(i);
            on_result(Reply { tag: f.tag, outcome, from: Some(f.ip), rtt_us: took.as_micros() as u32 });
        }
    }
}

fn so_error(s: ws::SOCKET) -> i32 {
    let (mut e, mut len) = (0i32, 4i32);
    // SAFETY: buffer 4 byte sesuai SO_ERROR.
    unsafe { ws::getsockopt(s, ws::SOL_SOCKET, ws::SO_ERROR, &mut e as *mut _ as *mut u8, &mut len) };
    e
}

fn start(p: TcpProbe) -> Option<Flight> {
    // SAFETY: pemakaian Winsock standar; Flight menutup soket saat dibuang.
    unsafe {
        let v6 = p.addr.is_ipv6();
        let sock = ws::socket(if v6 { ws::AF_INET6 } else { ws::AF_INET } as i32, ws::SOCK_STREAM, ws::IPPROTO_TCP);
        if sock == ws::INVALID_SOCKET {
            return None;
        }
        let mut f = Flight { sock, tag: p.tag, ip: p.addr.ip(), sent: Instant::now() };
        let mut on = 1u32;
        ws::ioctlsocket(sock, ws::FIONBIO, &mut on);
        // Tanpa ini Windows mengulang SYN beberapa kali setelah ditolak, sehingga port tertutup
        // tampak seperti latensi 2 detik.
        let rto = ws::TCP_INITIAL_RTO_PARAMETERS { Rtt: 0, MaxSynRetransmissions: NO_SYN_RETRY };
        let mut got = 0u32;
        ws::WSAIoctl(
            sock, ws::SIO_TCP_INITIAL_RTO, &rto as *const _ as *const _, size_of_val(&rto) as u32,
            std::ptr::null_mut(), 0, &mut got, std::ptr::null_mut(), None,
        );
        if p.ttl > 0 {
            let ttl = p.ttl as i32;
            let (lvl, opt) =
                if v6 { (ws::IPPROTO_IPV6, ws::IPV6_UNICAST_HOPS) } else { (ws::IPPROTO_IP, ws::IP_TTL) };
            ws::setsockopt(sock, lvl, opt, &ttl as *const _ as *const u8, 4);
        }
        f.sent = Instant::now();
        let r = match p.addr {
            SocketAddr::V4(a) => {
                let mut s: ws::SOCKADDR_IN = std::mem::zeroed();
                s.sin_family = ws::AF_INET;
                s.sin_port = a.port().to_be();
                s.sin_addr.S_un.S_addr = u32::from_ne_bytes(a.ip().octets());
                ws::connect(sock, &s as *const _ as *const ws::SOCKADDR, size_of_val(&s) as i32)
            }
            SocketAddr::V6(a) => {
                let mut s: ws::SOCKADDR_IN6 = std::mem::zeroed();
                s.sin6_family = ws::AF_INET6;
                s.sin6_port = a.port().to_be();
                s.sin6_addr.u.Byte = a.ip().octets();
                ws::connect(sock, &s as *const _ as *const ws::SOCKADDR, size_of_val(&s) as i32)
            }
        };
        if r != 0 && ws::WSAGetLastError() != ws::WSAEWOULDBLOCK {
            return None;
        }
        Some(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    fn probe(addr: SocketAddr) -> Reply {
        let (tx, rx) = channel();
        let (out, got) = channel();
        std::thread::spawn(move || run(rx, |r| { let _ = out.send(r); }));
        tx.send(TcpProbe { tag: Tag { target: 1, gen_: 0, ttl: 0, sent_ms: 0 }, addr, ttl: 0 }).unwrap();
        got.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn open_port_answers() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let r = probe(l.local_addr().unwrap());
        assert_eq!(r.outcome, Outcome::Reply);
        assert!(r.rtt_us < 200_000);
    }

    #[test]
    fn closed_port_still_proves_host_is_alive_and_is_fast() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        drop(l);
        let r = probe(a);
        assert_eq!(r.outcome, Outcome::Reply, "{r:?}");
        assert!(r.rtt_us < 400_000, "{r:?}");
    }
}
