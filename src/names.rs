//! Nama host (PTR), pemilik jaringan (ASN), dan resolusi alamat target.
//! Semua berjalan di beberapa thread kecil supaya DNS yang lambat tidak mengganggu pengukuran.

use crate::tf;
use parking_lot::{Mutex, RwLock};
use std::collections::HashMap;
use std::net::{IpAddr, ToSocketAddrs};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use windows_sys::Win32::NetworkManagement::Dns::{
    DNS_QUERY_STANDARD, DNS_RECORDW, DNS_TYPE_PTR, DNS_TYPE_TEXT, DnsFree, DnsFreeRecordList, DnsQuery_W,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostInfo {
    pub name: Option<String>,
    pub asn: Option<u32>,
    pub org: Option<String>,
}

pub enum Job {
    Info { ip: IpAddr, owner: bool },
    Resolve { target: i64, gen_: u32, host: String },
}

pub struct Resolved {
    pub target: i64,
    pub gen_: u32,
    pub result: Result<IpAddr, NoAddress>,
}

/// Alasan alamat tidak ditemukan; kalimatnya dibuat saat ditampilkan supaya mengikuti bahasa.
#[derive(Clone, Debug, PartialEq)]
pub enum NoAddress {
    UnknownName(String),
    NoIp(String),
}

impl std::fmt::Display for NoAddress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&match self {
            NoAddress::UnknownName(h) => tf!("DNS does not know the name \"{h}\"", "Nama \"{h}\" tidak ditemukan di DNS"),
            NoAddress::NoIp(h) => tf!("\"{h}\" has no IP address", "\"{h}\" tidak punya alamat IP"),
        })
    }
}

pub struct Names {
    map: Arc<RwLock<HashMap<IpAddr, HostInfo>>>,
    tx: Sender<Job>,
}

impl Names {
    pub fn start(on_resolved: impl Fn(Resolved) + Send + Sync + 'static) -> Self {
        let (tx, rx) = channel::<Job>();
        let (rx, map) = (Arc::new(Mutex::new(rx)), Arc::new(RwLock::new(HashMap::new())));
        let cb = Arc::new(on_resolved);
        for i in 0..4 {
            let (rx, map, cb) = (rx.clone(), map.clone(), cb.clone());
            std::thread::Builder::new()
                .name(format!("dns-{i}"))
                .stack_size(256 * 1024)
                .spawn(move || worker(&rx, &map, &*cb))
                .expect("thread dns");
        }
        Names { map, tx }
    }

    pub fn get(&self, ip: &IpAddr) -> Option<HostInfo> {
        self.map.read().get(ip).cloned()
    }

    /// Minta info alamat ini bila belum pernah diminta.
    pub fn want(&self, ip: IpAddr, owner: bool) {
        if self.map.read().contains_key(&ip) {
            return;
        }
        let mut m = self.map.write();
        if let std::collections::hash_map::Entry::Vacant(e) = m.entry(ip) {
            e.insert(HostInfo::default());
            let _ = self.tx.send(Job::Info { ip, owner });
        }
    }

    pub fn set(&self, ip: IpAddr, info: HostInfo) {
        self.map.write().insert(ip, info);
    }

    pub fn resolve(&self, target: i64, gen_: u32, host: String) {
        let _ = self.tx.send(Job::Resolve { target, gen_, host });
    }

    /// Setelan pemilik jaringan berubah: lupakan semuanya supaya dicari ulang.
    pub fn clear(&self) {
        self.map.write().clear();
    }
}

fn worker(rx: &Mutex<Receiver<Job>>, map: &RwLock<HashMap<IpAddr, HostInfo>>, cb: &dyn Fn(Resolved)) {
    loop {
        let job = rx.lock().recv();
        match job {
            Err(_) => return,
            Ok(Job::Resolve { target, gen_, host }) => cb(Resolved { target, gen_, result: resolve(&host) }),
            Ok(Job::Info { ip, owner }) => {
                if let Some(n) = query(&ptr_name(ip), DNS_TYPE_PTR) {
                    map.write().entry(ip).or_default().name = Some(n.trim_end_matches('.').to_string());
                }
                if owner
                    && is_public(ip)
                    && let Some((asn, org)) = owner_of(ip)
                {
                    let mut m = map.write();
                    let e = m.entry(ip).or_default();
                    (e.asn, e.org) = (Some(asn), org);
                }
            }
        }
    }
}

fn resolve(host: &str) -> Result<IpAddr, NoAddress> {
    if let Ok(ip) = host.parse() {
        return Ok(ip);
    }
    let all: Vec<IpAddr> = (host, 0)
        .to_socket_addrs()
        .map_err(|_| NoAddress::UnknownName(host.into()))?
        .map(|a| a.ip())
        .collect();
    all.iter().find(|a| a.is_ipv4()).or(all.first()).copied().ok_or_else(|| NoAddress::NoIp(host.into()))
}

