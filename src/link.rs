//! Kondisi koneksi komputer ini sendiri: adapter, gateway, sinyal Wi-Fi, dan kepadatan trafik.
//! Dipakai untuk membedakan "jaringan lambat" dari "koneksi sedang penuh dipakai".

use crate::stats::now_ms;
use std::collections::VecDeque;
use std::net::Ipv4Addr;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::NetworkManagement::IpHelper as ip;
use windows_sys::Win32::NetworkManagement::WiFi as wifi;
use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_INET};
use windows_sys::core::GUID;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum LinkKind {
    #[default]
    Unknown,
    Ethernet,
    Wifi,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct LinkSample {
    pub t: i64,
    pub rx_bps: f32,
    pub tx_bps: f32,
}

#[derive(Default, Clone)]
pub struct Link {
    pub up: bool,
    pub kind: LinkKind,
    pub name: String,
    pub speed_bps: u64,
    pub gateway: Option<Ipv4Addr>,
    pub local: Option<Ipv4Addr>,
    /// dBm, hanya untuk Wi-Fi.
    pub rssi: Option<i32>,
    pub history: VecDeque<LinkSample>,
}

pub struct Sampler {
    wlan: Option<HANDLE>,
    prev: Option<(u32, i64, u64, u64)>,
}

impl Sampler {
    pub fn new() -> Self {
        Sampler { wlan: None, prev: None }
    }

    /// Baca keadaan sekarang ke `link`. Dipanggil sekali per detik.
    pub fn sample(&mut self, link: &parking_lot::RwLock<Link>) {
        let now = now_ms();
        let Some((idx, gateway, local)) = default_route() else {
            self.prev = None;
            let mut l = link.write();
            (l.up, l.gateway, l.rssi) = (false, None, None);
            return;
        };
        // SAFETY: struct diisi oleh GetIfEntry2 berdasarkan InterfaceIndex.
        let row = unsafe {
            let mut r: ip::MIB_IF_ROW2 = std::mem::zeroed();
            r.InterfaceIndex = idx;
            if ip::GetIfEntry2(&mut r) != 0 {
                return;
            }
            r
        };
        let kind = match row.Type {
            6 => LinkKind::Ethernet,
            71 => LinkKind::Wifi,
            _ => LinkKind::Other,
        };
        let rssi = if kind == LinkKind::Wifi { self.rssi(&row.InterfaceGuid) } else { None };
        let sample = self.prev.and_then(|(i, t, rx, tx)| {
            let dt = (now - t) as f32 / 1000.0;
            (i == idx && dt > 0.2 && row.InOctets >= rx && row.OutOctets >= tx).then(|| LinkSample {
                t: now,
                rx_bps: (row.InOctets - rx) as f32 * 8.0 / dt,
                tx_bps: (row.OutOctets - tx) as f32 * 8.0 / dt,
            })
        });
        self.prev = Some((idx, now, row.InOctets, row.OutOctets));

        let mut l = link.write();
        l.up = true;
        l.kind = kind;
        let end = row.Alias.iter().position(|&c| c == 0).unwrap_or(0);
        let alias = String::from_utf16_lossy(&row.Alias[..end]);
        if l.name != alias {
            l.name = alias;
        }
        l.speed_bps = row.ReceiveLinkSpeed;
        (l.gateway, l.local, l.rssi) = (gateway, local, rssi);
        if let Some(s) = sample {
            l.history.push_back(s);
            while l.history.front().is_some_and(|s| s.t < now - crate::stats::RAW_KEEP) {
                l.history.pop_front();
            }
        }
    }

    fn rssi(&mut self, guid: &GUID) -> Option<i32> {
        // SAFETY: pemakaian WLAN API standar; memori dibebaskan dengan WlanFreeMemory.
        unsafe {
            if self.wlan.is_none() {
                let (mut ver, mut h) = (0u32, std::ptr::null_mut());
                if wifi::WlanOpenHandle(2, std::ptr::null(), &mut ver, &mut h) != 0 {
                    return None;
                }
                self.wlan = Some(h);
            }
            let (mut size, mut data) = (0u32, std::ptr::null_mut());
            let r = wifi::WlanQueryInterface(
                self.wlan?, guid, wifi::wlan_intf_opcode_rssi, std::ptr::null(), &mut size, &mut data,
                std::ptr::null_mut(),
            );
            if r != 0 || data.is_null() {
                return None;
            }
            let v = (size >= 4).then(|| *(data as *const i32));
            wifi::WlanFreeMemory(data);
            v
        }
    }
}

fn v4(a: &SOCKADDR_INET) -> Option<Ipv4Addr> {
    // SAFETY: dibaca hanya bila family-nya IPv4.
    unsafe {
        let ip = (a.si_family == AF_INET).then(|| Ipv4Addr::from(a.Ipv4.sin_addr.S_un.S_addr.to_ne_bytes()))?;
        (!ip.is_unspecified()).then_some(ip)
    }
}

/// (indeks adapter, gateway, alamat lokal) dari rute menuju internet.
fn default_route() -> Option<(u32, Option<Ipv4Addr>, Option<Ipv4Addr>)> {
    // SAFETY: semua struct diisi GetBestRoute2; tujuan hanya dipakai untuk memilih rute, tidak dihubungi.
    unsafe {
        let mut dst: SOCKADDR_INET = std::mem::zeroed();
        dst.Ipv4.sin_family = AF_INET;
        dst.Ipv4.sin_addr.S_un.S_addr = u32::from_ne_bytes([1, 1, 1, 1]);
        let (mut row, mut src) = (std::mem::zeroed::<ip::MIB_IPFORWARD_ROW2>(), std::mem::zeroed::<SOCKADDR_INET>());
        if ip::GetBestRoute2(std::ptr::null(), 0, std::ptr::null(), &dst, 0, &mut row, &mut src) != 0 {
            return None;
        }
        Some((row.InterfaceIndex, v4(&row.NextHop), v4(&src)))
    }
}
