//! FlairCon OS PID 1 init. Rust + libc only, no shell scripts, no Alpine.
//!
//! Duties: mounts, hostname/sysctls, cgroup v2 memory split, zram swap
//! (own mkswap header + swapon syscall), DHCPv4 client (AF_PACKET),
//! bootloader-state from grubenv, supervise /usr/local/bin/flaircon-shell
//! as uid/gid 1000 with respawn, reap zombies, SIGTERM=poweroff /
//! SIGINT=reboot, recovery shell on flaircon.recovery=1.

mod dhcp;
mod pure;

use std::ffi::CString;
use std::fs;
use std::io::{Read, Write};
use std::net::Ipv4Addr;
use std::os::unix::io::FromRawFd;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use pure::{cmdline_has, grubenv_get, parse_memtotal, split_memory, swap_header_page, zram_disksize};

const SHELL_PATH: &str = "/usr/local/bin/flaircon-shell";
const UID: u32 = 0;
const GID: u32 = 0;
static SHELL_PID: AtomicI32 = AtomicI32::new(0);
static LOG_LOCK: Mutex<()> = Mutex::new(());

fn log(msg: &str) {
    let _g = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let line = format!("[flaircon-init] {msg}\n");
    for path in ["/dev/ttyAMA0", "/dev/console", "/tmp/flaircon-init.log"] {
        if let Ok(mut f) = fs::OpenOptions::new().append(true).open(path) {
            let _ = f.write_all(line.as_bytes());
        }
    }
}

fn cstr(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

fn mount_fs(src: &str, target: &str, fstype: &str, flags: libc::c_ulong, data: &str) -> bool {
    let _ = fs::create_dir_all(target);
    let src_c = cstr(src);
    let target_c = cstr(target);
    let fstype_c = cstr(fstype);
    let data_c = cstr(data);
    let r = unsafe {
        libc::mount(
            src_c.as_ptr(),
            target_c.as_ptr(),
            if fstype.is_empty() { std::ptr::null() } else { fstype_c.as_ptr() },
            flags,
            if data.is_empty() { std::ptr::null() } else { data_c.as_ptr() as *const libc::c_void },
        )
    };
    if r != 0 {
        log(&format!("mount {src} -> {target} ({fstype}) failed errno={}", errno()));
        false
    } else {
        true
    }
}

fn write_file(path: &str, contents: &str) {
    if let Some(parent) = std::path::Path::new(path).parent() {
        let _ = fs::create_dir_all(parent);
    }
    match fs::write(path, contents) {
        Ok(()) => {}
        Err(e) => log(&format!("write {path} failed: {e}")),
    }
}

fn chown(path: &str, uid: u32, gid: u32) {
    unsafe { libc::chown(cstr(path).as_ptr(), uid, gid) };
}

fn chmod(path: &str, mode: u32) {
    unsafe { libc::chmod(cstr(path).as_ptr(), mode) };
}

/// Best-effort finit_module for an uncompressed .ko under /lib/modules/<rel>/.
/// Built-in drivers (the EmberKen norm) make this a no-op.
fn try_load_module(name: &str) {
    let rel = fs::read_to_string("/proc/sys/kernel/osrelease")
        .unwrap_or_default()
        .trim()
        .to_string();
    let root = format!("/lib/modules/{rel}");
    let want = format!("{}.ko", name.replace('-', "_"));
    fn find(dir: &std::path::Path, want: &str, depth: u32) -> Option<std::path::PathBuf> {
        if depth == 0 {
            return None;
        }
        for e in fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Some(hit) = find(&p, want, depth - 1) {
                    return Some(hit);
                }
            } else if p.file_name().map(|n| n == want).unwrap_or(false) {
                return Some(p);
            }
        }
        None
    }
    if let Some(path) = find(std::path::Path::new(&root), &want, 6) {
        if let Ok(f) = fs::File::open(&path) {
            use std::os::unix::io::AsRawFd;
            let r = unsafe { libc::syscall(libc::SYS_finit_module, f.as_raw_fd(), cstr("").as_ptr(), 0) };
            log(&format!("finit_module {} -> {r} errno={}", path.display(), errno()));
        }
    }
}

