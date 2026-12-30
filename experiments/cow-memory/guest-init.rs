//! Tiny Linux guest used only to prove QEMU state restore and COW isolation.
use std::ffi::CString;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::fd::AsRawFd;
use std::os::raw::{c_char, c_int, c_long, c_ulong, c_void};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::atomic::{AtomicI32, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// Test file that a prepared-guest builder creates on the root filesystem.
pub(crate) const DISK_PROBE_FILE: &str = "/var/lib/densevm/disk-probe.bin";
/// Empty file that only `build_initramfs` in src/probe.rs creates. It states
/// that the whole of /dev/vda is a scratch disk holding no filesystem.
pub(crate) const RAW_DISK_MARKER: &str = "/densevm-raw-disk";
pub(crate) const RAW_DISK: &str = "/dev/vda";

static TIMER_PROBE_FD: AtomicI32 = AtomicI32::new(-1);
static TIMER_PROBE_EXPIRATIONS: AtomicU64 = AtomicU64::new(0);
static RTC_DIAGNOSTIC_STATE: AtomicI32 = AtomicI32::new(0);
static RTC_DIAGNOSTIC_EVENTS: AtomicU64 = AtomicU64::new(u64::MAX);
static RTC_DIAGNOSTIC_FLAGS: AtomicI32 = AtomicI32::new(-1);
static RTC_DIAGNOSTIC_ALARM_SECONDS: AtomicI32 = AtomicI32::new(-1);

#[repr(C)]
struct KernelTimeSpec {
    seconds: c_long,
    nanoseconds: c_long,
}

#[repr(C)]
struct KernelItimerSpec {
    interval: KernelTimeSpec,
    value: KernelTimeSpec,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RtcTime {
    second: c_int,
    minute: c_int,
    hour: c_int,
    month_day: c_int,
    month: c_int,
    year: c_int,
    week_day: c_int,
    year_day: c_int,
    is_dst: c_int,
}

unsafe extern "C" {
    fn mount(
        source: *const c_char,
        target: *const c_char,
        kind: *const c_char,
        flags: c_ulong,
        data: *const c_void,
    ) -> c_int;
    fn syscall(number: c_long, ...) -> c_long;
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn sethostname(name: *const c_char, len: usize) -> c_int;
    fn socket(domain: c_int, socket_type: c_int, protocol: c_int) -> c_int;
    fn bind(fd: c_int, address: *const c_void, address_len: u32) -> c_int;
    fn poll(fds: *mut PollFd, count: usize, timeout_ms: c_int) -> c_int;
    fn recv(fd: c_int, buffer: *mut c_void, length: usize, flags: c_int) -> isize;
    fn close(fd: c_int) -> c_int;
    fn if_nametoindex(name: *const c_char) -> u32;
    fn mmap(
        address: *mut c_void,
        length: usize,
        protection: c_int,
        flags: c_int,
        fd: c_int,
        offset: i64,
    ) -> *mut c_void;
    fn munmap(address: *mut c_void, length: usize) -> c_int;
}

#[repr(C)]
struct SockAddrLl {
    family: u16,
    protocol: u16,
    interface_index: i32,
    hardware_type: u16,
    packet_type: u8,
    address_length: u8,
    address: [u8; 8],
}

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

fn load_module(name: &str) {
    let file = File::open(format!("/modules/{name}.ko.zst")).expect("open guest network module");
    let params = CString::new("").unwrap();
    let code = unsafe { syscall(313, file.as_raw_fd(), params.as_ptr(), 4 as c_int) };
    assert_eq!(code, 0, "load {name}: {}", std::io::Error::last_os_error());
}

pub fn user_gs_base() -> std::io::Result<u64> {
    let mut base = 0u64;
    let result = unsafe { syscall(158, 0x1004 as c_int, &mut base as *mut u64) };
    if result < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(base)
    }
}

pub fn set_user_gs_base(base: u64) -> std::io::Result<()> {
    let result = unsafe { syscall(158, 0x1001 as c_int, base) };
    if result < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn set_guest_lapic_tpr_msr(cpu_index: u8, value: u8) -> std::io::Result<()> {
    if cpu_index > 3 {
        return Err(std::io::Error::other(format!(
            "unsupported LAPIC CPU index {cpu_index}"
        )));
    }
    let mut msr = OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!("/dev/cpu/{cpu_index}/msr"))?;
    msr.seek(SeekFrom::Start(0x808))?;
    msr.write_all(&u64::from(value).to_ne_bytes())?;
    msr.seek(SeekFrom::Start(0x808))?;
    let mut bytes = [0u8; 8];
    msr.read_exact(&mut bytes)?;
    let observed = u64::from_ne_bytes(bytes) as u8;
    if observed != value {
        return Err(std::io::Error::other(format!(
            "x2APIC TPR MSR readback was {observed:#04x}, expected {value:#04x}"
        )));
    }
    Ok(())
}

fn read_guest_tsc_aux_msr(cpu_index: u8) -> std::io::Result<u32> {
    if cpu_index > 3 {
        return Err(std::io::Error::other(format!(
            "unsupported CPU index {cpu_index}"
        )));
    }
    let mut msr = OpenOptions::new()
        .read(true)
        .open(format!("/dev/cpu/{cpu_index}/msr"))?;
    msr.seek(SeekFrom::Start(0xc000_0103))?;
    let mut bytes = [0u8; 8];
    msr.read_exact(&mut bytes)?;
    Ok(u64::from_ne_bytes(bytes) as u32)
}

fn set_guest_tsc_aux_msr(cpu_index: u8, value: u32) -> std::io::Result<u32> {
    if cpu_index > 3 {
        return Err(std::io::Error::other(format!(
            "unsupported CPU index {cpu_index}"
        )));
    }
    let mut msr = OpenOptions::new()
        .read(true)
        .write(true)
        .open(format!("/dev/cpu/{cpu_index}/msr"))?;
    msr.seek(SeekFrom::Start(0xc000_0103))?;
    msr.write_all(&u64::from(value).to_ne_bytes())?;
    msr.seek(SeekFrom::Start(0xc000_0103))?;
    let mut bytes = [0u8; 8];
    msr.read_exact(&mut bytes)?;
    let observed = u64::from_ne_bytes(bytes) as u32;
    if observed != value {
        return Err(std::io::Error::other(format!(
            "IA32_TSC_AUX readback was {observed:#010x}, expected {value:#010x}"
        )));
    }
    Ok(observed)
}

fn set_guest_lapic_tpr_mmio(cpu_index: u8, value: u8) -> std::io::Result<()> {
    if cpu_index != 0 {
        return Err(std::io::Error::other(
            "xAPIC MMIO fallback is only valid for the current CPU (vCPU 0)",
        ));
    }
    const APIC_MMIO_BASE: i64 = 0xfee0_0000;
    const PAGE_SIZE: usize = 4096;
    const TPR_OFFSET: usize = 0x80;
    let device = OpenOptions::new().read(true).write(true).open("/dev/mem")?;
    let mapping = unsafe {
        mmap(
            std::ptr::null_mut(),
            PAGE_SIZE,
            0x1 | 0x2,
            0x01,
            device.as_raw_fd(),
            APIC_MMIO_BASE,
        )
    };
    if mapping as isize == -1 {
        return Err(std::io::Error::last_os_error());
    }
    let register = unsafe { mapping.cast::<u8>().add(TPR_OFFSET).cast::<u32>() };
    unsafe { std::ptr::write_volatile(register, u32::from(value)) };
    let observed = unsafe { std::ptr::read_volatile(register) as u8 };
    let unmap_result = unsafe { munmap(mapping, PAGE_SIZE) };
    if unmap_result != 0 {
        return Err(std::io::Error::last_os_error());
    }
    if observed != value {
        return Err(std::io::Error::other(format!(
            "LAPIC TPR readback was {observed:#04x}, expected {value:#04x}"
        )));
    }
    Ok(())
}

pub fn rtc_alarm_time_after(hour: i32, minute: i32, second: i32, delay: u32) -> (i32, i32, i32) {
    let seconds_since_midnight = hour * 3600 + minute * 60 + second + delay as i32;
    let seconds_since_midnight = seconds_since_midnight % (24 * 60 * 60);
    (
        seconds_since_midnight / 3600,
        (seconds_since_midnight / 60) % 60,
        seconds_since_midnight % 60,
    )
}

pub fn rtc_time_of_day(hour: i32, minute: i32, second: i32) -> String {
    format!("{hour:02}:{minute:02}:{second:02}")
}

pub fn rtc_alarm_driver_status(contents: &str) -> String {
    contents
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("alarm_IRQ") || line.starts_with("alrm_pending"))
        .collect::<Vec<_>>()
        .join("; ")
}

pub(crate) fn rtc_interrupt_count(contents: &str) -> Option<u64> {
    let line = contents.lines().find(|line| {
        line.split_whitespace()
            .any(|field| field == "rtc0" || field == "rtc")
    })?;
    let (_, counters) = line.split_once(':')?;
    let mut count = 0_u64;
    let mut found = false;
    for value in counters.split_whitespace() {
        let Ok(value) = value.parse::<u64>() else {
            break;
        };
        count = count.checked_add(value)?;
        found = true;
    }
    found.then_some(count)
}

fn rtc_interrupt_count_read() -> String {
    match fs::read_to_string("/proc/interrupts") {
        Ok(contents) => match rtc_interrupt_count(&contents) {
            Some(count) => format!("rtc_interrupt_count={count}"),
            None => "rtc_interrupt_count=UNKNOWN".to_owned(),
        },
        Err(_) => "rtc_interrupt_count=UNKNOWN".to_owned(),
    }
}

