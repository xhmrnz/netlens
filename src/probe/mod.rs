pub mod icmp;
pub mod tcp;

use std::net::IpAddr;

/// Identitas sebuah probe, dibawa bolak-balik supaya hasilnya bisa dicocokkan.
#[derive(Clone, Copy, Debug)]
pub struct Tag {
    pub target: i64,
    /// Naik setiap kali alamat/mode target berubah; hasil dari generasi lama dibuang.
    pub gen_: u32,
    /// 0 = pengukuran ujung-ke-ujung, selain itu nomor hop.
    pub ttl: u8,
    pub sent_ms: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// Target sendiri yang menjawab.
    Reply,
    /// Router di tengah jalan menjawab "TTL habis".
    Expired,
    /// Ada router yang menyatakan target tidak terjangkau.
    Unreachable,
    Timeout,
}

#[derive(Clone, Copy, Debug)]
pub struct Reply {
    pub tag: Tag,
    pub outcome: Outcome,
    pub from: Option<IpAddr>,
    pub rtt_us: u32,
}