fn do_mounts() {
    // Root may come up read-only; try to make it writable.
    mount_fs("", "/", "", libc::MS_REMOUNT, "");
    mount_fs("proc", "/proc", "proc", libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, "");
    mount_fs("sysfs", "/sys", "sysfs", libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, "");
    if !mount_fs("devtmpfs", "/dev", "devtmpfs", libc::MS_NOSUID, "mode=755") {
        mount_fs("tmpfs", "/dev", "tmpfs", libc::MS_NOSUID, "mode=755");
        for (path, major, minor) in
            [("/dev/console", 5, 1), ("/dev/null", 1, 3), ("/dev/tty", 5, 0), ("/dev/ttyAMA0", 4, 64)]
        {
            unsafe {
                libc::mknod(cstr(path).as_ptr(), libc::S_IFCHR | 0o600, libc::makedev(major, minor))
            };
        }
    }
    let _ = fs::create_dir_all("/dev/pts");
    mount_fs("devpts", "/dev/pts", "devpts", libc::MS_NOSUID | libc::MS_NOEXEC, "gid=5,mode=620,ptmxmode=666");
    let _ = fs::create_dir_all("/dev/shm");
    mount_fs("tmpfs", "/dev/shm", "tmpfs", libc::MS_NOSUID | libc::MS_NODEV, "mode=1777");
    mount_fs("tmpfs", "/run", "tmpfs", libc::MS_NOSUID | libc::MS_NODEV, "mode=755");
    mount_fs("tmpfs", "/tmp", "tmpfs", libc::MS_NOSUID | libc::MS_NODEV, "mode=1777");
    let _ = fs::create_dir_all("/sys/fs/cgroup");
    mount_fs("cgroup2", "/sys/fs/cgroup", "cgroup2", libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC, "");
    // /dev/ptmx symlink for devpts, fd symlinks apps expect.
    let _ = std::os::unix::fs::symlink("/dev/pts/ptmx", "/dev/ptmx");
    let _ = std::os::unix::fs::symlink("/proc/self/fd", "/dev/fd");
    for p in ["/dev/ttyAMA0", "/dev/dri/card0", "/dev/dri/card1", "/dev/fb0"] { chmod(p, 0o666); }
    if let Ok(rd) = fs::read_dir("/dev/input") { for e in rd.flatten() { chmod(&e.path().to_string_lossy(), 0o666); } }
}

fn setup_identity_files() {
    let name = "flaircon-os";
    unsafe { libc::sethostname(cstr(name).as_ptr(), name.len()) };
    write_file("/etc/hostname", "flaircon-os\n");
    write_file("/proc/sys/vm/swappiness", "10");
    write_file("/proc/sys/vm/vfs_cache_pressure", "100");
    // Make sure uid/gid 1000 resolve even if the image shipped no passwd.
    let passwd = fs::read_to_string("/etc/passwd").unwrap_or_default();
    if !passwd.lines().any(|l| l.starts_with("flaircon:")) {
        let mut f = fs::OpenOptions::new().create(true).append(true).open("/etc/passwd");
        if let Ok(f) = &mut f {
            let _ = writeln!(f, "flaircon:x:{UID}:{GID}:FlairCon:/home/flaircon:/bin/sh");
        }
    }
    let group = fs::read_to_string("/etc/group").unwrap_or_default();
    if !group.lines().any(|l| l.starts_with("flaircon:")) {
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open("/etc/group") {
            let _ = writeln!(f, "flaircon:x:{GID}:");
        }
    }
    for dir in ["/home/flaircon", "/var/lib/flaircon/airp", "/run/user/1000"] {
        let _ = fs::create_dir_all(dir);
        chown(dir, UID, GID);
    }
    chmod("/run/user/1000", 0o700);
}