pub(crate) fn rtc_alarm_driver_flags(contents: &str) -> (Option<bool>, Option<bool>) {
    fn flag(contents: &str, name: &str) -> Option<bool> {
        let line = contents
            .lines()
            .find(|line| line.trim().starts_with(name))?;
        match line.split_once(':')?.1.trim() {
            "yes" => Some(true),
            "no" => Some(false),
            _ => None,
        }
    }
    (flag(contents, "alarm_IRQ"), flag(contents, "alrm_pending"))
}

fn mount_fs(source: &str, target: &str, kind: &str) {
    fs::create_dir_all(target).expect("create mount point");
    let source = CString::new(source).unwrap();
    let target = CString::new(target).unwrap();
    let kind = CString::new(kind).unwrap();
    let code = unsafe {
        mount(
            source.as_ptr(),
            target.as_ptr(),
            kind.as_ptr(),
            0,
            std::ptr::null(),
        )
    };
    assert_eq!(code, 0, "mount failed: {}", std::io::Error::last_os_error());
}

fn disk_byte() -> std::io::Result<u8> {
    let mut file = File::open(disk_path(Path::new("/"))?)?;
    let mut byte = [0u8; 1];
    file.read_exact(&mut byte)?;
    Ok(byte[0])
}

fn open_disk_for_write() -> std::io::Result<File> {
    let path = disk_path(Path::new("/"))?;
    let mut options = OpenOptions::new();
    options.write(true);
    if path == RAW_DISK {
        // O_EXCL without O_CREAT makes Linux refuse a mounted block device
        // with EBUSY, so a misplaced marker cannot expose a root filesystem.
        options.custom_flags(0o200);
    }
    options.open(path)
}

fn write_disk(value: u8) -> std::io::Result<()> {
    let mut file = open_disk_for_write()?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&[value; 4096])?;
    file.sync_all()
}

fn fill_disk(value: u8) -> std::io::Result<()> {
    let mut file = open_disk_for_write()?;
    let block = [value; 1024 * 1024];
    for _ in 0..64 {
        file.write_all(&block)?;
    }
    file.sync_all()
}

fn disk_bench(iterations: &str) -> std::io::Result<String> {
    let iterations: usize = iterations.parse().map_err(|_| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "invalid disk benchmark iteration count",
        )
    })?;
    if !(1..=64).contains(&iterations) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "disk benchmark iterations must be 1..64",
        ));
    }
    let path = disk_path(Path::new("/"))?;
    if path == RAW_DISK {
        return Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "disk benchmark requires a filesystem-backed guest",
        ));
    }
    let path = Path::new(path).with_file_name("disk-bench.bin");
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(true)
        .write(true)
        .open(path)?;
    let block = [0x5au8; 4096];
    let mut latencies = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let start = Instant::now();
        file.write_all(&block)?;
        file.sync_data()?;
        latencies.push(start.elapsed().as_micros());
    }
    latencies.sort_unstable();
    let mean_us = latencies.iter().sum::<u128>() / iterations as u128;
    let p50_us = latencies[iterations / 2];
    let p95_us = latencies[((iterations * 95).div_ceil(100))
        .saturating_sub(1)
        .min(iterations - 1)];
    Ok(format!(
        "DISK-BENCH iterations={iterations} block_bytes=4096 mean_us={mean_us} p50_us={p50_us} p95_us={p95_us}"
    ))
}

/// Select the disk test target from files the builders create under `root`.
/// The raw disk is never a default: a guest with neither file gets an error,
/// because /dev/vda may hold its mounted root filesystem.
pub(crate) fn disk_path(root: &Path) -> std::io::Result<&'static str> {
    let is_file = |path: &str| {
        fs::symlink_metadata(root.join(path.trim_start_matches('/')))
            .is_ok_and(|metadata| metadata.is_file())
    };
    if is_file(DISK_PROBE_FILE) {
        Ok(DISK_PROBE_FILE)
    } else if is_file(RAW_DISK_MARKER) {
        Ok(RAW_DISK)
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!(
                "no disk test target: neither {DISK_PROBE_FILE} nor {RAW_DISK_MARKER} exists; refusing to use {RAW_DISK}"
            ),
        ))
    }
}

fn services() -> std::io::Result<String> {
    let mut names = std::collections::HashSet::new();
    for entry in fs::read_dir("/proc")?.flatten() {
        if let Ok(name) = fs::read_to_string(entry.path().join("comm")) {
            names.insert(name.trim().to_owned());
        }
    }
    let init = fs::read_to_string("/proc/1/comm")?;
    let debian = Path::new("/etc/debian_version").exists();
    Ok(services_reply(debian, init.trim(), &names))
}

/// `names` holds `/proc/<pid>/comm` values, which Linux cuts to 15 bytes.
pub(crate) fn services_reply(
    debian: bool,
    init: &str,
    names: &std::collections::HashSet<String>,
) -> String {
    if debian {
        format!(
            "SERVICES systemd={} journald={} networkd={} getty={}",
            init == "systemd",
            names.contains("systemd-journal"),
            names.contains("systemd-network"),
            names.contains("agetty")
        )
    } else {
        format!(
            "SERVICES init={} syslogd={} crond={} getty={}",
            init == "init",
            names.contains("syslogd"),
            names.contains("crond"),
            names.contains("getty")
        )
    }
}

/// Program and leading arguments that run `name` in the guest at `root`: the
/// BusyBox applet when BusyBox is installed, otherwise a standalone program.
pub(crate) fn guest_tool_argv(root: &Path, name: &str) -> std::io::Result<Vec<String>> {
    if root.join("bin/busybox").exists() {
        return Ok(vec!["/bin/busybox".to_owned(), name.to_owned()]);
    }
    ["usr/sbin", "usr/bin", "sbin", "bin"]
        .iter()
        .map(|directory| format!("{directory}/{name}"))
        .find(|path| root.join(path).exists())
        .map(|path| vec![format!("/{path}")])
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("guest has neither /bin/busybox nor a standalone {name}"),
            )
        })
}

fn guest_tool(name: &str) -> std::io::Result<std::process::Command> {
    let argv = guest_tool_argv(Path::new("/"), name)?;
    let mut command = std::process::Command::new(&argv[0]);
    command.args(&argv[1..]);
    Ok(command)
}

fn range_ip(value: &str) -> std::io::Result<std::net::Ipv4Addr> {
    let ip: std::net::Ipv4Addr = value.parse().map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid IPv4 address")
    })?;
    let octets = ip.octets();
    if octets[..3] != [10, 77, 0] || !(10..=41).contains(&octets[3]) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "address outside bounded range subnet",
        ));
    }
    Ok(ip)
}

fn network_set(value: &str) -> std::io::Result<String> {
    let ip = range_ip(value)?;
    for args in [
        vec![
            "addr".to_owned(),
            "add".to_owned(),
            format!("{ip}/24"),
            "dev".to_owned(),
            "eth0".to_owned(),
        ],
        vec![
            "link".to_owned(),
            "set".to_owned(),
            "eth0".to_owned(),
            "up".to_owned(),
        ],
    ] {
        let output = guest_tool("ip")?.args(args).output()?;
        if !output.status.success() {
            return Err(std::io::Error::other(
                String::from_utf8_lossy(&output.stderr).to_string(),
            ));
        }
    }
    let socket = std::net::UdpSocket::bind((ip, 7777))?;
    let identity = fs::read_to_string("/etc/machine-id")?
        .trim()
        .as_bytes()
        .to_vec();
    thread::spawn(move || {
        let mut data = [0u8; 256];
        while let Ok((_, peer)) = socket.recv_from(&mut data) {
            let _ = socket.send_to(&identity, peer);
        }
    });
    Ok(format!("NETWORK {ip}"))
}

fn udp_probe(value: &str) -> std::io::Result<String> {
    let ip = range_ip(value)?;
    let socket = std::net::UdpSocket::bind("0.0.0.0:0")?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    socket.send_to(b"densevm", (ip, 7777))?;
    let mut data = [0u8; 256];
    let (count, peer) = socket.recv_from(&mut data)?;
    if peer.ip() != std::net::IpAddr::V4(ip) {
        return Err(std::io::Error::other("unexpected UDP responder"));
    }
    Ok(format!("UDP {}", String::from_utf8_lossy(&data[..count])))
}

fn udp_bench(value: &str, packet_count: &str) -> std::io::Result<String> {
    const PACKET_BYTES: usize = 1024;
    let ip = range_ip(value)?;
    let packets: usize = packet_count.parse().map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid packet count")
    })?;
    if !(1..=128).contains(&packets) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "packet count must be 1..128",
        ));
    }
    let socket = std::net::UdpSocket::bind("0.0.0.0:0")?;
    socket.set_read_timeout(Some(Duration::from_secs(3)))?;
    let mut payload = [b'd'; PACKET_BYTES];
    let start = Instant::now();
    for sequence in 0..packets {
        payload[..4].copy_from_slice(&(sequence as u32).to_le_bytes());
        socket.send_to(&payload, (ip, 7777))?;
    }
    let mut received = 0usize;
    let mut response = [0u8; 256];
    let mut remote_identity = None;
    while received < packets {
        let (length, peer) = match socket.recv_from(&mut response) {
            Ok(reply) => reply,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                break;
            }
            Err(error) => return Err(error),
        };
        let value = String::from_utf8_lossy(&response[..length]).to_string();
        if peer.ip() != std::net::IpAddr::V4(ip)
            || value.len() != 32
            || !value.bytes().all(|byte| byte.is_ascii_hexdigit())
            || remote_identity
                .as_ref()
                .is_some_and(|expected| expected != &value)
        {
            return Err(std::io::Error::other("unexpected UDP benchmark responder"));
        }
        remote_identity = Some(value);
        received += 1;
    }
    let elapsed_us = start.elapsed().as_micros().max(1);
    let offered_bytes = packets * PACKET_BYTES;
    let delivered_bytes = received * PACKET_BYTES;
    let packets_per_second = received as f64 * 1_000_000.0 / elapsed_us as f64;
    let payload_mbps = delivered_bytes as f64 * 8.0 / elapsed_us as f64;
    let loss_percent = (packets - received) as f64 * 100.0 / packets as f64;
    if remote_identity.is_none() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "no UDP benchmark response",
        ));
    }
    Ok(format!(
        "UDP-BENCH sent_packets={packets} received_packets={received} offered_bytes={offered_bytes} delivered_bytes={delivered_bytes} elapsed_us={elapsed_us} packets_per_second={packets_per_second:.1} delivered_mbps={payload_mbps:.3} loss_percent={loss_percent:.2} remote_identity={}",
        remote_identity.unwrap_or_default()
    ))
}