/// Alamat yang boleh dicari pemiliknya: hanya alamat internet publik.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            let cgnat = o[0] == 100 && (64..128).contains(&o[1]);
            !(a.is_private() || a.is_loopback() || a.is_link_local() || a.is_unspecified() || a.is_multicast()
                || a.is_broadcast() || a.is_documentation() || cgnat || o[0] >= 240)
        }
        IpAddr::V6(a) => (a.segments()[0] & 0xe000) == 0x2000,
    }
}

fn reversed(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            format!("{}.{}.{}.{}", o[3], o[2], o[1], o[0])
        }
        IpAddr::V6(a) => {
            let n: Vec<String> =
                a.octets().iter().rev().flat_map(|b| [b & 15, b >> 4]).map(|x| format!("{x:x}")).collect();
            n.join(".")
        }
    }
}

fn ptr_name(ip: IpAddr) -> String {
    format!("{}.{}", reversed(ip), if ip.is_ipv4() { "in-addr.arpa" } else { "ip6.arpa" })
}

fn owner_of(ip: IpAddr) -> Option<(u32, Option<String>)> {
    let zone = if ip.is_ipv4() { "origin" } else { "origin6" };
    let a = query(&format!("{}.{zone}.asn.cymru.com", reversed(ip)), DNS_TYPE_TEXT)?;
    let asn = parse_origin(&a)?;
    let org = query(&format!("AS{asn}.asn.cymru.com"), DNS_TYPE_TEXT).and_then(|s| parse_org(&s));
    Some((asn, org))
}

/// "13335 | 1.1.1.0/24 | AU | apnic | 2011-08-11" -> 13335
fn parse_origin(s: &str) -> Option<u32> {
    s.split('|').next()?.split_whitespace().next()?.parse().ok()
}

/// "13335 | US | arin | 2010-07-14 | CLOUDFLARENET - Cloudflare, Inc., US" -> "Cloudflare, Inc."
fn parse_org(s: &str) -> Option<String> {
    let raw = s.split('|').nth(4)?.trim();
    let raw = raw.split_once(" - ").map_or(raw, |x| x.1);
    let raw = match raw.rsplit_once(", ") {
        Some((a, cc)) if cc.len() == 2 => a,
        _ => raw,
    };
    let clean = raw.trim().trim_end_matches("-AS-ID").trim_end_matches("-AS");
    (!clean.is_empty()).then(|| clean.to_string())
}

fn query(name: &str, kind: u16) -> Option<String> {
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut rec: *mut DNS_RECORDW = std::ptr::null_mut();
    // SAFETY: rec dibebaskan dengan DnsFree; isi union dibaca sesuai wType.
    unsafe {
        let st = DnsQuery_W(
            wide.as_ptr(), kind, DNS_QUERY_STANDARD, std::ptr::null_mut(), &mut rec as *mut _ as *mut _,
            std::ptr::null_mut(),
        );
        if st != 0 || rec.is_null() {
            return None;
        }
        let mut out = None;
        let mut p = rec;
        while !p.is_null() && out.is_none() {
            if (*p).wType == kind {
                out = match kind {
                    DNS_TYPE_PTR => from_wide((*p).Data.PTR.pNameHost),
                    _ if (*p).Data.TXT.dwStringCount > 0 => from_wide((*p).Data.TXT.pStringArray[0]),
                    _ => None,
                };
            }
            p = (*p).pNext;
        }
        DnsFree(rec as *const _, DnsFreeRecordList);
        out
    }
}

unsafe fn from_wide(p: *const u16) -> Option<String> {
    if p.is_null() {
        return None;
    }
    // SAFETY: pemanggil menjamin string berakhiran nol.
    unsafe {
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cymru_answers() {
        assert_eq!(parse_origin("13335 | 1.1.1.0/24 | AU | apnic | 2011-08-11"), Some(13335));
        assert_eq!(parse_origin("23028 23029 | 216.90.108.0/24 | US | arin | 1998"), Some(23028));
        assert_eq!(
            parse_org("13335 | US | arin | 2010-07-14 | CLOUDFLARENET - Cloudflare, Inc., US").as_deref(),
            Some("Cloudflare, Inc.")
        );
        assert_eq!(parse_org("15169 | US | arin | 2000-03-30 | GOOGLE, US").as_deref(), Some("GOOGLE"));
    }

    #[test]
    fn never_looks_up_private_addresses() {
        for ip in ["10.0.0.2", "192.168.1.1", "172.16.0.1", "100.64.0.1", "169.254.1.1", "127.0.0.1", "fe80::1", "fd00::1"] {
            assert!(!is_public(ip.parse().unwrap()), "{ip}");
        }
        assert!(is_public("1.1.1.1".parse().unwrap()) && is_public("2606:4700::1111".parse().unwrap()));
    }

    #[test]
    fn reverse_names() {
        assert_eq!(ptr_name("192.168.1.10".parse().unwrap()), "10.1.168.192.in-addr.arpa");
        assert!(ptr_name("2001:db8::1".parse().unwrap()).starts_with("1.0.0.0."));
    }
}