fn setup_memory() -> pure::MemoryBudget {
    let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let total = parse_memtotal(&meminfo).unwrap_or(1024 * pure::MIB);
    let b = split_memory(total);
    // Enable the memory controller for children, then create the groups.
    write_file("/sys/fs/cgroup/cgroup.subtree_control", "+memory");
    for (group, limit) in [
        ("flaircon-system", b.system),
        ("flaircon-game", b.game),
        ("flaircon-background", b.background),
    ] {
        let dir = format!("/sys/fs/cgroup/{group}");
        let _ = fs::create_dir_all(&dir);
        write_file(&format!("{dir}/memory.max"), &limit.to_string());
        // Prefer reclaiming this group before OOM-killing the game.
        write_file(&format!("{dir}/memory.swap.max"), "max");
    }
    // Init itself belongs to the system budget.
    write_file("/sys/fs/cgroup/flaircon-system/cgroup.procs", &std::process::id().to_string());
    write_file(
        "/etc/flaircon/memory-budget",
        &format!(
            "total_bytes={}\nsystem_bytes={}\ngame_bytes={}\nbackground_bytes={}\nram_tier={}\n",
            b.total, b.system, b.game, b.background, b.tier
        ),
    );
    write_file("/etc/flaircon/ram-tier", &format!("{}\n", b.tier));
    log(&format!(
        "memory total={}MiB tier={} system={}MiB game={}MiB background={}MiB",
        b.total / pure::MIB,
        b.tier,
        b.system / pure::MIB,
        b.game / pure::MIB,
        b.background / pure::MIB
    ));
    b
}

fn setup_zram(total: u64) {
    if !std::path::Path::new("/sys/block/zram0").exists() {
        try_load_module("zram");
    }
    if !std::path::Path::new("/sys/block/zram0").exists() {
        log("zram: /sys/block/zram0 absent (not built-in, no module); no swap");
        return;
    }
    // Algorithm choice is best-effort; kernel default is fine.
    for algo in ["lz4", "zstd"] {
        if fs::write("/sys/block/zram0/comp_algorithm", algo).is_ok() {
            break;
        }
    }
    let size = zram_disksize(total);
    if let Err(e) = fs::write("/sys/block/zram0/disksize", size.to_string()) {
        log(&format!("zram: disksize write failed: {e}"));
        return;
    }
    // Own mkswap: write the v1 swap header page, then swapon(2).
    let mut uuid = [0u8; 16];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut uuid);
    }
    let page_size = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
    let header = match swap_header_page(page_size.max(4096), size, uuid) {
        Some(h) => h,
        None => {
            log("zram: swap header build failed");
            return;
        }
    };
    let ok = fs::OpenOptions::new()
        .write(true)
        .open("/dev/zram0")
        .and_then(|mut f| f.write_all(&header).and_then(|_| f.sync_all()))
        .is_ok();
    if !ok {
        log("zram: writing swap header to /dev/zram0 failed");
        return;
    }
    // SWAP_FLAG_PREFER (0x8000) | priority 100.
    let r = unsafe { libc::swapon(cstr("/dev/zram0").as_ptr(), 0x8000 | 100) };
    if r == 0 {
        log(&format!("zram: {}MiB swap on /dev/zram0 (Rust mkswap+swapon)", size / pure::MIB));
        return;
    }
    log(&format!("zram: swapon failed errno={}; trying busybox fallback", errno()));
    for argv in [["mkswap", "/dev/zram0"], ["swapon", "/dev/zram0"]] {
        let prog = if std::path::Path::new("/bin/busybox").exists() { "/bin/busybox" } else { argv[0] };
        let mut cmd = std::process::Command::new(prog);
        if prog == "/bin/busybox" {
            cmd.arg(argv[0]);
        }
        let _ = cmd.arg(argv[1]).status();
    }
}