/// `/proc/PID/cmdline` of the process that `process-count` counts.
pub(crate) const COUNTED_CMDLINE: &[u8] = b"/bin/sleep\x00137\x00";

/// Wait until `cmdline` holds `expected`. `spawn` can return while exec is still
/// setting up the new program; its /proc cmdline is empty until that is done.
pub(crate) fn wait_for_cmdline(
    cmdline: &Path,
    expected: &[u8],
    timeout: Duration,
) -> std::io::Result<()> {
    let deadline = Instant::now() + timeout;
    while fs::read(cmdline)? != expected {
        if Instant::now() >= deadline {
            return Err(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "started process did not show its command line",
            ));
        }
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// Start the process that `process-count` counts. When this returns, a scan of
/// /proc finds it, so `PROCESS-STARTED` means that it is countable.
pub(crate) fn start_counted_process() -> std::io::Result<std::process::Child> {
    let mut child = std::process::Command::new("/bin/sleep")
        .arg("137")
        .spawn()?;
    let cmdline = format!("/proc/{}/cmdline", child.id());
    if let Err(error) =
        wait_for_cmdline(Path::new(&cmdline), COUNTED_CMDLINE, Duration::from_secs(5))
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(error);
    }
    Ok(child)
}

fn process_count() -> std::io::Result<usize> {
    Ok(fs::read_dir("/proc")?
        .flatten()
        .filter(|entry| {
            fs::read(entry.path().join("cmdline")).is_ok_and(|cmd| cmd == COUNTED_CMDLINE)
        })
        .count())
}

fn reboot_guest() -> ! {
    let result = unsafe { syscall(169, 0xfee1dead_u32, 672274793_u32, 0x01234567_u32, 0_u32) };
    panic!("reboot syscall failed: {result}");
}

fn guest_oom_kill_count() -> Option<u64> {
    fs::read_to_string("/proc/vmstat")
        .ok()?
        .lines()
        .find_map(|line| line.strip_prefix("oom_kill "))
        .and_then(|value| value.parse().ok())
}

fn guest_clock() -> std::io::Result<String> {
    let realtime_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(std::io::Error::other)?
        .as_millis();
    let uptime_seconds = fs::read_to_string("/proc/uptime")?
        .split_whitespace()
        .next()
        .ok_or_else(|| std::io::Error::other("/proc/uptime has no value"))?
        .parse::<f64>()
        .map_err(std::io::Error::other)?;
    Ok(format!(
        "CLOCK realtime_ms={realtime_ms} uptime_ms={:.0}",
        uptime_seconds * 1000.0
    ))
}

