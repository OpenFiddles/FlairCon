//! Minimal DHCPv4 client packet logic (pure, host-testable).
//! Transport is AF_PACKET with hand-built Ethernet/IPv4/UDP frames, the
//! same approach as udhcpc: it works before the interface has any address.

use std::net::Ipv4Addr;

pub const MSG_DISCOVER: u8 = 1;
pub const MSG_OFFER: u8 = 2;
pub const MSG_REQUEST: u8 = 3;
pub const MSG_ACK: u8 = 5;
pub const MSG_NAK: u8 = 6;

const MAGIC: [u8; 4] = [99, 130, 83, 99];
const BOOTP_LEN: usize = 236; // fixed part before magic cookie + options

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DhcpReply {
    pub msg_type: u8,
    pub xid: u32,
    pub yiaddr: Ipv4Addr,
    pub server_id: Option<Ipv4Addr>,
    pub netmask: Option<Ipv4Addr>,
    pub router: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    pub lease_secs: u32,
}

fn base_packet(xid: u32, mac: [u8; 6], msg_type: u8) -> Vec<u8> {
    let mut p = vec![0u8; BOOTP_LEN];
    p[0] = 1; // op: BOOTREQUEST
    p[1] = 1; // htype: Ethernet
    p[2] = 6; // hlen
    p[4..8].copy_from_slice(&xid.to_be_bytes());
    p[10..12].copy_from_slice(&0x8000u16.to_be_bytes()); // broadcast flag
    p[28..34].copy_from_slice(&mac); // chaddr
    p.extend_from_slice(&MAGIC);
    p.extend_from_slice(&[53, 1, msg_type]); // DHCP message type
    p.extend_from_slice(&[61, 7, 1]); // client identifier: type 1 + MAC
    p.extend_from_slice(&mac);
    p.extend_from_slice(&[55, 4, 1, 3, 6, 51]); // parameter request list
    p
}

pub fn build_discover(xid: u32, mac: [u8; 6]) -> Vec<u8> {
    let mut p = base_packet(xid, mac, MSG_DISCOVER);
    p.push(255);
    p
}

pub fn build_request(xid: u32, mac: [u8; 6], requested: Ipv4Addr, server: Ipv4Addr) -> Vec<u8> {
    let mut p = base_packet(xid, mac, MSG_REQUEST);
    p.extend_from_slice(&[50, 4]);
    p.extend_from_slice(&requested.octets());
    p.extend_from_slice(&[54, 4]);
    p.extend_from_slice(&server.octets());
    p.push(255);
    p
}

pub fn parse_reply(p: &[u8]) -> Option<DhcpReply> {
    if p.len() < BOOTP_LEN + 4 || p[0] != 2 {
        return None; // not BOOTREPLY
    }
    if p[BOOTP_LEN..BOOTP_LEN + 4] != MAGIC {
        return None;
    }
    let xid = u32::from_be_bytes(p[4..8].try_into().ok()?);
    let yiaddr = Ipv4Addr::new(p[16], p[17], p[18], p[19]);
    let mut r = DhcpReply {
        msg_type: 0,
        xid,
        yiaddr,
        server_id: None,
        netmask: None,
        router: None,
        dns: Vec::new(),
        lease_secs: 3600,
    };
    let mut i = BOOTP_LEN + 4;
    while i < p.len() {
        let code = p[i];
        if code == 255 {
            break;
        }
        if code == 0 {
            i += 1; // pad
            continue;
        }
        if i + 1 >= p.len() {
            return None;
        }
        let len = p[i + 1] as usize;
        let val = p.get(i + 2..i + 2 + len)?;
        match code {
            53 if len == 1 => r.msg_type = val[0],
            1 if len == 4 => r.netmask = Some(Ipv4Addr::new(val[0], val[1], val[2], val[3])),
            3 if len >= 4 => r.router = Some(Ipv4Addr::new(val[0], val[1], val[2], val[3])),
            6 => {
                for c in val.chunks_exact(4) {
                    r.dns.push(Ipv4Addr::new(c[0], c[1], c[2], c[3]));
                }
            }
            51 if len == 4 => r.lease_secs = u32::from_be_bytes(val.try_into().ok()?),
            54 if len == 4 => r.server_id = Some(Ipv4Addr::new(val[0], val[1], val[2], val[3])),
            _ => {}
        }
        i += 2 + len;
    }
    if r.msg_type == 0 {
        return None;
    }
    Some(r)
}