fn setup_bootloader_state() {
    let mut unlocked: Option<String> = None;
    if let Ok(block) = fs::read("/boot/grub/grubenv") {
        unlocked = grubenv_get(&block, "unlocked");
    }
    if unlocked.is_none() {
        // /boot may not be mounted yet: probe partitions (not the root
        // device) read-only looking for grub/grubenv.
        let mounts = fs::read_to_string("/proc/mounts").unwrap_or_default();
        let root_dev = mounts
            .lines()
            .find(|l| l.split_whitespace().nth(1) == Some("/"))
            .and_then(|l| l.split_whitespace().next())
            .unwrap_or("")
            .to_string();
        let _ = fs::create_dir_all("/run/flaircon-bootprobe");
        if let Ok(entries) = fs::read_dir("/dev") {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let is_part = (name.starts_with("vd") || name.starts_with("sd"))
                    && name.chars().last().map(|c| c.is_ascii_digit()).unwrap_or(false)
                    || name.contains("mmcblk") && name.contains('p')
                    || name.contains("nvme") && name.contains('p');
                let dev = format!("/dev/{name}");
                if !is_part || dev == root_dev {
                    continue;
                }
                for fstype in ["ext4", "vfat"] {
                    if mount_fs(&dev, "/run/flaircon-bootprobe", fstype, libc::MS_RDONLY, "") {
                        if let Ok(block) = fs::read("/run/flaircon-bootprobe/grub/grubenv") {
                            unlocked = grubenv_get(&block, "unlocked");
                        }
                        unsafe { libc::umount(cstr("/run/flaircon-bootprobe").as_ptr()) };
                        break;
                    }
                }
                if unlocked.is_some() {
                    break;
                }
            }
        }
    }
    let state = match unlocked.as_deref() {
        Some("1") | Some("true") | Some("yes") => "unlocked=true",
        Some(_) => "unlocked=false",
        None => "unlocked=unknown",
    };
    write_file("/etc/flaircon/bootloader-state", &format!("{state}\n"));
    log(&format!("bootloader-state: {state} (from grubenv)"));
}

// ---------------- networking (ioctls + DHCP thread) ----------------

#[repr(C)]
struct IfReq {
    name: [u8; 16],
    data: [u8; 24],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SockAddr {
    family: u16,
    data: [u8; 14],
}

#[repr(C)]
struct RtEntry {
    pad1: libc::c_ulong,
    dst: SockAddr,
    gateway: SockAddr,
    genmask: SockAddr,
    flags: i16,
    pad2: i16,
    pad3: libc::c_ulong,
    pad4: *mut libc::c_void,
    metric: i16,
    dev: *mut libc::c_char,
    mtu: libc::c_ulong,
    window: libc::c_ulong,
    irtt: u16,
}

fn sockaddr_in(ip: Ipv4Addr) -> SockAddr {
    let mut sa = SockAddr { family: libc::AF_INET as u16, data: [0; 14] };
    sa.data[2..6].copy_from_slice(&ip.octets()); // port(2) then addr
    sa
}

fn ifreq_for(iface: &str) -> IfReq {
    let mut req = IfReq { name: [0; 16], data: [0; 24] };
    let n = iface.len().min(15);
    req.name[..n].copy_from_slice(&iface.as_bytes()[..n]);
    req
}

fn inet_socket() -> i32 {
    unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) }
}

fn link_up(iface: &str) -> bool {
    let fd = inet_socket();
    if fd < 0 {
        return false;
    }
    let mut req = ifreq_for(iface);
    let ok = unsafe {
        libc::ioctl(fd, libc::SIOCGIFFLAGS as _, &mut req) == 0 && {
            let flags = i16::from_ne_bytes([req.data[0], req.data[1]]) | 0x1; // IFF_UP
            req.data[0..2].copy_from_slice(&flags.to_ne_bytes());
            libc::ioctl(fd, libc::SIOCSIFFLAGS as _, &req) == 0
        }
    };
    unsafe { libc::close(fd) };
    ok
}