fn start_guest_timer_probe() -> std::io::Result<String> {
    if TIMER_PROBE_FD.load(Ordering::Acquire) >= 0 {
        return Ok("TIMER-STARTED already=true".to_string());
    }

    // x86-64 Linux syscall numbers: timerfd_create=283, timerfd_settime=286.
    let fd = unsafe { syscall(283, 1_i32, 0_i32) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let fd = fd as c_int;
    let timer = KernelItimerSpec {
        interval: KernelTimeSpec {
            seconds: 0,
            nanoseconds: 10_000_000,
        },
        value: KernelTimeSpec {
            seconds: 0,
            nanoseconds: 10_000_000,
        },
    };
    let configured = unsafe {
        syscall(
            286,
            fd,
            0_i32,
            &timer as *const KernelItimerSpec,
            std::ptr::null_mut::<KernelItimerSpec>(),
        )
    };
    if configured < 0 {
        unsafe { close(fd) };
        return Err(std::io::Error::last_os_error());
    }
    if TIMER_PROBE_FD
        .compare_exchange(-1, fd, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        unsafe { close(fd) };
        return Ok("TIMER-STARTED already=true".to_string());
    }

    thread::spawn(move || {
        loop {
            let mut expirations = 0_u64;
            let bytes_read = unsafe { syscall(0, fd, &mut expirations as *mut u64, 8_usize) };
            if bytes_read == 8 {
                TIMER_PROBE_EXPIRATIONS.fetch_add(expirations, Ordering::Relaxed);
            } else {
                break;
            }
        }
    });
    Ok("TIMER-STARTED period_ms=10".to_string())
}

fn guest_timer_expirations() -> String {
    if TIMER_PROBE_FD.load(Ordering::Acquire) < 0 {
        return "TIMER-UNKNOWN timer probe is not running".to_string();
    }
    format!(
        "TIMER-EXPIRATIONS count={}",
        TIMER_PROBE_EXPIRATIONS.load(Ordering::Relaxed)
    )
}

pub(crate) fn local_timer_interrupt_count(interrupts: &str) -> Option<u64> {
    local_timer_interrupt_counts(interrupts)?
        .into_iter()
        .try_fold(0_u64, u64::checked_add)
}

pub(crate) fn local_timer_interrupt_counts(interrupts: &str) -> Option<Vec<u64>> {
    let line = interrupts
        .lines()
        .find(|line| line.trim_start().starts_with("LOC:"))?;
    let counts = line
        .split_whitespace()
        .skip(1)
        .take_while(|value| value.bytes().all(|byte| byte.is_ascii_digit()))
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    (!counts.is_empty()).then_some(counts)
}

pub(crate) fn non_maskable_interrupt_count(interrupts: &str) -> Option<u64> {
    let line = interrupts
        .lines()
        .find(|line| line.trim_start().starts_with("NMI:"))?;
    let mut count = 0_u64;
    let mut found_cpu_counter = false;
    for value in line.split_whitespace().skip(1) {
        let Ok(value) = value.parse::<u64>() else {
            break;
        };
        count = count.checked_add(value)?;
        found_cpu_counter = true;
    }
    found_cpu_counter.then_some(count)
}

pub(crate) fn ps2_keyboard_interrupt_count(interrupts: &str) -> Option<u64> {
    let line = interrupts
        .lines()
        .find(|line| line.split_whitespace().any(|field| field == "i8042"))?;
    let (_, counters) = line.split_once(':')?;
    let mut count = 0_u64;
    let mut found_cpu_counter = false;
    for value in counters.split_whitespace() {
        let Ok(value) = value.parse::<u64>() else {
            break;
        };
        count = count.checked_add(value)?;
        found_cpu_counter = true;
    }
    found_cpu_counter.then_some(count)
}

pub(crate) fn rtc_epoch_seconds(contents: &str) -> Option<u64> {
    contents.trim().parse().ok()
}

fn local_timer_interrupts_read() -> String {
    match fs::read_to_string("/proc/interrupts") {
        Ok(contents) => match (
            local_timer_interrupt_count(&contents),
            local_timer_interrupt_counts(&contents),
        ) {
            (Some(count), Some(counts)) => format!(
                "LOCAL-TIMER-INTERRUPTS count={count} per_cpu={}",
                counts
                    .iter()
                    .map(u64::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            ),
            _ => "LOCAL-TIMER-INTERRUPTS UNKNOWN LOC counter unavailable or overflow".to_string(),
        },
        Err(error) => format!("LOCAL-TIMER-INTERRUPTS UNKNOWN {error}"),
    }
}

fn non_maskable_interrupts_read() -> String {
    match fs::read_to_string("/proc/interrupts") {
        Ok(contents) => match non_maskable_interrupt_count(&contents) {
            Some(count) => format!("NMI-INTERRUPTS count={count}"),
            None => "NMI-INTERRUPTS UNKNOWN NMI counter unavailable".to_string(),
        },
        Err(error) => format!("NMI-INTERRUPTS UNKNOWN {error}"),
    }
}

fn ps2_keyboard_interrupts_read() -> String {
    match fs::read_to_string("/proc/interrupts") {
        Ok(contents) => match ps2_keyboard_interrupt_count(&contents) {
            Some(count) => format!("PS2-KEYBOARD-INTERRUPTS count={count}"),
            None => "PS2-KEYBOARD-INTERRUPTS UNKNOWN i8042 counter unavailable".to_string(),
        },
        Err(error) => format!("PS2-KEYBOARD-INTERRUPTS UNKNOWN {error}"),
    }
}

fn rtc_epoch_read() -> String {
    match fs::read_to_string("/sys/class/rtc/rtc0/since_epoch") {
        Ok(contents) => match rtc_epoch_seconds(&contents) {
            Some(seconds) => format!("RTC epoch_seconds={seconds}"),
            None => "RTC UNKNOWN invalid epoch value".to_string(),
        },
        Err(error) => format!("RTC UNKNOWN {error}"),
    }
}

fn rtc_alarm_start(delay_seconds: u32) -> Result<(File, RtcTime), String> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/rtc0")
        .map_err(|error| format!("open /dev/rtc0: {error}"))?;
    let mut alarm = RtcTime {
        second: 0,
        minute: 0,
        hour: 0,
        month_day: 0,
        month: 0,
        year: 0,
        week_day: 0,
        year_day: 0,
        is_dst: 0,
    };
    let result = unsafe { ioctl(file.as_raw_fd(), 0x8024_7009, &mut alarm as *mut RtcTime) };
    if result < 0 {
        return Err(format!("RTC_RD_TIME: {}", std::io::Error::last_os_error()));
    }
    let (hour, minute, second) =
        rtc_alarm_time_after(alarm.hour, alarm.minute, alarm.second, delay_seconds);
    alarm.hour = hour;
    alarm.minute = minute;
    alarm.second = second;
    let result = unsafe { ioctl(file.as_raw_fd(), 0x4024_7007, &alarm as *const RtcTime) };
    if result < 0 {
        return Err(format!("RTC_ALM_SET: {}", std::io::Error::last_os_error()));
    }
    let result = unsafe { ioctl(file.as_raw_fd(), 0x7001, 0) };
    if result < 0 {
        return Err(format!("RTC_AIE_ON: {}", std::io::Error::last_os_error()));
    }
    Ok((file, alarm))
}

fn rtc_alarm_disable(file: &File) -> std::io::Result<()> {
    let result = unsafe { ioctl(file.as_raw_fd(), 0x7002, 0) };
    if result < 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn rtc_alarm_diagnostics(file: &File) -> String {
    let mut now = RtcTime {
        second: 0,
        minute: 0,
        hour: 0,
        month_day: 0,
        month: 0,
        year: 0,
        week_day: 0,
        year_day: 0,
        is_dst: 0,
    };
    let now_result = unsafe { ioctl(file.as_raw_fd(), 0x8024_7009, &mut now as *mut RtcTime) };
    let mut alarm = now;
    let alarm_result = unsafe { ioctl(file.as_raw_fd(), 0x8024_7008, &mut alarm as *mut RtcTime) };
    if now_result < 0 || alarm_result < 0 {
        return format!("diagnostic_error={}", std::io::Error::last_os_error());
    }
    let driver_alarm = fs::read_to_string("/proc/driver/rtc")
        .map(|contents| rtc_alarm_driver_status(&contents))
        .unwrap_or_else(|error| format!("driver_status_error={error}"));
    format!(
        "rtc_now={} rtc_alarm={} {driver_alarm}",
        rtc_time_of_day(now.hour, now.minute, now.second),
        rtc_time_of_day(alarm.hour, alarm.minute, alarm.second)
    )
}

fn rtc_alarm_diagnostic_snapshot() -> String {
    let epoch = rtc_epoch_read()
        .strip_prefix("RTC epoch_seconds=")
        .and_then(|value| value.parse::<u64>().ok());
    let now = epoch
        .map(|seconds| {
            let seconds = (seconds % 86_400) as i32;
            rtc_time_of_day(seconds / 3_600, (seconds / 60) % 60, seconds % 60)
        })
        .unwrap_or_else(|| "UNKNOWN".to_owned());
    let alarm_seconds = RTC_DIAGNOSTIC_ALARM_SECONDS.load(Ordering::SeqCst);
    let alarm = if alarm_seconds < 0 {
        "UNKNOWN".to_owned()
    } else {
        rtc_time_of_day(
            alarm_seconds / 3_600,
            (alarm_seconds / 60) % 60,
            alarm_seconds % 60,
        )
    };
    let driver = fs::read_to_string("/proc/driver/rtc").unwrap_or_default();
    let (enabled, pending) = rtc_alarm_driver_flags(&driver);
    let enabled = enabled.map_or("UNKNOWN", |value| if value { "yes" } else { "no" });
    let pending = pending.map_or("UNKNOWN", |value| if value { "yes" } else { "no" });
    let epoch = epoch.map_or_else(|| "UNKNOWN".to_owned(), |value| value.to_string());
    format!(
        "rtc_now={now} rtc_alarm={alarm} alarm_IRQ={enabled} alrm_pending={pending} rtc_epoch_seconds={epoch}"
    )
}

fn rtc_alarm_diagnostic_arm(delay_seconds: u32) -> String {
    if !(1..=60).contains(&delay_seconds) {
        return "RTC-ALARM-UNAVAILABLE delay must be 1..60 seconds".to_owned();
    }
    let (mut rtc, alarm) = match rtc_alarm_start(delay_seconds) {
        Ok(value) => value,
        Err(error) => return format!("RTC-ALARM-UNAVAILABLE {error}"),
    };
    RTC_DIAGNOSTIC_ALARM_SECONDS.store(
        alarm.hour * 3_600 + alarm.minute * 60 + alarm.second,
        Ordering::SeqCst,
    );
    RTC_DIAGNOSTIC_EVENTS.store(u64::MAX, Ordering::SeqCst);
    RTC_DIAGNOSTIC_FLAGS.store(-1, Ordering::SeqCst);
    RTC_DIAGNOSTIC_STATE.store(1, Ordering::SeqCst);
    let snapshot = rtc_alarm_diagnostic_snapshot();
    let irq_count = rtc_interrupt_count_read();
    thread::spawn(move || {
        let result = rtc_alarm_wait(&mut rtc, Duration::from_secs(40));
        let disable = rtc_alarm_disable(&rtc);
        match (result, disable) {
            (Ok((events, flags)), Ok(())) => {
                RTC_DIAGNOSTIC_EVENTS.store(events, Ordering::SeqCst);
                RTC_DIAGNOSTIC_FLAGS.store(i32::from(flags), Ordering::SeqCst);
                RTC_DIAGNOSTIC_STATE.store(2, Ordering::SeqCst);
            }
            _ => {
                RTC_DIAGNOSTIC_STATE.store(3, Ordering::SeqCst);
            }
        }
    });
    format!(
        "RTC-ALARM-ARMED delay_seconds={delay_seconds} alarm_time={} {snapshot} {irq_count}",
        rtc_time_of_day(alarm.hour, alarm.minute, alarm.second)
    )
}

fn rtc_alarm_diagnostic_read() -> String {
    let state = match RTC_DIAGNOSTIC_STATE.load(Ordering::SeqCst) {
        1 => "armed",
        2 => "fired",
        3 => "timeout_or_error",
        _ => "idle",
    };
    let events = RTC_DIAGNOSTIC_EVENTS.load(Ordering::SeqCst);
    let events = if events == u64::MAX {
        "UNKNOWN".to_owned()
    } else {
        events.to_string()
    };
    let flags = RTC_DIAGNOSTIC_FLAGS.load(Ordering::SeqCst);
    let flags = if flags < 0 {
        "UNKNOWN".to_owned()
    } else {
        flags.to_string()
    };
    let snapshot = rtc_alarm_diagnostic_snapshot();
    format!(
        "RTC-ALARM-STATE state={state} events={events} flags={flags} {snapshot} {}",
        rtc_interrupt_count_read()
    )
}

fn rtc_alarm_wait(file: &mut File, timeout: Duration) -> std::io::Result<(u64, u8)> {
    let mut descriptor = PollFd {
        fd: file.as_raw_fd(),
        events: 1,
        revents: 0,
    };
    let timeout_ms = timeout.as_millis().min(c_int::MAX as u128) as c_int;
    let result = unsafe { poll(&mut descriptor, 1, timeout_ms) };
    if result == 0 {
        return Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            "RTC alarm did not arrive before timeout",
        ));
    }
    if result < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let mut bytes = [0u8; std::mem::size_of::<u64>()];
    file.read_exact(&mut bytes)?;
    let event = u64::from_ne_bytes(bytes);
    Ok((event >> 8, (event & 0xff) as u8))
}

fn memory_pressure_worker() -> ! {
    let allocation_bytes = std::env::args()
        .nth(2)
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    if !(1..=128 * 1024 * 1024).contains(&allocation_bytes) {
        std::process::exit(43);
    }
    if set_oom_score_adj(std::path::Path::new("/proc/self/oom_score_adj"), 1000).is_err() {
        std::process::exit(44);
    }
    // Avoid reserving the whole range against the guest's commit limit. The
    // pages become real guest memory only as the worker touches them below.
    let memory = unsafe {
        mmap(
            std::ptr::null_mut(),
            allocation_bytes,
            0x1 | 0x2,
            0x02 | 0x20 | 0x4000,
            -1,
            0,
        )
    };
    if memory as isize == -1 {
        std::process::exit(42);
    }
    for offset in (0..allocation_bytes).step_by(4096) {
        unsafe { std::ptr::write_volatile(memory.cast::<u8>().add(offset), 0x5a) };
    }
    loop {
        std::hint::black_box(&memory);
        thread::sleep(Duration::from_secs(1));
    }
}

fn with_oom_score_adj<T>(
    path: &std::path::Path,
    adjustment: i32,
    operation: impl FnOnce() -> std::io::Result<T>,
) -> std::io::Result<T> {
    let original = std::fs::read_to_string(path)?;
    original
        .trim()
        .parse::<i32>()
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error.to_string()))?;
    std::fs::write(path, format!("{adjustment}\n"))?;
    let result = operation();
    let restored = std::fs::write(path, original);
    match (result, restored) {
        (Ok(value), Ok(())) => Ok(value),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}

fn set_oom_score_adj(path: &std::path::Path, adjustment: i32) -> std::io::Result<()> {
    std::fs::write(path, format!("{adjustment}\n"))
}

fn memory_pressure_probe() -> std::io::Result<String> {
    with_oom_score_adj(
        std::path::Path::new("/proc/self/oom_score_adj"),
        -1000,
        memory_pressure_probe_inner,
    )
}

