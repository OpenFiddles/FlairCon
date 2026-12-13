//! Pure, host-testable logic: memory split, swap header, grubenv, cmdline.

pub const MIB: u64 = 1024 * 1024;
pub const GIB: u64 = 1024 * MIB;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryBudget {
    pub total: u64,
    pub system: u64,
    pub game: u64,
    pub background: u64,
    pub tier: &'static str,
}

/// Parse MemTotal (bytes) out of /proc/meminfo contents.
pub fn parse_memtotal(meminfo: &str) -> Option<u64> {
    for line in meminfo.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            let kb: u64 = rest.split_whitespace().next()?.parse().ok()?;
            return Some(kb * 1024);
        }
    }
    None
}

/// system = 20% clamped to [192 MiB, 1 GiB]; game = 65%; background = 15%.
/// On very small RAM the 192 MiB floor would push the sum over 100%, so
/// game/background shrink proportionally into whatever remains. On large
/// RAM the 1 GiB system cap leaves headroom unallocated on purpose.
pub fn split_memory(total: u64) -> MemoryBudget {
    let tier = if total < 1536 * MIB {
        "1gb"
    } else if total < 3072 * MIB {
        "2gb"
    } else {
        "4gb-plus"
    };
    if total == 0 {
        return MemoryBudget { total, system: 0, game: 0, background: 0, tier };
    }
    // Never let the floor starve everything else on tiny systems.
    let system = (total / 5).clamp(192 * MIB, GIB).min(total / 2);
    let mut game = total * 65 / 100;
    let mut background = total * 15 / 100;
    if system + game + background > total {
        let rest = total - system;
        // Keep the 65:15 ratio inside the remainder.
        game = rest * 65 / 80;
        background = rest - game;
    }
    MemoryBudget { total, system, game, background, tier }
}

/// zram disksize: 50% of RAM, capped at 1 GiB.
pub fn zram_disksize(total: u64) -> u64 {
    (total / 2).min(GIB)
}

/// Build the first page of a version-1 swap area (what mkswap writes).
/// Layout (linux/swap.h union swap_header): 1024 bootbits, u32 version,
/// u32 last_page, u32 nr_badpages, uuid[16], volume[16], padding, and the
/// "SWAPSPACE2" signature in the last 10 bytes of the page.
pub fn swap_header_page(page_size: usize, device_bytes: u64, uuid: [u8; 16]) -> Option<Vec<u8>> {
    if page_size < 2048 || device_bytes < (page_size as u64) * 10 {
        return None;
    }
    let mut page = vec![0u8; page_size];
    let last_page = (device_bytes / page_size as u64 - 1) as u32;
    page[1024..1028].copy_from_slice(&1u32.to_ne_bytes()); // version
    page[1028..1032].copy_from_slice(&last_page.to_ne_bytes());
    page[1032..1036].copy_from_slice(&0u32.to_ne_bytes()); // nr_badpages
    page[1036..1052].copy_from_slice(&uuid);
    let label = b"flaircon-zram";
    page[1052..1052 + label.len()].copy_from_slice(label);
    page[page_size - 10..].copy_from_slice(b"SWAPSPACE2");
    Some(page)
}

/// Parse a GRUB environment block (grubenv): `key=value` lines, `#` padding.
/// Returns the value of `key`, if present.
pub fn grubenv_get(block: &[u8], key: &str) -> Option<String> {
    let text = String::from_utf8_lossy(block);
    for line in text.lines() {
        let line = line.trim_end_matches(['#', '\0', ' ']);
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == key {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

pub fn cmdline_has(cmdline: &str, needle: &str) -> bool {
    cmdline.split_whitespace().any(|t| t == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meminfo_parse() {
        let s = "MemTotal:        2048000 kB\nMemFree: 1 kB\n";
        assert_eq!(parse_memtotal(s), Some(2048000 * 1024));
        assert_eq!(parse_memtotal("nope"), None);
    }

    #[test]
    fn split_1gb() {
        let b = split_memory(GIB);
        assert_eq!(b.tier, "1gb");
        assert_eq!(b.system, GIB / 5); // 20% > 192MiB floor
        assert_eq!(b.game, GIB * 65 / 100);
        assert_eq!(b.background, GIB * 15 / 100);
        assert!(b.system + b.game + b.background <= GIB);
    }

    #[test]
    fn split_2gb_and_8gb_cap() {
        let b = split_memory(2 * GIB);
        assert_eq!(b.tier, "2gb");
        assert_eq!(b.system, 2 * GIB / 5);
        let b = split_memory(8 * GIB);
        assert_eq!(b.tier, "4gb-plus");
        assert_eq!(b.system, GIB); // capped
        assert_eq!(b.game, 8 * GIB * 65 / 100);
        assert!(b.system + b.game + b.background < 8 * GIB); // headroom
    }

    #[test]
    fn split_small_floor_shrinks_rest() {
        let total = 512 * MIB;
        let b = split_memory(total);
        assert_eq!(b.system, 192 * MIB); // floor wins over 20% (102MiB)
        assert_eq!(b.system + b.game + b.background, total);
        assert!(b.game > b.background);
        assert_eq!(b.tier, "1gb");
    }

    #[test]
    fn split_tier_boundaries() {
        assert_eq!(split_memory(1024 * MIB).tier, "1gb");
        assert_eq!(split_memory(2048 * MIB).tier, "2gb");
        assert_eq!(split_memory(4096 * MIB).tier, "4gb-plus");
        assert_eq!(split_memory(0).system, 0);
    }

    #[test]
    fn zram_size() {
        assert_eq!(zram_disksize(GIB), GIB / 2);
        assert_eq!(zram_disksize(8 * GIB), GIB);
    }

    #[test]
    fn swap_header_layout() {
        let page = swap_header_page(4096, 512 * MIB, [7u8; 16]).unwrap();
        assert_eq!(page.len(), 4096);
        assert_eq!(&page[4086..], b"SWAPSPACE2");
        assert_eq!(u32::from_ne_bytes(page[1024..1028].try_into().unwrap()), 1);
        assert_eq!(
            u32::from_ne_bytes(page[1028..1032].try_into().unwrap()),
            (512 * MIB / 4096 - 1) as u32
        );
        assert_eq!(&page[1052..1065], b"flaircon-zram");
        assert!(swap_header_page(4096, 4096, [0; 16]).is_none());
    }

    #[test]
    fn grubenv_and_cmdline() {
        let mut block = b"# GRUB Environment Block\nunlocked=1\nsaved_entry=0\n".to_vec();
        block.resize(1024, b'#');
        assert_eq!(grubenv_get(&block, "unlocked").as_deref(), Some("1"));
        assert_eq!(grubenv_get(&block, "missing"), None);
        assert!(cmdline_has("console=ttyS0 flaircon.recovery=1 quiet", "flaircon.recovery=1"));
        assert!(!cmdline_has("flaircon.recovery=10", "flaircon.recovery=1"));
    }
}