fn configure_ipv4(iface: &str, ip: Ipv4Addr, mask: Ipv4Addr, router: Option<Ipv4Addr>) -> bool {
    let fd = inet_socket();
    if fd < 0 {
        return false;
    }
    let mut ok = true;
    for (request, addr) in [(libc::SIOCSIFADDR, ip), (libc::SIOCSIFNETMASK, mask)] {
        let mut req = ifreq_for(iface);
        let sa = sockaddr_in(addr);
        req.data[..16].copy_from_slice(unsafe {
            std::slice::from_raw_parts(&sa as *const SockAddr as *const u8, 16)
        });
        if unsafe { libc::ioctl(fd, request as _, &req) } != 0 {
            log(&format!("net: ioctl {request:#x} on {iface} failed errno={}", errno()));
            ok = false;
        }
    }
    if let Some(gw) = router {
        let mut rt = RtEntry {
            pad1: 0,
            dst: sockaddr_in(Ipv4Addr::UNSPECIFIED),
            gateway: sockaddr_in(gw),
            genmask: sockaddr_in(Ipv4Addr::UNSPECIFIED),
            flags: 0x1 | 0x2, // RTF_UP | RTF_GATEWAY
            pad2: 0,
            pad3: 0,
            pad4: std::ptr::null_mut(),
            metric: 100,
            dev: std::ptr::null_mut(),
            mtu: 0,
            window: 0,
            irtt: 0,
        };
        unsafe { libc::ioctl(fd, libc::SIOCDELRT as _, &rt) }; // clear stale default, ignore error
        if unsafe { libc::ioctl(fd, libc::SIOCADDRT as _, &mut rt) } != 0 {
            log(&format!("net: default route via {gw} failed errno={}", errno()));
            ok = false;
        }
    }
    unsafe { libc::close(fd) };
    ok
}

fn find_interface() -> Option<(String, [u8; 6])> {
    let mut candidates: Vec<String> = fs::read_dir("/sys/class/net")
        .ok()?
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n != "lo")
        .collect();
    candidates.sort_by_key(|n| if n == "eth0" { 0 } else if n.starts_with("eth") || n.starts_with("en") { 1 } else { 2 });
    for name in candidates {
        if let Ok(mac_str) = fs::read_to_string(format!("/sys/class/net/{name}/address")) {
            let parts: Vec<u8> = mac_str
                .trim()
                .split(':')
                .filter_map(|h| u8::from_str_radix(h, 16).ok())
                .collect();
            if parts.len() == 6 {
                return Some((name, parts.try_into().unwrap()));
            }
        }
    }
    None
}

#[repr(C)]
struct SockAddrLl {
    family: u16,
    protocol: u16, // network byte order
    ifindex: i32,
    hatype: u16,
    pkttype: u8,
    halen: u8,
    addr: [u8; 8],
}

/// One DHCP DISCOVER->OFFER->REQUEST->ACK exchange over AF_PACKET.
fn dhcp_acquire(iface: &str, mac: [u8; 6]) -> Option<dhcp::DhcpReply> {
    let ifindex = unsafe { libc::if_nametoindex(cstr(iface).as_ptr()) } as i32;
    if ifindex == 0 {
        return None;
    }
    let fd = unsafe {
        libc::socket(libc::AF_PACKET, libc::SOCK_RAW, (0x0800u16).to_be() as i32)
    };
    if fd < 0 {
        log(&format!("dhcp: AF_PACKET socket failed errno={}", errno()));
        return None;
    }
    let ll = SockAddrLl {
        family: libc::AF_PACKET as u16,
        protocol: 0x0800u16.to_be(),
        ifindex,
        hatype: 0,
        pkttype: 0,
        halen: 6,
        addr: [0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0],
    };
    let tv = libc::timeval { tv_sec: 0, tv_usec: 500_000 };
    unsafe {
        libc::setsockopt(fd, libc::SOL_SOCKET, libc::SO_RCVTIMEO, &tv as *const _ as *const libc::c_void, std::mem::size_of::<libc::timeval>() as u32);
        libc::bind(fd, &ll as *const SockAddrLl as *const libc::sockaddr, std::mem::size_of::<SockAddrLl>() as u32);
    }
    let mut xid_bytes = [0u8; 4];
    if let Ok(mut f) = fs::File::open("/dev/urandom") {
        let _ = f.read_exact(&mut xid_bytes);
    }
    let xid = u32::from_ne_bytes(xid_bytes) ^ (std::process::id() << 16);

    let send = |payload: &[u8]| {
        let frame = dhcp::build_frame(mac, payload);
        unsafe {
            libc::sendto(
                fd,
                frame.as_ptr() as *const libc::c_void,
                frame.len(),
                0,
                &ll as *const SockAddrLl as *const libc::sockaddr,
                std::mem::size_of::<SockAddrLl>() as u32,
            )
        }
    };
    // Wait up to `secs` for a reply of one of `want` types with our xid.
    let wait_reply = |want: &[u8], secs: u32| -> Option<dhcp::DhcpReply> {
        let mut buf = vec![0u8; 2048];
        for _ in 0..(secs * 2) {
            let n = unsafe {
                libc::recv(fd, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0)
            };
            if n <= 0 {
                continue;
            }
            if let Some(payload) = dhcp::parse_frame(&buf[..n as usize]) {
                if let Some(reply) = dhcp::parse_reply(payload) {
                    if reply.xid == xid && want.contains(&reply.msg_type) {
                        return Some(reply);
                    }
                }
            }
        }
        None
    };

    let mut result = None;
    for attempt in 0..4 {
        send(&dhcp::build_discover(xid, mac));
        let offer = match wait_reply(&[dhcp::MSG_OFFER], 4) {
            Some(o) => o,
            None => {
                log(&format!("dhcp: no offer on {iface} (try {})", attempt + 1));
                continue;
            }
        };
        let server = offer.server_id.unwrap_or(Ipv4Addr::UNSPECIFIED);
        send(&dhcp::build_request(xid, mac, offer.yiaddr, server));
        match wait_reply(&[dhcp::MSG_ACK, dhcp::MSG_NAK], 4) {
            Some(ack) if ack.msg_type == dhcp::MSG_ACK => {
                // ACK may omit options the OFFER had; merge.
                let mut lease = ack;
                lease.netmask = lease.netmask.or(offer.netmask);
                lease.router = lease.router.or(offer.router);
                if lease.dns.is_empty() {
                    lease.dns = offer.dns;
                }
                result = Some(lease);
                break;
            }
            Some(_) => log("dhcp: NAK, retrying"),
            None => log("dhcp: no ACK, retrying"),
        }
    }
    unsafe { libc::close(fd) };
    result
}