fn memory_pressure_probe_inner() -> std::io::Result<String> {
    use std::os::unix::process::ExitStatusExt;

    let oom_before = guest_oom_kill_count();
    const WORKERS: usize = 8;
    const WORKER_BYTES: usize = 64 * 1024 * 1024;
    let executable = std::env::current_exe()?;
    let mut children = Vec::with_capacity(WORKERS);
    let mut spawn_failures = 0usize;
    let mut priority_failures = 0usize;
    for _ in 0..WORKERS {
        match std::process::Command::new(&executable)
            .args(["--memory-pressure-worker", &WORKER_BYTES.to_string()])
            .spawn()
        {
            Ok(child) => children.push(child),
            Err(_) => spawn_failures += 1,
        }
    }
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut oom_killed_workers = 0usize;
    let mut allocation_failures = 0usize;
    let mut completed = vec![false; children.len()];
    loop {
        let mut live = 0usize;
        for (index, child) in children.iter_mut().enumerate() {
            if completed[index] {
                continue;
            }
            if let Some(status) = child.try_wait()? {
                completed[index] = true;
                if status.signal() == Some(9) {
                    oom_killed_workers += 1;
                } else if status.code() == Some(42) {
                    allocation_failures += 1;
                } else if status.code() == Some(44) {
                    priority_failures += 1;
                }
            } else {
                live += 1;
            }
        }
        let oom_delta = oom_before
            .zip(guest_oom_kill_count())
            .map(|(before, after)| after.saturating_sub(before));
        if oom_killed_workers > 0 && oom_delta.is_some_and(|delta| delta > 0) {
            for child in &mut children {
                if child.try_wait()?.is_none() {
                    let _ = child.kill();
                }
                let _ = child.wait();
            }
            return Ok(format!(
                "PRESSURE-OOM workers_killed={oom_killed_workers} oom_kill_delta={} allocation_failures={allocation_failures} spawn_failures={spawn_failures} priority_failures={priority_failures}",
                oom_delta.unwrap_or_default()
            ));
        }
        if live == 0 {
            return Ok(format!(
                "PRESSURE-NO-OOM oom_kill_delta={} allocation_failures={allocation_failures} spawn_failures={spawn_failures} priority_failures={priority_failures}",
                oom_delta.unwrap_or_default()
            ));
        }
        if Instant::now() >= deadline {
            for child in &mut children {
                if child.try_wait()?.is_none() {
                    let _ = child.kill();
                }
                let _ = child.wait();
            }
            return Ok(format!(
                "PRESSURE-TIMEOUT oom_kill_delta={} workers_killed={oom_killed_workers} allocation_failures={allocation_failures} spawn_failures={spawn_failures} priority_failures={priority_failures}",
                oom_delta.unwrap_or_default()
            ));
        }
        thread::sleep(Duration::from_millis(50));
    }
}

// This source is included by guest-protocol tests, so its focused unit tests
// stay beside the OOM-score helpers instead of moving below the guest command loop.
#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod oom_score_adj_tests {
    use super::{set_oom_score_adj, with_oom_score_adj};
    use std::io;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn score_path() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "densevm-oom-score-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn protects_the_probe_coordinator_and_restores_its_score() {
        let path = score_path();
        std::fs::write(&path, "0\n").unwrap();

        let observed = with_oom_score_adj(&path, -1000, || std::fs::read_to_string(&path)).unwrap();

        assert_eq!(observed, "-1000\n");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "0\n");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn assigns_pressure_workers_a_higher_oom_score_than_the_coordinator() {
        let path = score_path();
        std::fs::write(&path, "-1000\n").unwrap();

        set_oom_score_adj(&path, 1000).unwrap();

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "1000\n");
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn restores_the_score_when_the_pressure_operation_fails() {
        let path = score_path();
        std::fs::write(&path, "0\n").unwrap();

        let result: io::Result<()> = with_oom_score_adj(&path, -1000, || {
            Err(io::Error::other("simulated pressure failure"))
        });

        assert!(result.is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "0\n");
        std::fs::remove_file(path).unwrap();
    }
}

fn valid_identity(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(crate) fn identity_preparation_allowed(prepared: bool) -> Result<(), &'static str> {
    if prepared {
        Ok(())
    } else {
        Err("guest entropy must be reseeded before identity or network setup")
    }
}

pub(crate) fn dhcpv4_client_identifier(frame: &[u8]) -> Option<Vec<u8>> {
    if frame.len() < 14 || frame.get(12..14)? != [0x08, 0x00] {
        return None;
    }
    let ip = frame.get(14..)?;
    if ip.len() < 20 || ip[0] >> 4 != 4 || ip[9] != 17 {
        return None;
    }
    let ip_header_bytes = usize::from(ip[0] & 0x0f) * 4;
    if ip_header_bytes < 20 || ip.len() < ip_header_bytes + 8 {
        return None;
    }
    let ip_total_bytes = usize::from(u16::from_be_bytes([ip[2], ip[3]]));
    if ip_total_bytes < ip_header_bytes + 8 || ip.len() < ip_total_bytes {
        return None;
    }
    let fragment = u16::from_be_bytes([ip[6], ip[7]]);
    if fragment & 0xbfff != 0 {
        return None;
    }
    let udp = ip.get(ip_header_bytes..ip_total_bytes)?;
    if udp.get(0..2)? != [0, 68] || udp.get(2..4)? != [0, 67] {
        return None;
    }
    let udp_len = usize::from(u16::from_be_bytes([udp[4], udp[5]]));
    if udp_len < 8 + 240 || udp_len != udp.len() {
        return None;
    }
    let dhcp = udp.get(8..udp_len)?;
    if dhcp.first().copied()? != 1 || dhcp.get(236..240)? != [99, 130, 83, 99] {
        return None;
    }
    let options = dhcp.get(240..)?;
    let mut offset = 0;
    while offset < options.len() {
        let option = options[offset];
        offset += 1;
        match option {
            0 => continue,
            255 => break,
            _ => {
                let length = usize::from(*options.get(offset)?);
                offset += 1;
                let value = options.get(offset..offset.checked_add(length)?)?;
                if option == 61 {
                    return Some(value.to_vec());
                }
                offset += length;
            }
        }
    }
    None
}

pub(crate) fn machine_id_client_identifier(value: &str) -> Result<Vec<u8>, &'static str> {
    if !valid_identity(value) {
        return Err("machine-id must contain 32 hexadecimal characters");
    }
    let mut identifier = Vec::with_capacity(17);
    identifier.push(0);
    for pair in value.as_bytes().as_chunks::<2>().0 {
        let hex = std::str::from_utf8(pair).map_err(|_| "invalid machine-id hex")?;
        identifier.push(u8::from_str_radix(hex, 16).map_err(|_| "invalid machine-id hex")?);
    }
    Ok(identifier)
}

pub(crate) fn vmgenid_reseed_event_count(kernel_log: &str) -> usize {
    kernel_log
        .lines()
        .filter(|line| line.contains("crng reseeded due to virtual machine fork"))
        .count()
}