/// Ones-complement checksum (IP header / UDP).
pub fn checksum(data: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    let mut chunks = data.chunks_exact(2);
    for c in &mut chunks {
        sum += u16::from_be_bytes([c[0], c[1]]) as u32;
    }
    if let Some(&last) = chunks.remainder().first() {
        sum += (last as u32) << 8;
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

/// Wrap a DHCP payload in Ethernet + IPv4 (0.0.0.0 -> 255.255.255.255) + UDP 68->67.
pub fn build_frame(mac: [u8; 6], dhcp: &[u8]) -> Vec<u8> {
    let udp_len = 8 + dhcp.len();
    let ip_len = 20 + udp_len;
    let mut f = Vec::with_capacity(14 + ip_len);
    f.extend_from_slice(&[0xff; 6]); // dst MAC broadcast
    f.extend_from_slice(&mac);
    f.extend_from_slice(&0x0800u16.to_be_bytes()); // IPv4
    let ip_start = f.len();
    f.push(0x45); // version + IHL
    f.push(0); // DSCP/ECN
    f.extend_from_slice(&(ip_len as u16).to_be_bytes());
    f.extend_from_slice(&0u16.to_be_bytes()); // identification
    f.extend_from_slice(&0x4000u16.to_be_bytes()); // DF
    f.push(64); // TTL
    f.push(17); // UDP
    f.extend_from_slice(&[0, 0]); // checksum placeholder
    f.extend_from_slice(&[0, 0, 0, 0]); // src 0.0.0.0
    f.extend_from_slice(&[255, 255, 255, 255]); // dst broadcast
    let ip_csum = checksum(&f[ip_start..ip_start + 20]);
    f[ip_start + 10..ip_start + 12].copy_from_slice(&ip_csum.to_be_bytes());
    let udp_start = f.len();
    f.extend_from_slice(&68u16.to_be_bytes());
    f.extend_from_slice(&67u16.to_be_bytes());
    f.extend_from_slice(&(udp_len as u16).to_be_bytes());
    f.extend_from_slice(&[0, 0]); // checksum placeholder
    f.extend_from_slice(dhcp);
    // UDP checksum over pseudo-header + segment.
    let mut pseudo = Vec::with_capacity(12 + udp_len);
    pseudo.extend_from_slice(&[0, 0, 0, 0, 255, 255, 255, 255, 0, 17]);
    pseudo.extend_from_slice(&(udp_len as u16).to_be_bytes());
    pseudo.extend_from_slice(&f[udp_start..]);
    let mut udp_csum = checksum(&pseudo);
    if udp_csum == 0 {
        udp_csum = 0xffff;
    }
    f[udp_start + 6..udp_start + 8].copy_from_slice(&udp_csum.to_be_bytes());
    f
}

/// Extract a DHCP payload from a received Ethernet frame, if it is
/// IPv4/UDP addressed to client port 68. Handles 802.1Q VLAN tags.
pub fn parse_frame(f: &[u8]) -> Option<&[u8]> {
    if f.len() < 14 {
        return None;
    }
    let mut ethertype = u16::from_be_bytes([f[12], f[13]]);
    let mut off = 14;
    if ethertype == 0x8100 {
        if f.len() < 18 {
            return None;
        }
        ethertype = u16::from_be_bytes([f[16], f[17]]);
        off = 18;
    }
    if ethertype != 0x0800 {
        return None;
    }
    let ip = f.get(off..)?;
    if ip.len() < 20 || ip[0] >> 4 != 4 || ip[9] != 17 {
        return None;
    }
    let ihl = (ip[0] & 0x0f) as usize * 4;
    let total = u16::from_be_bytes([ip[2], ip[3]]) as usize;
    let ip = ip.get(..total.min(ip.len()))?;
    let udp = ip.get(ihl..)?;
    if udp.len() < 8 {
        return None;
    }
    let dst_port = u16::from_be_bytes([udp[2], udp[3]]);
    if dst_port != 68 {
        return None;
    }
    let udp_len = u16::from_be_bytes([udp[4], udp[5]]) as usize;
    udp.get(8..udp_len.min(udp.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: [u8; 6] = [0x52, 0x54, 0x00, 0x12, 0x34, 0x56];

    fn fake_offer(xid: u32) -> Vec<u8> {
        let mut p = vec![0u8; BOOTP_LEN];
        p[0] = 2;
        p[1] = 1;
        p[2] = 6;
        p[4..8].copy_from_slice(&xid.to_be_bytes());
        p[16..20].copy_from_slice(&[10, 0, 2, 15]); // yiaddr
        p[28..34].copy_from_slice(&MAC);
        p.extend_from_slice(&MAGIC);
        p.extend_from_slice(&[53, 1, MSG_OFFER]);
        p.extend_from_slice(&[54, 4, 10, 0, 2, 2]);
        p.extend_from_slice(&[51, 4]);
        p.extend_from_slice(&86400u32.to_be_bytes());
        p.extend_from_slice(&[1, 4, 255, 255, 255, 0]);
        p.extend_from_slice(&[3, 4, 10, 0, 2, 2]);
        p.extend_from_slice(&[6, 8, 10, 0, 2, 3, 1, 1, 1, 1]);
        p.push(255);
        p
    }

    #[test]
    fn discover_layout() {
        let p = build_discover(0xdeadbeef, MAC);
        assert_eq!(p[0], 1);
        assert_eq!(&p[4..8], &0xdeadbeefu32.to_be_bytes());
        assert_eq!(&p[28..34], &MAC);
        assert_eq!(&p[BOOTP_LEN..BOOTP_LEN + 4], &MAGIC);
        assert_eq!(*p.last().unwrap(), 255);
    }

    #[test]
    fn parse_offer() {
        let r = parse_reply(&fake_offer(42)).unwrap();
        assert_eq!(r.msg_type, MSG_OFFER);
        assert_eq!(r.xid, 42);
        assert_eq!(r.yiaddr, Ipv4Addr::new(10, 0, 2, 15));
        assert_eq!(r.server_id, Some(Ipv4Addr::new(10, 0, 2, 2)));
        assert_eq!(r.netmask, Some(Ipv4Addr::new(255, 255, 255, 0)));
        assert_eq!(r.router, Some(Ipv4Addr::new(10, 0, 2, 2)));
        assert_eq!(r.dns, vec![Ipv4Addr::new(10, 0, 2, 3), Ipv4Addr::new(1, 1, 1, 1)]);
        assert_eq!(r.lease_secs, 86400);
    }

    #[test]
    fn parse_rejects_garbage() {
        assert!(parse_reply(&[]).is_none());
        assert!(parse_reply(&build_discover(1, MAC)).is_none()); // request, not reply
        let mut bad = fake_offer(1);
        bad[BOOTP_LEN] = 0; // break magic
        assert!(parse_reply(&bad).is_none());
    }

    #[test]
    fn frame_roundtrip_and_checksums() {
        // Build a client frame, then flip ports to simulate a server reply
        // frame carrying an offer, and parse it back.
        let offer = fake_offer(7);
        let mut frame = build_frame(MAC, &offer);
        // IP header checksum must validate to zero.
        assert_eq!(checksum(&frame[14..34]), 0);
        // Swap UDP ports 68->67 becomes 67->68.
        frame[34..36].copy_from_slice(&67u16.to_be_bytes());
        frame[36..38].copy_from_slice(&68u16.to_be_bytes());
        let payload = parse_frame(&frame).unwrap();
        let r = parse_reply(payload).unwrap();
        assert_eq!(r.msg_type, MSG_OFFER);
        assert_eq!(r.xid, 7);
        // Wrong dst port is rejected.
        frame[36..38].copy_from_slice(&69u16.to_be_bytes());
        assert!(parse_frame(&frame).is_none());
    }

    #[test]
    fn request_carries_options() {
        let p = build_request(9, MAC, Ipv4Addr::new(10, 0, 2, 15), Ipv4Addr::new(10, 0, 2, 2));
        let has = |opt: &[u8]| p.windows(opt.len()).any(|w| w == opt);
        assert!(has(&[50, 4, 10, 0, 2, 15]));
        assert!(has(&[54, 4, 10, 0, 2, 2]));
        assert!(has(&[53, 1, MSG_REQUEST]));
    }
}