fn dhcp_thread() {
    link_up("lo");
    let mut failed_cycles = 0u32;
    loop {
        let (iface, mac) = match find_interface() {
            Some(v) => v,
            None => {
                try_load_module("virtio_net");
                log("dhcp: no network interface yet, retrying in 10s");
                std::thread::sleep(Duration::from_secs(10));
                continue;
            }
        };
        link_up(&iface);
        // Wait briefly for carrier (virtio-net is usually instant).
        for _ in 0..20 {
            if fs::read_to_string(format!("/sys/class/net/{iface}/carrier"))
                .map(|s| s.trim() == "1")
                .unwrap_or(false)
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        match dhcp_acquire(&iface, mac) {
            Some(lease) => {
                failed_cycles = 0;
                let mask = lease.netmask.unwrap_or(Ipv4Addr::new(255, 255, 255, 0));
                if configure_ipv4(&iface, lease.yiaddr, mask, lease.router) {
                    log(&format!(
                        "dhcp: {iface} {}/{} gw={:?} dns={:?} lease={}s",
                        lease.yiaddr, mask, lease.router, lease.dns, lease.lease_secs
                    ));
                }
                if !lease.dns.is_empty() {
                    let resolv: String =
                        lease.dns.iter().map(|d| format!("nameserver {d}\n")).collect();
                    write_file("/etc/resolv.conf", &resolv);
                }
                let renew = (lease.lease_secs / 2).clamp(60, 4 * 3600);
                std::thread::sleep(Duration::from_secs(renew as u64));
            }
            None => {
                failed_cycles += 1;
                // Documented fallback: busybox udhcpc, only after the Rust
                // client has genuinely failed several cycles. Needs its
                // default.script in the image to actually configure iface.
                if failed_cycles >= 3 && std::path::Path::new("/bin/busybox").exists() {
                    log("dhcp: Rust client failing; trying busybox udhcpc fallback");
                    let _ = std::process::Command::new("/bin/busybox")
                        .args(["udhcpc", "-i", &iface, "-n", "-q", "-t", "5", "-T", "3"])
                        .status();
                    failed_cycles = 0;
                }
                std::thread::sleep(Duration::from_secs(15));
            }
        }
    }
}

// ---------------- shell supervision ----------------

fn spawn_shell() -> i32 {
    let mut pipefd = [0i32; 2];
    if unsafe { libc::pipe(pipefd.as_mut_ptr()) } != 0 {
        log(&format!("pipe failed errno={}", errno()));
        return -1;
    }
    let pid = unsafe { libc::fork() };
    if pid < 0 {
        log(&format!("fork failed errno={}", errno()));
        unsafe { libc::close(pipefd[0]); libc::close(pipefd[1]) };
        return -1;
    }
    if pid == 0 {
        // Child: session, console stdin, pipe stdout/stderr, drop to 1000.
        unsafe {
            libc::setsid();
            let console = libc::open(cstr("/dev/console").as_ptr(), libc::O_RDWR);
            if console >= 0 {
                libc::dup2(console, 0);
            }
            libc::dup2(pipefd[1], 1);
            libc::dup2(pipefd[1], 2);
            libc::close(pipefd[0]);
            libc::close(pipefd[1]);
            if console > 2 {
                libc::close(console);
            }
        }
        // Join the game memory cgroup while still root.
        let _ = fs::write(
            "/sys/fs/cgroup/flaircon-game/cgroup.procs",
            std::process::id().to_string(),
        );
        unsafe {
            let groups: [u32; 4] = [GID, 44, 105, 29]; libc::setgroups(4, groups.as_ptr());
            libc::setgid(GID);
            libc::setuid(UID);
            libc::chdir(cstr("/home/flaircon").as_ptr());
            let env: Vec<CString> = [
                "HOME=/home/flaircon",
                "USER=flaircon",
                "LOGNAME=flaircon",
                "PATH=/usr/local/bin:/usr/bin:/bin",
                "XDG_RUNTIME_DIR=/run/user/1000",
                "FLAIRCON_AIRP_DIR=/var/lib/flaircon/airp",
                "FLAIRCON_ACCT=/var/lib/flaircon/acct.json",
                "TERM=linux",
            ]
            .iter()
            .map(|s| cstr(s))
            .collect();
            let mut envp: Vec<*const libc::c_char> = env.iter().map(|s| s.as_ptr()).collect();
            envp.push(std::ptr::null());
            let shell_c = cstr(SHELL_PATH);
            let argv = [shell_c.as_ptr(), std::ptr::null()];
            libc::execve(argv[0], argv.as_ptr(), envp.as_ptr());
            libc::_exit(127);
        }
    }
    unsafe { libc::close(pipefd[1]) };
    SHELL_PID.store(pid, Ordering::SeqCst);
    // Tee shell output to serial + log file.
    let read_fd = pipefd[0];
    std::thread::spawn(move || {
        let mut f = unsafe { fs::File::from_raw_fd(read_fd) };
        let mut buf = [0u8; 4096];
        loop {
            match f.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let _g = LOG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                    for path in ["/dev/ttyAMA0", "/tmp/flaircon-shell.log"] {
                        if let Ok(mut out) = fs::OpenOptions::new().append(true).open(path) {
                            let _ = out.write_all(&buf[..n]);
                        }
                    }
                }
            }
        }
    });
    pid
}