fn read_vmgenid_reseed_event_count() -> std::io::Result<usize> {
    let output = guest_tool("dmesg")?.output()?;
    if !output.status.success() {
        return Err(std::io::Error::other(format!(
            "dmesg failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(vmgenid_reseed_event_count(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

fn vmgenid_reaction_read() -> std::io::Result<String> {
    let baseline_path = "/var/lib/densevm/vmgenid-reseed-baseline";
    let baseline = match fs::read_to_string(baseline_path) {
        Ok(value) => value
            .trim()
            .parse::<usize>()
            .map_err(std::io::Error::other)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok("VMGENID-REACTION UNKNOWN template baseline unavailable".to_string());
        }
        Err(error) => return Err(error),
    };
    let current = read_vmgenid_reseed_event_count()?;
    let delta = current.saturating_sub(baseline);
    if delta > 0 {
        Ok(format!("VMGENID-REACTION VERIFIED event_delta={delta}"))
    } else {
        Ok(format!("VMGENID-REACTION UNKNOWN event_delta={delta}"))
    }
}

fn dhcp_packet_socket(interface: &str) -> std::io::Result<c_int> {
    let name = CString::new(interface).unwrap();
    let interface_index = unsafe { if_nametoindex(name.as_ptr()) };
    if interface_index == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let protocol = 0x0003u16.to_be();
    let fd = unsafe { socket(17, 3, c_int::from(protocol)) };
    if fd < 0 {
        return Err(std::io::Error::last_os_error());
    }
    let address = SockAddrLl {
        family: 17,
        protocol,
        interface_index: interface_index as i32,
        hardware_type: 0,
        packet_type: 0,
        address_length: 0,
        address: [0; 8],
    };
    let result = unsafe {
        bind(
            fd,
            (&address as *const SockAddrLl).cast(),
            std::mem::size_of::<SockAddrLl>() as u32,
        )
    };
    if result < 0 {
        let error = std::io::Error::last_os_error();
        unsafe {
            close(fd);
        }
        return Err(error);
    }
    Ok(fd)
}

fn capture_dhcp_client_identifier(
    fd: c_int,
    expected: &[u8],
    timeout: Duration,
) -> std::io::Result<bool> {
    let deadline = Instant::now() + timeout;
    let mut frame = vec![0u8; 2048];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(false);
        }
        let timeout_ms = remaining.as_millis().min(c_int::MAX as u128) as c_int;
        let mut poll_fd = PollFd {
            fd,
            events: 1,
            revents: 0,
        };
        let ready = unsafe { poll(&mut poll_fd, 1, timeout_ms) };
        if ready == 0 {
            return Ok(false);
        }
        if ready < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        let length = unsafe { recv(fd, frame.as_mut_ptr().cast(), frame.len(), 0) };
        if length < 0 {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return Err(error);
        }
        if dhcpv4_client_identifier(&frame[..length as usize]).as_deref() == Some(expected) {
            return Ok(true);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DhcpClient {
    Udhcpc,
    Dhcpcd,
}

fn hex_bytes(bytes: &[u8], separator: &str) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(separator)
}

/// Client and full command line for one bounded DHCP exchange on eth0. dhcpcd
/// is used only in a guest without `udhcpc`.
pub(crate) fn dhcp_client_argv(
    root: &Path,
    client_id: &[u8],
    script: &str,
) -> std::io::Result<(DhcpClient, Vec<String>)> {
    let missing = match guest_tool_argv(root, "udhcpc") {
        Ok(mut argv) => {
            let option = format!("0x3d:{}", hex_bytes(client_id, ""));
            argv.extend(
                [
                    "-i", "eth0", "-f", "-n", "-q", "-t", "1", "-T", "2", "-x", &option, "-s",
                    script,
                ]
                .map(str::to_owned),
            );
            return Ok((DhcpClient::Udhcpc, argv));
        }
        Err(error) => error,
    };
    let Ok(mut argv) = guest_tool_argv(root, "dhcpcd") else {
        return Err(missing);
    };
    // The image's DHCP service already runs dhcpcd on eth0 with --ipv4only.
    // With that flag here, dhcpcd would pass its arguments to the service and
    // exit 0 without a lease; --noipv6 also means IPv4 only, but selects a
    // separate control socket. Without --nobackground, --timeout is honored;
    // 8 seconds plus the capture stays below the host's 12-second limit.
    let option = format!("--clientid={}", hex_bytes(client_id, ":"));
    argv.extend(
        [
            "--oneshot",
            "--noipv6",
            "--noipv4ll",
            "--noarp",
            "--timeout",
            "8",
            "--script",
            script,
            &option,
            "eth0",
        ]
        .map(str::to_owned),
    );
    Ok((DhcpClient::Dhcpcd, argv))
}

/// Reply to `dhcp-identity-probe`: VERIFIED needs both a lease and a captured
/// packet with the expected identifier.
pub(crate) fn dhcp_identity_reply(
    client: DhcpClient,
    success: bool,
    stderr: &str,
    captured: std::io::Result<bool>,
    client_id_hex: &str,
) -> std::io::Result<String> {
    match client {
        DhcpClient::Udhcpc if !success => {
            return Err(std::io::Error::other(format!(
                "BusyBox udhcpc did not obtain a lease: {stderr}"
            )));
        }
        // dhcpcd can exit 0 without a lease, so its log line is required too.
        DhcpClient::Dhcpcd
            if !success || !stderr.lines().any(|line| line.starts_with("eth0: leased ")) =>
        {
            return Err(std::io::Error::other(format!(
                "dhcpcd did not obtain a lease: {}",
                stderr.lines().collect::<Vec<_>>().join("; ")
            )));
        }
        _ => {}
    }
    if !captured? {
        return Err(std::io::Error::other(
            "DHCP packet did not contain the clone machine-id client identifier",
        ));
    }
    Ok(format!("DHCP-IDENTITY VERIFIED {client_id_hex}"))
}

fn dhcp_identity_probe() -> std::io::Result<String> {
    if !std::path::Path::new("/etc/densevm-identity-validation").exists() {
        return Ok("DHCP-IDENTITY UNKNOWN test profile is not installed".to_string());
    }
    let machine_id = fs::read_to_string("/etc/machine-id")?;
    let machine_id = machine_id.trim();
    let client_id = machine_id_client_identifier(machine_id)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error))?;
    let client_id_hex = hex_bytes(&client_id, "");
    let socket = dhcp_packet_socket("eth0")?;
    let script = "/var/lib/densevm/dhcp-noop.sh";
    fs::write(script, "#!/bin/sh\nexit 0\n")?;
    fs::set_permissions(script, fs::Permissions::from_mode(0o700))?;
    // systemd-networkd is no substitute here: it cannot send this identifier.
    // See docs/debian-guest.md.
    let (client, argv) = dhcp_client_argv(Path::new("/"), &client_id, script)?;
    let output = std::process::Command::new(&argv[0])
        .args(&argv[1..])
        .output()?;
    let captured = capture_dhcp_client_identifier(socket, &client_id, Duration::from_secs(2));
    unsafe {
        close(socket);
    }
    dhcp_identity_reply(
        client,
        output.status.success(),
        &String::from_utf8_lossy(&output.stderr),
        captured,
        &client_id_hex,
    )
}

fn set_identity(value: &str) -> std::io::Result<()> {
    if !valid_identity(value) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "identity must be 32 hexadecimal characters",
        ));
    }
    fs::create_dir_all("/etc")?;
    fs::write("/etc/machine-id", format!("{value}\n"))?;
    let hostname = format!("densevm-{}", &value[..12]);
    fs::write("/etc/hostname", format!("{hostname}\n"))?;
    if unsafe { sethostname(hostname.as_ptr().cast(), hostname.len()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn ssh_host_key_paths() -> std::io::Result<Vec<std::path::PathBuf>> {
    let directory = std::path::Path::new("/etc/ssh");
    if !directory.exists() {
        return Ok(Vec::new());
    }
    Ok(fs::read_dir(directory)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("ssh_host_")
                        && (name.ends_with("_key") || name.ends_with("_key.pub"))
                })
        })
        .collect())
}