/// Reap any zombies; returns true if `shell_pid` was among them.
fn reap(shell_pid: i32) -> bool {
    let mut shell_dead = false;
    loop {
        let mut status = 0i32;
        let pid = unsafe { libc::waitpid(-1, &mut status, libc::WNOHANG) };
        if pid <= 0 {
            break;
        }
        if pid == shell_pid {
            shell_dead = true;
            SHELL_PID.store(0, Ordering::SeqCst);
            log(&format!("shell pid={pid} exited status={status:#x}"));
        } else {
            log(&format!("reaped orphan pid={pid} status={status:#x}"));
        }
    }
    shell_dead
}

fn supervise_shell() -> ! {
    let mut spawns = 0u64;
    loop {
        spawns += 1;
        log(&format!("starting {SHELL_PATH} as uid {UID} (spawn #{spawns})"));
        let pid = spawn_shell();
        if pid > 0 {
            while !reap(pid) {
                std::thread::sleep(Duration::from_millis(200));
            }
        }
        // 5s respawn delay, still reaping orphans meanwhile.
        log("shell down; respawn in 5s");
        for _ in 0..25 {
            reap(-1);
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

fn signal_thread() {
    std::thread::spawn(|| {
        let mut set: libc::sigset_t = unsafe { std::mem::zeroed() };
        unsafe {
            libc::sigemptyset(&mut set);
            for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGPWR] {
                libc::sigaddset(&mut set, sig);
            }
        }
        loop {
            let mut sig = 0i32;
            if unsafe { libc::sigwait(&set, &mut sig) } != 0 {
                continue;
            }
            let (what, cmd) = match sig {
                libc::SIGINT => ("reboot", libc::LINUX_REBOOT_CMD_RESTART),
                _ => ("poweroff", libc::LINUX_REBOOT_CMD_POWER_OFF),
            };
            log(&format!("signal {sig}: {what}"));
            let shell = SHELL_PID.load(Ordering::SeqCst);
            if shell > 0 {
                unsafe { libc::kill(shell, libc::SIGTERM) };
                std::thread::sleep(Duration::from_secs(2));
                unsafe { libc::kill(shell, libc::SIGKILL) };
            }
            unsafe {
                libc::sync();
                libc::reboot(cmd);
            }
            log(&format!("reboot syscall failed errno={}", errno()));
        }
    });
}

fn recovery_shell() -> ! {
    log("flaircon.recovery=1: exec recovery shell on console");
    for (prog, arg) in [("/bin/sh", None), ("/bin/busybox", Some("sh")), ("/usr/bin/sh", None)] {
        if std::path::Path::new(prog).exists() {
            unsafe {
                let console = libc::open(cstr("/dev/console").as_ptr(), libc::O_RDWR);
                if console >= 0 {
                    libc::dup2(console, 0);
                    libc::dup2(console, 1);
                    libc::dup2(console, 2);
                }
                let env = [cstr("PATH=/usr/local/bin:/usr/bin:/bin:/sbin"), cstr("HOME=/root"), cstr("TERM=linux")];
                let mut envp: Vec<*const libc::c_char> = env.iter().map(|s| s.as_ptr()).collect();
                envp.push(std::ptr::null());
                let argv: Vec<CString> = match arg {
                    Some(a) => vec![cstr(prog), cstr(a)],
                    None => vec![cstr(prog)],
                };
                let mut argvp: Vec<*const libc::c_char> = argv.iter().map(|s| s.as_ptr()).collect();
                argvp.push(std::ptr::null());
                libc::execve(argvp[0], argvp.as_ptr(), envp.as_ptr());
            }
            log(&format!("exec {prog} failed errno={}", errno()));
        }
    }
    log("no recovery shell found (/bin/sh, /bin/busybox); falling through to shell supervision");
    supervise_shell()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("flaircon-init {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--check") {
        // Host-safe: show the budget this machine would get, touch nothing.
        let meminfo = fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let total = parse_memtotal(&meminfo).unwrap_or(0);
        let b = split_memory(total);
        println!(
            "total={}MiB tier={} system={}MiB game={}MiB background={}MiB zram={}MiB",
            b.total / pure::MIB, b.tier, b.system / pure::MIB, b.game / pure::MIB,
            b.background / pure::MIB, zram_disksize(total) / pure::MIB
        );
        return;
    }
    if std::process::id() != 1 {
        eprintln!("flaircon-init: refusing to run as non-PID1 (use --check / --version)");
        std::process::exit(1);
    }
    // Block termination signals everywhere; signal_thread sigwait()s them.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for sig in [libc::SIGTERM, libc::SIGINT, libc::SIGPWR] {
            libc::sigaddset(&mut set, sig);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        // Ignore SIGPIPE so log writes to a dead serial port can't kill PID 1.
        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }
    log("FlairCon init starting");
    do_mounts();
    setup_identity_files();
    let budget = setup_memory();
    setup_zram(budget.total);
    setup_bootloader_state();
    signal_thread();
    let cmdline = fs::read_to_string("/proc/cmdline").unwrap_or_default();
    if cmdline_has(&cmdline, "flaircon.recovery=1") {
        recovery_shell();
    }
    std::thread::spawn(dhcp_thread);
    supervise_shell()
}