fn rotate_ssh_host_keys() -> std::io::Result<()> {
    let existing = ssh_host_key_paths()?;
    let server_installed = std::path::Path::new("/usr/sbin/sshd").exists();
    if existing.is_empty() && !server_installed {
        return Ok(());
    }
    for path in existing {
        fs::remove_file(path)?;
    }
    let output = std::process::Command::new("ssh-keygen")
        .arg("-A")
        .output()?;
    if !output.status.success() {
        return Err(std::io::Error::other(format!(
            "ssh-keygen -A failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    if server_installed && ssh_host_key_paths()?.is_empty() {
        return Err(std::io::Error::other(
            "sshd is installed but no host keys were regenerated",
        ));
    }
    Ok(())
}

fn ssh_host_key_identity() -> std::io::Result<String> {
    let paths = ssh_host_key_paths()?
        .into_iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "pub"))
        .collect::<Vec<_>>();
    if paths.is_empty() {
        return Ok("SSH-IDENTITY ABSENT".to_string());
    }
    let mut fingerprints = Vec::new();
    for path in paths {
        let output = std::process::Command::new("ssh-keygen")
            .args(["-lf"])
            .arg(path)
            .output()?;
        if !output.status.success() {
            return Err(std::io::Error::other(format!(
                "ssh-keygen fingerprint failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )));
        }
        let output = String::from_utf8_lossy(&output.stdout);
        let fingerprint = output
            .split_whitespace()
            .find(|field| field.starts_with("SHA256:"))
            .ok_or_else(|| std::io::Error::other("ssh-keygen returned no SHA256 fingerprint"))?;
        fingerprints.push(fingerprint.to_string());
    }
    fingerprints.sort();
    Ok(format!("SSH-IDENTITY {}", fingerprints.join(",")))
}

/// Sorted, comma-joined SHA256 fingerprints from `ssh-keygen -lf` output.
/// Lines without a `SHA256:` field are ignored; no fingerprint is an error.
pub(crate) fn ssh_fingerprints(listing: &str) -> std::io::Result<String> {
    let mut fingerprints = listing
        .lines()
        .filter_map(|line| {
            line.split_whitespace()
                .find(|field| field.starts_with("SHA256:"))
        })
        .collect::<Vec<_>>();
    if fingerprints.is_empty() {
        return Err(std::io::Error::other(
            "ssh-keygen returned no SHA256 fingerprint",
        ));
    }
    fingerprints.sort();
    Ok(fingerprints.join(","))
}

/// Fingerprints of the host keys sshd offers on loopback, as a client sees them.
/// The probe waits 12 seconds for a reply, so ssh-keyscan's timeout stays at 8.
fn ssh_offered_keys() -> std::io::Result<String> {
    if !std::path::Path::new("/usr/sbin/sshd").exists() {
        return Ok("SSH-OFFERED ABSENT".to_string());
    }
    let scan = std::process::Command::new("ssh-keyscan")
        .args(["-T", "8", "-t", "rsa,ecdsa,ed25519", "127.0.0.1"])
        .output()?;
    if scan.stdout.is_empty() {
        return Err(std::io::Error::other(format!(
            "ssh-keyscan offered no host key: {}",
            String::from_utf8_lossy(&scan.stderr)
        )));
    }
    let mut keygen = std::process::Command::new("ssh-keygen")
        .args(["-lf", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    keygen
        .stdin
        .take()
        .ok_or_else(|| std::io::Error::other("ssh-keygen stdin was not piped"))?
        .write_all(&scan.stdout)?;
    let output = keygen.wait_with_output()?;
    if !output.status.success() {
        return Err(std::io::Error::other(format!(
            "ssh-keygen fingerprint failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    let listing = String::from_utf8_lossy(&output.stdout);
    Ok(format!("SSH-OFFERED {}", ssh_fingerprints(&listing)?))
}

fn reseed(value: &str) -> std::io::Result<()> {
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "expected 32 bytes of host entropy",
        ));
    }
    // Linux UAPI linux/random.h: rand_pool_info and RNDADDENTROPY,
    // followed by RNDRESEEDCRNG to force a new CRNG key before networking.
    #[repr(C)]
    struct Pool {
        entropy_count: c_int,
        size: c_int,
        bytes: [u8; 32],
    }
    let mut pool = Pool {
        entropy_count: 256,
        size: 32,
        bytes: [0; 32],
    };
    for (i, byte) in pool.bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16).unwrap();
    }
    let random = OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/random")?;
    if unsafe { ioctl(random.as_raw_fd(), 0x40085203, &pool as *const Pool) } != 0
        || unsafe { ioctl(random.as_raw_fd(), 0x5207, 0) } != 0
    {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

fn read_identity(prepared: bool) -> std::io::Result<String> {
    let machine_id = fs::read_to_string("/etc/machine-id")?.trim().to_string();
    let hostname = fs::read_to_string("/etc/hostname")?.trim().to_string();
    let status = if prepared {
        "RNG-RESEEDED"
    } else {
        "UNPREPARED"
    };
    Ok(format!("IDENTITY {machine_id} {hostname} {status}"))
}

fn write_ram_mib(region: &mut [u8], mib: usize, value: u8) -> Result<(), &'static str> {
    let bytes = mib.checked_mul(1024 * 1024).ok_or("size overflow")?;
    if bytes > region.len() {
        return Err("requested RAM divergence exceeds probe region");
    }
    write_ram_pages(region, bytes / 4096, value)
}

fn write_ram_pages(region: &mut [u8], pages: usize, value: u8) -> Result<(), &'static str> {
    let max_pages = region.len() / 4096;
    if pages > max_pages {
        return Err("requested RAM divergence exceeds probe region");
    }
    for page in region[..pages * 4096].chunks_mut(4096) {
        page[0] = value;
    }
    Ok(())
}

fn random_ram_pages(region: &mut [u8], pages: usize, value: u8) -> std::io::Result<()> {
    let bytes = pages
        .checked_mul(4096)
        .filter(|bytes| *bytes <= region.len())
        .ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "RAM divergence exceeds region",
            )
        })?;
    File::open("/dev/urandom")?.read_exact(&mut region[..bytes])?;
    if bytes > 0 {
        region[0] = value;
    }
    Ok(())
}

/// Fill one page for the `ram-shared-pages N MARKER` serial command.
///
/// Bytes 1.. depend only on `index`, so every clone writes the same bytes at the
/// same page index while different indexes differ. Byte 0 holds `marker`, which
/// `ram-read` reports for the first page. Whole pages match across clones only
/// when the clones also use the same marker.
pub(crate) fn fill_shared_page(page: &mut [u8], index: usize, marker: u8) {
    // SplitMix64: a fixed, seedable generator; this is test data, not entropy.
    let mut state = index as u64;
    for chunk in page.chunks_mut(8) {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut word = state;
        word = (word ^ (word >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        word = (word ^ (word >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        word ^= word >> 31;
        chunk.copy_from_slice(&word.to_le_bytes()[..chunk.len()]);
    }
    if let Some(first) = page.first_mut() {
        *first = marker;
    }
}

pub(crate) fn shared_ram_pages(
    region: &mut [u8],
    pages: usize,
    marker: u8,
) -> Result<(), &'static str> {
    if pages > region.len() / 4096 {
        return Err("requested RAM divergence exceeds probe region");
    }
    for (index, page) in region[..pages * 4096].chunks_mut(4096).enumerate() {
        fill_shared_page(page, index, marker);
    }
    Ok(())
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--memory-pressure-worker") {
        memory_pressure_worker();
    }
    if !std::path::Path::new("/dev/null").exists() {
        mount_fs("devtmpfs", "/dev", "devtmpfs");
    }
    if !std::path::Path::new("/sys/class").exists() {
        mount_fs("sysfs", "/sys", "sysfs");
    }
    if !std::path::Path::new("/proc/self").exists() {
        mount_fs("proc", "/proc", "proc");
    }
    for module in ["failover", "net_failover", "virtio_net"] {
        load_module(module);
    }
    for _ in 0..100 {
        if File::open("/dev/vda").is_ok() && File::open("/dev/ttyS0").is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let mut serial_out = OpenOptions::new()
        .write(true)
        .open("/dev/ttyS0")
        .expect("serial output");
    let serial_in = OpenOptions::new()
        .read(true)
        .open("/dev/ttyS0")
        .expect("serial input");
    let mut reader = BufReader::new(serial_in);
    set_identity("00000000000000000000000000000000").expect("initialize template identity");
    if disk_path(Path::new("/")).is_ok_and(|path| path == DISK_PROBE_FILE) {
        let event_count = read_vmgenid_reseed_event_count().expect("read template VMGenID log");
        fs::write(
            "/var/lib/densevm/vmgenid-reseed-baseline",
            event_count.to_string(),
        )
        .expect("save template VMGenID log baseline");
    }
    let mut region = vec![0u8; 32 * 1024 * 1024];
    for page in region.chunks_mut(4096) {
        page[0] = 0x5a;
    }
    writeln!(serial_out, "DENSEVM READY").unwrap();
    let mut prepared = false;
    let mut processes = Vec::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 {
            thread::sleep(Duration::from_millis(50));
            continue;
        }
        let fields: Vec<_> = line.split_whitespace().collect();
        let result = match fields.as_slice() {
            ["ping"] => "PONG".to_string(),
            ["clock-read"] => match guest_clock() {
                Ok(value) => value,
                Err(error) => format!("ERROR guest clock: {error}"),
            },
            ["timer-start"] => match start_guest_timer_probe() {
                Ok(value) => value,
                Err(error) => format!("ERROR timer start: {error}"),
            },
            ["timer-read"] => guest_timer_expirations(),
            ["local-timer-interrupts-read"] => local_timer_interrupts_read(),
            ["nmi-interrupts-read"] => non_maskable_interrupts_read(),
            ["ps2-keyboard-interrupts-read"] => ps2_keyboard_interrupts_read(),
            ["rtc-read"] => rtc_epoch_read(),
            ["rtc-alarm-diagnostic-arm", delay] => match delay.parse::<u32>() {
                Ok(delay) => rtc_alarm_diagnostic_arm(delay),
                Err(error) => format!("RTC-ALARM-UNAVAILABLE invalid delay: {error}"),
            },
            ["rtc-alarm-diagnostic-read"] => rtc_alarm_diagnostic_read(),
            ["rtc-alarm", delay] => match delay.parse::<u32>() {
                Ok(delay) if (1..=60).contains(&delay) => match rtc_alarm_start(delay) {
                    Ok((mut rtc, alarm)) => {
                        writeln!(
                            serial_out,
                            "DENSEVM RTC-ALARM-ARMED {:02}:{:02}:{:02}",
                            alarm.hour, alarm.minute, alarm.second
                        )
                        .unwrap();
                        serial_out.flush().unwrap();
                        let result = rtc_alarm_wait(&mut rtc, Duration::from_secs(20));
                        let diagnostics = rtc_alarm_diagnostics(&rtc);
                        let disable = rtc_alarm_disable(&rtc);
                        match (result, disable) {
                            (Ok((events, flags)), Ok(())) => {
                                format!("RTC-ALARM-FIRED events={events} flags={flags}")
                            }
                            (Err(error), _) => {
                                format!("RTC-ALARM-MISSED {error} {diagnostics}")
                            }
                            (Ok(_), Err(error)) => {
                                format!("RTC-ALARM-FIRED disable_error={error}")
                            }
                        }
                    }
                    Err(error) => format!("RTC-ALARM-UNAVAILABLE {error}"),
                },
                _ => "RTC-ALARM-UNAVAILABLE delay must be 1..60 seconds".to_string(),
            },
            ["sync"] => {
                unsafe {
                    syscall(162);
                }
                "SYNCED".to_string()
            }
            ["services-read"] => match services() {
                Ok(value) => value,
                Err(e) => format!("ERROR services: {e}"),
            },
            ["network-set", value] => match identity_preparation_allowed(prepared) {
                Err(_) => "ERROR identity preparation required before networking".to_string(),
                Ok(()) => match network_set(value) {
                    Ok(value) => value,
                    Err(e) => format!("ERROR network: {e}"),
                },
            },
            ["udp-probe", value] => match udp_probe(value) {
                Ok(value) => value,
                Err(e) => format!("ERROR UDP: {e}"),
            },
            ["udp-bench", value, packets] => match udp_bench(value, packets) {
                Ok(value) => value,
                Err(e) => format!("ERROR UDP benchmark: {e}"),
            },
            ["process-start"] => match start_counted_process() {
                Ok(child) => {
                    processes.push(child);
                    "PROCESS-STARTED".to_string()
                }
                Err(e) => format!("ERROR process: {e}"),
            },
            ["process-count"] => match process_count() {
                Ok(n) => format!("PROCESS-COUNT {n}"),
                Err(e) => format!("ERROR process: {e}"),
            },
            ["memory-pressure"] => match memory_pressure_probe() {
                Ok(value) => value,
                Err(error) => format!("ERROR memory pressure: {error}"),
            },
            ["kernel-crash"] => {
                if let Err(error) = fs::write("/proc/sys/kernel/sysrq", "1") {
                    format!("ERROR enable SysRq: {error}")
                } else {
                    writeln!(serial_out, "DENSEVM KERNEL-CRASH-ARMED").unwrap();
                    match fs::write("/proc/sysrq-trigger", "c") {
                        Ok(()) => "ERROR SysRq crash trigger returned".to_string(),
                        Err(error) => format!("ERROR trigger kernel crash: {error}"),
                    }
                }
            }
            ["cpu-burn", millis] => match millis.parse::<u64>() {
                Ok(millis) if (1..=10_000).contains(&millis) => {
                    let deadline = Instant::now() + Duration::from_millis(millis);
                    let mut value = 0x9e3779b97f4a7c15u64;
                    let mut iterations = 0u64;
                    while Instant::now() < deadline {
                        value = value.rotate_left(7).wrapping_mul(0x517cc1b727220a95);
                        iterations = iterations.wrapping_add(1);
                        std::hint::black_box(value);
                    }
                    format!("CPU-BURN {iterations}")
                }
                _ => "ERROR cpu-burn duration must be 1..10000 ms".to_string(),
            },
            ["cpu-state-burn", seed, millis] => {
                match (seed.parse::<u64>(), millis.parse::<u64>()) {
                    (Ok(seed), Ok(millis)) if (1..=10_000).contains(&millis) => {
                        writeln!(serial_out, "DENSEVM CPU-STATE-ARMED {seed}").unwrap();
                        serial_out.flush().unwrap();
                        let deadline = Instant::now() + Duration::from_millis(millis);
                        let mut value = seed;
                        let mut iterations = 0u64;
                        while Instant::now() < deadline {
                            value = value.rotate_left(9).wrapping_mul(0x9e3779b185ebca87);
                            iterations = iterations.wrapping_add(1);
                            std::hint::black_box(value);
                        }
                        format!("CPU-STATE-DONE seed={seed} value={value} iterations={iterations}")
                    }
                    _ => "ERROR cpu-state-burn expects a u64 seed and duration 1..10000 ms"
                        .to_string(),
                }
            }
            ["cpu-register-burn", seed, millis, gs_base] => {
                match (
                    seed.parse::<u64>(),
                    millis.parse::<u64>(),
                    gs_base.parse::<u64>(),
                ) {
                    (Ok(seed), Ok(millis), Ok(gs_base)) if (1..=10_000).contains(&millis) => {
                        match user_gs_base() {
                            Err(error) => format!("ERROR read GS base: {error}"),
                            Ok(previous_gs_base) => match set_user_gs_base(gs_base) {
                                Err(error) => format!("ERROR set GS base: {error}"),
                                Ok(()) => {
                                    writeln!(serial_out, "DENSEVM CPU-REGISTER-ARMED {gs_base}")
                                        .unwrap();
                                    serial_out.flush().unwrap();
                                    let deadline =
                                        Instant::now() + Duration::from_millis(millis);
                                    let mut value = seed;
                                    let mut iterations = 0u64;
                                    while Instant::now() < deadline {
                                        value = value
                                            .rotate_left(9)
                                            .wrapping_mul(0x9e3779b185ebca87);
                                        iterations = iterations.wrapping_add(1);
                                        std::hint::black_box(value);
                                    }
                                    if let Err(error) = set_user_gs_base(previous_gs_base) {
                                        format!("ERROR restore GS base: {error}")
                                    } else {
                                        format!("CPU-REGISTER-DONE seed={seed} gs_base={gs_base} value={value} iterations={iterations}")
                                    }
                                }
                            },
                        }
                    }
                    _ => "ERROR cpu-register-burn expects a u64 seed, duration 1..10000 ms, and u64 GS base".to_string(),
                }
            }
            ["lapic-tpr", cpu_index, value] => match (cpu_index.parse::<u8>(), value.parse::<u8>())
            {
                (Ok(cpu_index), Ok(value)) => match set_guest_lapic_tpr_msr(cpu_index, value) {
                    Ok(()) => {
                        format!("LAPIC-TPR cpu={cpu_index} method=x2apic-msr value={value:#04x}")
                    }
                    Err(msr_error) => match set_guest_lapic_tpr_mmio(cpu_index, value) {
                        Ok(()) => format!(
                            "LAPIC-TPR cpu={cpu_index} method=xapic-mmio value={value:#04x} msr_error={msr_error}"
                        ),
                        Err(mmio_error) => {
                            format!("ERROR LAPIC TPR write: msr={msr_error}; mmio={mmio_error}")
                        }
                    },
                },
                _ => "ERROR LAPIC TPR expects a CPU index 0..3 and TPR value 0..255".to_string(),
            },
            ["tsc-aux-read", cpu_index] => match cpu_index.parse::<u8>() {
                Ok(cpu_index) => match read_guest_tsc_aux_msr(cpu_index) {
                    Ok(value) => format!("TSC-AUX cpu={cpu_index} value={value:#010x}"),
                    Err(error) => format!("ERROR TSC_AUX read: {error}"),
                },
                Err(_) => "ERROR TSC_AUX read expects a CPU index 0..3".to_string(),
            },
            ["tsc-aux-write", cpu_index, value] => {
                match (cpu_index.parse::<u8>(), value.parse::<u32>()) {
                    (Ok(cpu_index), Ok(value)) => match set_guest_tsc_aux_msr(cpu_index, value) {
                        Ok(observed) => {
                            format!("TSC-AUX cpu={cpu_index} value={observed:#010x}")
                        }
                        Err(error) => format!("ERROR TSC_AUX write: {error}"),
                    },
                    _ => "ERROR TSC_AUX write expects a CPU index 0..3 and a u32 value".to_string(),
                }
            }
            ["ram-read"] => format!("RAM {}", region[0]),
            ["ram-write", value] => match value.parse::<u8>() {
                Ok(value) => {
                    write_ram_mib(&mut region, 32, value).unwrap();
                    format!("RAM-WROTE {value}")
                }
                Err(_) => "ERROR invalid byte".to_string(),
            },
            ["ram-write-mib", mib, value] => match (mib.parse::<usize>(), value.parse::<u8>()) {
                (Ok(mib), Ok(value)) => match write_ram_mib(&mut region, mib, value) {
                    Ok(()) => format!("RAM-WROTE-MIB {mib} {value}"),
                    Err(error) => format!("ERROR {error}"),
                },
                _ => "ERROR invalid RAM write arguments".to_string(),
            },
            ["ram-write-pages", pages, value] => {
                match (pages.parse::<usize>(), value.parse::<u8>()) {
                    (Ok(pages), Ok(value)) => match write_ram_pages(&mut region, pages, value) {
                        Ok(()) => format!("RAM-WROTE-PAGES {pages} {value}"),
                        Err(error) => format!("ERROR {error}"),
                    },
                    _ => "ERROR invalid RAM write arguments".to_string(),
                }
            }
            ["ram-random-pages", pages, value] => {
                match (pages.parse::<usize>(), value.parse::<u8>()) {
                    (Ok(pages), Ok(value)) => match random_ram_pages(&mut region, pages, value) {
                        Ok(()) => format!("RAM-WROTE-PAGES {pages} {value}"),
                        Err(error) => format!("ERROR {error}"),
                    },
                    _ => "ERROR invalid RAM write arguments".to_string(),
                }
            }
            ["ram-shared-pages", pages, marker] => {
                match (pages.parse::<usize>(), marker.parse::<u8>()) {
                    (Ok(pages), Ok(marker)) => match shared_ram_pages(&mut region, pages, marker) {
                        Ok(()) => format!("RAM-WROTE-PAGES {pages} {marker}"),
                        Err(error) => format!("ERROR {error}"),
                    },
                    _ => "ERROR invalid RAM write arguments".to_string(),
                }
            }
            ["disk-read"] => match disk_byte() {
                Ok(value) => format!("DISK {value}"),
                Err(error) => format!("ERROR disk read: {error}"),
            },
            ["disk-write", value] => match value.parse::<u8>() {
                Ok(value) => match write_disk(value) {
                    Ok(()) => format!("DISK-WROTE {value}"),
                    Err(error) => format!("ERROR disk write: {error}"),
                },
                Err(_) => "ERROR invalid byte".to_string(),
            },
            ["disk-fill", value] => match value.parse::<u8>() {
                Ok(value) => match fill_disk(value) {
                    Ok(()) => format!("DISK-FILLED {value}"),
                    Err(error) => format!("ERROR disk fill: {error}"),
                },
                Err(_) => "ERROR invalid byte".to_string(),
            },
            ["disk-bench", iterations] => match disk_bench(iterations) {
                Ok(value) => value,
                Err(error) => format!("ERROR disk benchmark: {error}"),
            },
            ["reboot"] => {
                writeln!(serial_out, "DENSEVM REBOOTING").unwrap();
                serial_out.flush().unwrap();
                reboot_guest()
            }
            ["entropy-add", value] => match reseed(value) {
                Ok(()) => {
                    prepared = true;
                    "RNG-RESEEDED".to_string()
                }
                Err(error) => format!("ERROR reseed: {error}"),
            },
            ["identity-set", value] => match identity_preparation_allowed(prepared) {
                Err(error) => format!("ERROR {error}"),
                Ok(()) => match set_identity(value) {
                    Ok(()) => match rotate_ssh_host_keys() {
                        Ok(()) => format!("IDENTITY-SET {value}"),
                        Err(error) => format!("ERROR SSH host key rotation: {error}"),
                    },
                    Err(error) => format!("ERROR identity set: {error}"),
                },
            },
            ["identity-read"] => match read_identity(prepared) {
                Ok(value) => value,
                Err(error) => format!("ERROR identity read: {error}"),
            },
            ["ssh-identity-read"] => match ssh_host_key_identity() {
                Ok(value) => value,
                Err(error) => format!("ERROR SSH identity read: {error}"),
            },
            ["ssh-offered-read"] => match ssh_offered_keys() {
                Ok(value) => value,
                Err(error) => format!("ERROR SSH offered keys: {error}"),
            },
            ["dhcp-identity-read"] => {
                "DHCP-IDENTITY UNKNOWN DHCP client identity is not exercised by this guest"
                    .to_string()
            }
            ["dhcp-identity-probe"] => match dhcp_identity_probe() {
                Ok(value) => value,
                Err(error) => format!("ERROR DHCP identity: {error}"),
            },
            ["vmgenid-reaction-read"] => match vmgenid_reaction_read() {
                Ok(value) => value,
                Err(error) => format!("ERROR VMGenID reaction: {error}"),
            },
            ["mac-read"] => {
                let mut address = None;
                for _ in 0..50 {
                    if let Ok(value) = fs::read_to_string("/sys/class/net/eth0/address") {
                        address = Some(value);
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
                match address {
                    Some(value) => format!("MAC {}", value.trim()),
                    None => "ERROR NIC did not appear".to_string(),
                }
            }
            _ => "ERROR unknown command".to_string(),
        };
        writeln!(serial_out, "DENSEVM {result}").unwrap();
        serial_out.flush().unwrap();
    }
}
