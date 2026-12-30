use crate::cli::{DivergenceContent, RtcClock};
use crate::identity::CloneIdentity;
use crate::metrics::{MemoryTotals, parse_ksm_stat, parse_smaps_for_path, parse_smaps_rollup};
use crate::qmp::Qmp;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const RAM_MIB: u64 = 256;
const QEMU_VM_OVERHEAD_MIB: u64 = 44;
const PROBE_MEMORY_RESERVE_MIB: u64 = 512;
const MIN_PROBE_MEM_AVAILABLE_KIB: u64 = 2 * 1024 * 1024;
const PROBE_DISK_PER_VM_MIB: u64 = 64;
const PROBE_DISK_RESERVE_MIB: u64 = 512;

fn required_probe_mem_available_kib(count: u32, vcpus: u8, ram_mib: u64) -> u64 {
    let vcpu_overhead_mib = 2 * u64::from(count) * u64::from(vcpus.saturating_sub(1)) * 64;
    let estimated_clone_budget_mib = u64::from(count) * (ram_mib + QEMU_VM_OVERHEAD_MIB)
        + vcpu_overhead_mib
        + PROBE_MEMORY_RESERVE_MIB;
    (estimated_clone_budget_mib * 1024).max(MIN_PROBE_MEM_AVAILABLE_KIB)
}

fn required_probe_disk_free_bytes(count: u32, ram_mib: u64) -> u64 {
    (u64::from(count) * PROBE_DISK_PER_VM_MIB + ram_mib + PROBE_DISK_RESERVE_MIB) * 1024 * 1024
}

fn parse_df_available_bytes(output: &str) -> Result<u64, String> {
    output
        .lines()
        .filter_map(|line| line.trim().parse::<u64>().ok())
        .next_back()
        .ok_or_else(|| "df did not report available disk bytes".into())
}

fn available_disk_bytes(path: &Path) -> Result<u64, String> {
    let mut existing_path = path;
    while !existing_path.exists() {
        existing_path = existing_path.parent().ok_or_else(|| {
            format!(
                "cannot find an existing parent for disk check: {}",
                path.display()
            )
        })?;
    }
    let output = Command::new("df")
        .args(["-B1", "--output=avail", "--"])
        .arg(existing_path)
        .output()
        .map_err(|error| format!("check available disk space: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "df failed to inspect {}: {}",
            path.display(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    parse_df_available_bytes(&String::from_utf8_lossy(&output.stdout))
}

fn decode_mountinfo_path(value: &str) -> PathBuf {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'\\'
            && index + 3 < bytes.len()
            && bytes[index + 1..index + 4]
                .iter()
                .all(|byte| (b'0'..=b'7').contains(byte))
        {
            let value = u16::from(bytes[index + 1] - b'0') * 64
                + u16::from(bytes[index + 2] - b'0') * 8
                + u16::from(bytes[index + 3] - b'0');
            decoded.push(value as u8);
            index += 4;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    PathBuf::from(String::from_utf8_lossy(&decoded).into_owned())
}

fn quota_option_enabled(option: &str) -> bool {
    !option.starts_with("no")
        && (option.contains("quota")
            || matches!(
                option,
                "uquota" | "gquota" | "pquota" | "uqnoenforce" | "gqnoenforce"
            ))
}

fn mountinfo_quota_entry(line: &str) -> Option<(PathBuf, bool)> {
    let (mount_fields, super_fields) = line.split_once(" - ")?;
    let mount_fields: Vec<_> = mount_fields.split_whitespace().collect();
    let super_fields: Vec<_> = super_fields.split_whitespace().collect();
    let mount_point = decode_mountinfo_path(mount_fields.get(4)?);
    let mount_options = mount_fields.get(5)?.split(',');
    let super_options = super_fields.get(2)?.split(',');
    let quota_enabled = mount_options.chain(super_options).any(quota_option_enabled);
    Some((mount_point, quota_enabled))
}

fn quota_enabled_for_path(path: &Path, mountinfo: &str) -> Result<bool, String> {
    mountinfo
        .lines()
        .filter_map(mountinfo_quota_entry)
        .filter(|(mount_point, _)| path.starts_with(mount_point))
        .max_by_key(|(mount_point, _)| mount_point.components().count())
        .map(|(_, enabled)| enabled)
        .ok_or_else(|| format!("cannot find the filesystem mount for {}", path.display()))
}

fn require_quota_preflight_support(path: &Path) -> Result<(), String> {
    let mut existing_path = path;
    while !existing_path.exists() {
        existing_path = existing_path.parent().ok_or_else(|| {
            format!(
                "cannot find an existing parent for quota check: {}",
                path.display()
            )
        })?;
    }
    let existing_path = fs::canonicalize(existing_path)
        .map_err(|error| format!("resolve output filesystem for quota check: {error}"))?;
    let mountinfo = fs::read_to_string("/proc/self/mountinfo")
        .map_err(|error| format!("read filesystem mount options for quota check: {error}"))?;
    check_quota_preflight_support(path, &existing_path, &mountinfo)
}

fn check_quota_preflight_support(
    requested_path: &Path,
    existing_path: &Path,
    mountinfo: &str,
) -> Result<(), String> {
    if quota_enabled_for_path(existing_path, mountinfo)? {
        return Err(format!(
            "output filesystem for {} has quota enforcement enabled, but DenseVM cannot measure the caller's remaining quota; use a filesystem without user, group, or project quotas",
            requested_path.display()
        ));
    }
    Ok(())
}

fn require_probe_disk_space(path: &Path, count: u32, ram_mib: u64) -> Result<(), String> {
    require_quota_preflight_support(path)?;
    let available = available_disk_bytes(path)?;
    let required = required_probe_disk_free_bytes(count, ram_mib);
    check_probe_disk_space(available, required, count, ram_mib)
}

fn check_probe_disk_space(
    available: u64,
    required: u64,
    count: u32,
    ram_mib: u64,
) -> Result<(), String> {
    if available < required {
        return Err(format!(
            "need {required} bytes free disk space for {count} VMs and {ram_mib} MiB guest RAM; found {available}"
        ));
    }
    Ok(())
}

fn validate_ram_mib(ram_mib: u64) -> Result<(), String> {
    if (64..=8192).contains(&ram_mib) && ram_mib.is_multiple_of(64) {
        Ok(())
    } else {
        Err("RAM must be a multiple of 64 MiB from 64 through 8192 MiB".into())
    }
}
const TEST_REGION_MIB: u32 = 32;
const TEST_REGION_PAGES: u32 = TEST_REGION_MIB * 256;
const ACTIVE_CPU_BURN_MS: u64 = 1500;

struct Vm {
    child: Child,
    qmp_path: PathBuf,
    serial_path: PathBuf,
    command: Vec<String>,
    login_stream: Option<UnixStream>,
}

impl Vm {
    fn pid(&self) -> u32 {
        self.child.id()
    }
    fn qmp(&self) -> Result<Qmp, String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match Qmp::connect(&self.qmp_path, Duration::from_secs(10)) {
                Ok(qmp) => return Ok(qmp),
                Err(error) if Instant::now() < deadline => {
                    let _ = error;
                    thread::sleep(Duration::from_millis(50));
                }
                Err(error) => return Err(error),
            }
        }
    }
    fn serial(&self) -> Result<Serial, String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match UnixStream::connect(&self.serial_path) {
                Ok(stream) => return Serial::new(stream),
                Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(50)),
                Err(error) => return Err(format!("serial connect: {error}")),
            }
        }
    }
}

impl Drop for Vm {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Serial {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Serial {
    fn new(stream: UnixStream) -> Result<Self, String> {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .map_err(|e| e.to_string())?;
        stream
            .set_write_timeout(Some(Duration::from_secs(2)))
            .map_err(|e| e.to_string())?;
        let writer = stream.try_clone().map_err(|e| e.to_string())?;
        Ok(Self {
            reader: BufReader::new(stream),
            writer,
        })
    }
    fn expect(&mut self, wanted: &str, timeout: Duration) -> Result<String, String> {
        let deadline = Instant::now() + timeout;
        loop {
            crate::interrupt::check()?;
            if Instant::now() >= deadline {
                return Err(format!("serial timeout waiting for {wanted}"));
            }
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => thread::sleep(Duration::from_millis(20)),
                Ok(_) => {
                    if let Some(result) = line.trim().strip_prefix("DENSEVM ") {
                        if result.starts_with(wanted) {
                            return Ok(result.to_string());
                        }
                        if result.starts_with("ERROR") {
                            return Err(result.to_string());
                        }
                    }
                }
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        || error.kind() == std::io::ErrorKind::TimedOut => {}
                Err(error) => return Err(format!("serial read: {error}")),
            }
        }
    }
    fn observe_raw(&mut self, wanted: &str, timeout: Duration) -> Result<bool, String> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            crate::interrupt::check()?;
            let mut line = String::new();
            match self.reader.read_line(&mut line) {
                Ok(0) => thread::sleep(Duration::from_millis(20)),
                Ok(_) if line.contains(wanted) => return Ok(true),
                Ok(_) => {}
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        || error.kind() == std::io::ErrorKind::TimedOut => {}
                Err(error) => return Err(format!("serial read: {error}")),
            }
        }
        Ok(false)
    }
    fn command(&mut self, command: &str, wanted: &str) -> Result<String, String> {
        self.send(command)?;
        self.expect(wanted, Duration::from_secs(12))
    }
    fn send(&mut self, command: &str) -> Result<(), String> {
        crate::interrupt::check()?;
        writeln!(self.writer, "{command}").map_err(|e| format!("serial write: {e}"))?;
        self.writer.flush().map_err(|e| e.to_string())?;
        Ok(())
    }
}

fn checked(command: &mut Command) -> Result<(), String> {
    let status = command
        .status()
        .map_err(|e| format!("spawn {:?}: {e}", command))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("command {:?} exited {status}", command))
    }
}

fn output(command: &mut Command) -> Result<String, String> {
    let result = command
        .output()
        .map_err(|e| format!("spawn {:?}: {e}", command))?;
    if !result.status.success() {
        return Err(format!(
            "command {:?} exited {}: {}",
            command,
            result.status,
            String::from_utf8_lossy(&result.stderr)
        ));
    }
    String::from_utf8(result.stdout).map_err(|e| e.to_string())
}

fn sha256(path: &Path) -> Result<String, String> {
    let result = output(Command::new("sha256sum").arg(path))?;
    result
        .split_whitespace()
        .next()
        .map(str::to_string)
        .ok_or_else(|| "empty sha256sum output".to_string())
}

fn kernel_provenance(
    path: &Path,
    override_requested: bool,
    require_bzimage: bool,
) -> Result<Value, String> {
    let bytes = fs::read(path)
        .map_err(|error| format!("read selected guest kernel {}: {error}", path.display()))?;
    let info = match parse_x86_bzimage(&bytes) {
        Ok(info) => Some(info),
        Err(error) if require_bzimage => return Err(error),
        Err(_) => None,
    };
    Ok(json!({
        "path": path,
        "image_description": output(Command::new("file").args(["--brief"]).arg(path))?.trim(),
        "release": info.as_ref().map(|info| info.release.as_str()),
        "version_string": info.as_ref().map(|info| info.version_string.as_str()),
        "protocol_version": info.as_ref().map(|info| info.protocol_version),
        "sha256": sha256(path)?,
        "override_requested": override_requested
    }))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct KernelImageInfo {
    release: String,
    version_string: String,
    protocol_version: u16,
}

fn parse_x86_bzimage(bytes: &[u8]) -> Result<KernelImageInfo, String> {
    const SETUP_SECTS_OFFSET: usize = 0x1f1;
    const HEADER_OFFSET: usize = 0x202;
    const PROTOCOL_OFFSET: usize = 0x206;
    const KERNEL_VERSION_POINTER_OFFSET: usize = 0x20e;
    const HEADER_BASE: usize = 0x200;
    if bytes.len() < KERNEL_VERSION_POINTER_OFFSET + 2 {
        return Err("truncated x86 boot-protocol header".into());
    }
    if bytes[HEADER_OFFSET..HEADER_OFFSET + 4] != *b"HdrS" {
        return Err("missing x86 boot-protocol HdrS magic".into());
    }
    let protocol_version = u16::from_le_bytes([bytes[PROTOCOL_OFFSET], bytes[PROTOCOL_OFFSET + 1]]);
    if protocol_version < 0x0200 {
        return Err(format!(
            "unsupported x86 boot protocol version 0x{protocol_version:04x}"
        ));
    }
    let setup_sects = if bytes[SETUP_SECTS_OFFSET] == 0 {
        4usize
    } else {
        usize::from(bytes[SETUP_SECTS_OFFSET])
    };
    let setup_bytes = setup_sects
        .checked_mul(512)
        .ok_or("x86 setup-area size overflow")?;
    let setup_end = HEADER_BASE
        .checked_add(setup_bytes)
        .ok_or("x86 setup-area end overflow")?;
    if bytes.len() < setup_end {
        return Err(format!(
            "truncated x86 setup area: need {setup_end} bytes, found {}",
            bytes.len()
        ));
    }
    let relative_pointer = usize::from(u16::from_le_bytes([
        bytes[KERNEL_VERSION_POINTER_OFFSET],
        bytes[KERNEL_VERSION_POINTER_OFFSET + 1],
    ]));
    if relative_pointer == 0 {
        return Err("x86 boot-protocol kernel_version pointer is zero".into());
    }
    if relative_pointer < KERNEL_VERSION_POINTER_OFFSET - HEADER_BASE + 2 {
        return Err(format!(
            "x86 kernel_version pointer 0x{relative_pointer:x} overlaps the boot-protocol header"
        ));
    }
    if relative_pointer >= setup_bytes {
        return Err(format!(
            "x86 kernel_version pointer 0x{relative_pointer:x} is outside the {setup_bytes}-byte setup area"
        ));
    }
    let version_start = HEADER_BASE
        .checked_add(relative_pointer)
        .ok_or("x86 kernel_version pointer overflow")?;
    let tail = &bytes[version_start..setup_end];
    let terminator = tail
        .iter()
        .position(|byte| *byte == 0)
        .ok_or("x86 kernel version string is not NUL-terminated inside the setup area")?;
    let version_string = std::str::from_utf8(&tail[..terminator])
        .map_err(|_| "x86 kernel version string is not valid UTF-8")?
        .trim()
        .to_owned();
    let release = version_string
        .split_whitespace()
        .next()
        .filter(|part| !part.is_empty())
        .ok_or("x86 kernel version string is empty")?
        .to_owned();
    Ok(KernelImageInfo {
        release,
        version_string,
        protocol_version,
    })
}

fn resolve_kernel_from_candidates<F>(
    expected_release: &str,
    candidates: &[PathBuf],
    mut read_image: F,
) -> Result<(PathBuf, KernelImageInfo), String>
where
    F: FnMut(&Path) -> Result<Vec<u8>, String>,
{
    let mut attempts = Vec::with_capacity(candidates.len());
    for path in candidates {
        match read_image(path) {
            Ok(bytes) => match parse_x86_bzimage(&bytes) {
                Ok(info) if info.release == expected_release => {
                    return Ok((path.clone(), info));
                }
                Ok(info) => attempts.push(format!(
                    "{}: observed release {:?}, expected {:?}",
                    path.display(),
                    info.release,
                    expected_release
                )),
                Err(error) => attempts.push(format!("{}: invalid image: {error}", path.display())),
            },
            Err(error) => attempts.push(format!("{}: unreadable: {error}", path.display())),
        }
    }
    Err(format!(
        "no matching Linux x86 bzImage for expected release {expected_release:?}; attempted paths and observed releases: {}",
        if attempts.is_empty() {
            "<none>".to_owned()
        } else {
            attempts.join("; ")
        }
    ))
}

fn expected_synthetic_module_release() -> Result<String, String> {
    let running_release = output(Command::new("uname").arg("-r"))?.trim().to_owned();
    if running_release.is_empty() {
        return Err("uname -r returned an empty release".into());
    }
    let mut module_releases = Vec::new();
    for module in ["failover", "net_failover", "virtio_net"] {
        let vermagic = output(Command::new("modinfo").args(["-F", "vermagic", module]))?;
        let release = vermagic
            .split_whitespace()
            .next()
            .ok_or_else(|| format!("modinfo returned empty vermagic for {module}"))?;
        module_releases.push((module, release.to_owned()));
    }
    let expected = &module_releases[0].1;
    if module_releases
        .iter()
        .any(|(_, release)| release != expected)
    {
        return Err(format!(
            "synthetic guest modules have inconsistent vermagic releases: {module_releases:?}"
        ));
    }
    if expected != &running_release {
        return Err(format!(
            "synthetic guest module release {:?} does not match running host kernel {:?}",
            expected, running_release
        ));
    }
    Ok(expected.clone())
}

fn resolve_synthetic_kernel(
    expected_release: &str,
    explicit_path: Option<&Path>,
) -> Result<(PathBuf, KernelImageInfo), String> {
    let candidates = synthetic_kernel_candidates(expected_release, explicit_path);
    resolve_kernel_from_candidates(expected_release, &candidates, |path| {
        fs::read(path).map_err(|error| error.to_string())
    })
}

fn synthetic_kernel_candidates(
    expected_release: &str,
    explicit_path: Option<&Path>,
) -> Vec<PathBuf> {
    match explicit_path {
        Some(path) => vec![path.to_path_buf()],
        None => vec![
            PathBuf::from(format!("/usr/lib/modules/{expected_release}/vmlinuz")),
            PathBuf::from(format!("/boot/vmlinuz-{expected_release}")),
            PathBuf::from("/boot/vmlinuz-linux"),
        ],
    }
}

fn build_initramfs(out: &Path) -> Result<PathBuf, String> {
    let root = out.join("initramfs-root");
    fs::create_dir_all(root.join("dev")).map_err(|e| e.to_string())?;
    fs::create_dir_all(root.join("modules")).map_err(|e| e.to_string())?;
    for module in ["failover", "net_failover", "virtio_net"] {
        let filename = output(Command::new("modinfo").args(["-F", "filename", module]))?;
        let source = Path::new(filename.trim());
        fs::copy(source, root.join(format!("modules/{module}.ko.zst")))
            .map_err(|e| format!("copy {module}: {e}"))?;
    }
    let guest = Path::new(env!("CARGO_MANIFEST_DIR")).join("experiments/cow-memory/guest-init.rs");
    checked(
        Command::new("rustc")
            .arg("--edition=2024")
            .arg("-C")
            .arg("target-feature=+crt-static")
            .arg("-C")
            .arg("panic=abort")
            .arg("-O")
            .arg(&guest)
            .arg("-o")
            .arg(root.join("init")),
    )?;
    // The agent uses /dev/vda as a raw scratch disk only when this file exists.
    File::create(root.join("densevm-raw-disk")).map_err(|e| e.to_string())?;
    let archive = out.join("initramfs.cpio");
    let mut process = Command::new("cpio")
        .args(["-o", "-H", "newc", "--quiet"])
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::from(
            File::create(&archive).map_err(|e| e.to_string())?,
        ))
        .spawn()
        .map_err(|e| e.to_string())?;
    process.stdin.take().unwrap().write_all(b"./dev\n./modules\n./modules/failover.ko.zst\n./modules/net_failover.ko.zst\n./modules/virtio_net.ko.zst\n./densevm-raw-disk\n./init\n").map_err(|e| e.to_string())?;
    let status = process.wait().map_err(|e| e.to_string())?;
    if !status.success() {
        return Err(format!("cpio exited {status}"));
    }
    Ok(archive)
}

enum RamBackend<'a> {
    Anonymous,
    File { path: &'a Path, source: bool },
}

struct GuestArtifacts {
    kernel: PathBuf,
    initramfs: PathBuf,
    disk: Option<PathBuf>,
    metadata: Value,
    netdev: Option<String>,
    merge: bool,
}

struct LaunchConfig<'a> {
    out: &'a Path,
    name: &'a str,
    disk: &'a Path,
    backend: RamBackend<'a>,
    guest: &'a GuestArtifacts,
    mac_at_boot: Option<&'a str>,
    incoming: bool,
    vcpus: u8,
    ram_mib: u64,
    tcg: bool,
    translation_trace: Option<(&'a Path, bool)>,
    rtc_clock: Option<RtcClock>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreparedGuestKind {
    Alpine,
    Debian,
}

impl PreparedGuestKind {
    fn from_metadata(metadata: &Value) -> Result<Self, String> {
        match metadata["kind"].as_str() {
            Some("alpine-ext4-v1") => Ok(Self::Alpine),
            Some("debian-ext4-v1") => Ok(Self::Debian),
            _ => Err("unsupported prepared guest kind".into()),
        }
    }

    /// The exact `services-read` reply that marks the distribution as ready.
    /// The agent's side is `services_reply` in experiments/cow-memory/guest-init.rs.
    fn expected_services(self) -> &'static str {
        match self {
            Self::Alpine => "SERVICES init=true syslogd=true crond=true getty=true",
            Self::Debian => "SERVICES systemd=true journald=true networkd=true getty=true",
        }
    }
}

fn prepare_guest(
    out: &Path,
    guest_dir: Option<&Path>,
    kernel_override: Option<&Path>,
) -> Result<GuestArtifacts, String> {
    if let Some(directory) = guest_dir {
        let directory = directory
            .canonicalize()
            .map_err(|e| format!("guest directory: {e}"))?;
        let metadata: Value = serde_json::from_slice(
            &fs::read(directory.join("metadata.json")).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
        PreparedGuestKind::from_metadata(&metadata)?;
        for (file, key) in [
            ("kernel", "kernel_sha256"),
            ("initramfs.cpio", "initramfs_sha256"),
            ("disk.qcow2", "disk_sha256"),
        ] {
            if metadata[key].as_str() != Some(sha256(&directory.join(file))?.as_str()) {
                return Err(format!("prepared guest {file} hash mismatch"));
            }
        }
        Ok(GuestArtifacts {
            kernel: directory.join("kernel"),
            initramfs: directory.join("initramfs.cpio"),
            disk: Some(directory.join("disk.qcow2")),
            metadata,
            netdev: None,
            merge: false,
        })
    } else {
        let kernel = kernel_override.ok_or("synthetic guest kernel was not preflighted")?;
        if !kernel.is_file() {
            return Err(format!(
                "guest kernel image does not exist: {}",
                kernel.display()
            ));
        }
        Ok(GuestArtifacts {
            kernel: kernel.to_path_buf(),
            initramfs: build_initramfs(out)?,
            disk: None,
            metadata: json!({"kind":"synthetic-initramfs"}),
            netdev: None,
            merge: false,
        })
    }
}

fn create_base(base: &Path, guest: &GuestArtifacts) -> Result<(), String> {
    if let Some(disk) = &guest.disk {
        checked(
            Command::new("qemu-img")
                .args(["convert", "-f", "qcow2", "-O", "qcow2"])
                .arg(disk)
                .arg(base),
        )
    } else {
        checked(
            Command::new("qemu-img")
                .args(["create", "-f", "qcow2"])
                .arg(base)
                .arg("64M"),
        )
    }
}

fn login_prompt(stream: &mut UnixStream) -> Result<bool, String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    let mut bytes = [0u8; 1024];
    let mut text = String::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline && text.len() < 4096 {
        crate::interrupt::check()?;
        match stream.read(&mut bytes) {
            Ok(0) => break,
            Ok(n) => {
                text.push_str(&String::from_utf8_lossy(&bytes[..n]));
                if text.contains("login:") {
                    return Ok(true);
                }
            }
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.kind() == std::io::ErrorKind::TimedOut => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Err(format!(
        "serial login prompt not observed; captured {text:?}"
    ))
}

// Keep probe parsing and preflight tests next to their helpers; this module
// intentionally precedes the long-running QEMU experiment implementation.
#[cfg(test)]
#[allow(clippy::items_after_test_module)]
mod login_tests {
    use super::*;

    #[test]
    fn accepts_only_supported_guest_ram_sizes() {
        assert!(validate_ram_mib(64).is_ok());
        assert!(validate_ram_mib(256).is_ok());
        assert!(validate_ram_mib(8192).is_ok());
        for invalid in [0, 63, 65, 8193] {
            assert!(validate_ram_mib(invalid).is_err());
        }
    }

    #[test]
    fn probe_memory_preflight_includes_per_vm_overhead_and_reserve() {
        assert_eq!(required_probe_mem_available_kib(2, 1, 128), 2 * 1024 * 1024);
        assert_eq!(required_probe_mem_available_kib(16, 1, 128), 3_342_336);
        assert_eq!(required_probe_mem_available_kib(32, 1, 128), 6_160_384);
        assert_eq!(required_probe_mem_available_kib(2, 2, 128), 2 * 1024 * 1024);
    }

    #[test]
    fn probe_disk_preflight_scales_with_guest_count_and_ram() {
        assert_eq!(required_probe_disk_free_bytes(2, 128), 805_306_368);
        assert_eq!(required_probe_disk_free_bytes(16, 128), 1_744_830_464);
    }

    #[test]
    fn probe_disk_preflight_allows_exact_budget_and_refuses_one_byte_short() {
        let required = required_probe_disk_free_bytes(2, 128);
        assert!(check_probe_disk_space(required, required, 2, 128).is_ok());
        assert_eq!(
            check_probe_disk_space(required - 1, required, 2, 128),
            Err(format!(
                "need {required} bytes free disk space for 2 VMs and 128 MiB guest RAM; found {}",
                required - 1
            ))
        );
    }

    #[test]
    fn disk_preflight_detects_the_deepest_quota_mount_and_decodes_escaped_paths() {
        let mountinfo = concat!(
            "1 0 8:1 / / rw,relatime - ext4 /dev/root rw,relatime\n",
            "2 1 0:32 / /tmp rw,nosuid,nodev,usrquota - tmpfs tmpfs rw,size=8G\n",
            "3 1 8:2 / /home rw,relatime - ext4 /dev/home rw,relatime\n",
            "4 1 8:3 / /mnt/test\\040home rw,relatime - ext4 /dev/data rw,prjquota\n",
        );
        assert_eq!(
            quota_enabled_for_path(Path::new("/tmp/densevm/output"), mountinfo),
            Ok(true)
        );
        assert_eq!(
            quota_enabled_for_path(Path::new("/home/densevm/output"), mountinfo),
            Ok(false)
        );
        assert_eq!(
            quota_enabled_for_path(Path::new("/mnt/test home/output"), mountinfo),
            Ok(true)
        );
        assert!(
            check_quota_preflight_support(
                Path::new("/tmp/densevm/output"),
                Path::new("/tmp"),
                mountinfo
            )
            .is_err()
        );
        assert!(
            check_quota_preflight_support(
                Path::new("/home/densevm/output"),
                Path::new("/home"),
                mountinfo
            )
            .is_ok()
        );
    }

    #[test]
    fn parses_available_bytes_from_df_output_and_rejects_missing_values() {
        assert_eq!(
            parse_df_available_bytes("Avail\n123456789\n"),
            Ok(123_456_789)
        );
        assert!(parse_df_available_bytes("Avail\nunknown\n").is_err());
    }

    #[test]
    fn disk_preflight_resolves_the_existing_parent_of_a_new_output_path() {
        let output = std::env::temp_dir()
            .join(format!("densevm-disk-preflight-{}", std::process::id()))
            .join("not-created-yet");
        assert!(available_disk_bytes(&output).unwrap() > 0);
    }

    fn fake_bzimage(version: &str, pointer: u16, setup_sects: u8) -> Vec<u8> {
        let setup_sects = if setup_sects == 0 { 4 } else { setup_sects };
        let setup_end = 0x200 + usize::from(setup_sects) * 512;
        let mut bytes = vec![0; setup_end];
        bytes[0x1f1] = setup_sects;
        bytes[0x202..0x206].copy_from_slice(b"HdrS");
        bytes[0x206..0x208].copy_from_slice(&0x020f_u16.to_le_bytes());
        bytes[0x20e..0x210].copy_from_slice(&pointer.to_le_bytes());
        if pointer >= 0x10 {
            let start = 0x200 + usize::from(pointer);
            let encoded = version.as_bytes();
            if start + encoded.len() < bytes.len() {
                bytes[start..start + encoded.len()].copy_from_slice(encoded);
                bytes[start + encoded.len()] = 0;
            }
        }
        bytes
    }

    #[test]
    fn parses_exact_linux_x86_bzimage_release() {
        let bytes = fake_bzimage("6.18.68-1-lts (test build)", 0x100, 4);
        let parsed = parse_x86_bzimage(&bytes).unwrap();
        assert_eq!(parsed.release, "6.18.68-1-lts");
        assert_eq!(parsed.version_string, "6.18.68-1-lts (test build)");
        assert_eq!(parsed.protocol_version, 0x020f);
    }

    #[test]
    fn rejects_truncated_or_malformed_x86_kernel_headers() {
        assert!(
            parse_x86_bzimage(&[0; 0x20f])
                .unwrap_err()
                .contains("truncated")
        );
        let mut malformed = fake_bzimage("6.18.68", 0x100, 4);
        malformed[0x202..0x206].copy_from_slice(b"Bad!");
        assert!(parse_x86_bzimage(&malformed).unwrap_err().contains("HdrS"));
        let mut short_setup = fake_bzimage("6.18.68", 0x100, 4);
        short_setup.truncate(0x400);
        assert!(
            parse_x86_bzimage(&short_setup)
                .unwrap_err()
                .contains("setup area")
        );
    }

    #[test]
    fn rejects_zero_and_out_of_range_kernel_version_pointers() {
        let zero = fake_bzimage("6.18.68", 0, 4);
        assert!(
            parse_x86_bzimage(&zero)
                .unwrap_err()
                .contains("pointer is zero")
        );
        let outside = fake_bzimage("6.18.68", 0x0800, 4);
        assert!(parse_x86_bzimage(&outside).unwrap_err().contains("outside"));
        let overlaps_header = fake_bzimage("6.18.68", 0x08, 4);
        assert!(
            parse_x86_bzimage(&overlaps_header)
                .unwrap_err()
                .contains("overlaps the boot-protocol header")
        );
    }

    #[test]
    fn requires_nul_terminated_kernel_version_inside_setup_area() {
        let mut bytes = fake_bzimage("", 0x100, 4);
        let start = 0x300;
        bytes[start..].fill(b'x');
        assert!(
            parse_x86_bzimage(&bytes)
                .unwrap_err()
                .contains("not NUL-terminated")
        );
    }

    #[test]
    fn kernel_candidate_resolution_falls_back_in_order_and_requires_exact_release() {
        let first = PathBuf::from("/candidate/first");
        let second = PathBuf::from("/candidate/second");
        let mut images = std::collections::HashMap::new();
        images.insert(first.clone(), fake_bzimage("6.18.68-1-lts-extra", 0x100, 4));
        images.insert(
            second.clone(),
            fake_bzimage("6.18.68-1-lts (matched)", 0x100, 4),
        );
        let (selected, info) = resolve_kernel_from_candidates(
            "6.18.68-1-lts",
            &[first.clone(), second.clone()],
            |path| {
                images
                    .get(path)
                    .cloned()
                    .ok_or_else(|| "missing fixture".to_owned())
            },
        )
        .unwrap();
        assert_eq!(selected, second);
        assert_eq!(info.release, "6.18.68-1-lts");

        let error =
            resolve_kernel_from_candidates("6.18.68-1-lts", std::slice::from_ref(&first), |path| {
                images
                    .get(path)
                    .cloned()
                    .ok_or_else(|| "missing fixture".to_owned())
            })
            .unwrap_err();
        assert!(error.contains("expected release \"6.18.68-1-lts\""));
        assert!(error.contains("observed release \"6.18.68-1-lts-extra\""));
        assert!(error.contains("/candidate/first"));
    }

    #[test]
    fn uses_documented_default_kernel_candidate_order_and_explicit_path_alone() {
        assert_eq!(
            synthetic_kernel_candidates("6.18.68-1-lts", None),
            vec![
                PathBuf::from("/usr/lib/modules/6.18.68-1-lts/vmlinuz"),
                PathBuf::from("/boot/vmlinuz-6.18.68-1-lts"),
                PathBuf::from("/boot/vmlinuz-linux"),
            ]
        );
        assert_eq!(
            synthetic_kernel_candidates("6.18.68-1-lts", Some(Path::new("/tmp/custom-kernel"))),
            vec![PathBuf::from("/tmp/custom-kernel")]
        );
    }

    #[test]
    fn kernel_provenance_records_parsed_release_path_hash_and_override_flag() {
        let nonce = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "densevm-kernel-provenance-{}-{nonce}",
            std::process::id()
        ));
        fs::write(
            &path,
            fake_bzimage("6.18.68-1-lts (baseline fixture)", 0x100, 4),
        )
        .unwrap();
        let provenance = kernel_provenance(&path, false, true).unwrap();
        assert_eq!(provenance["path"], path.to_string_lossy().as_ref());
        assert_eq!(provenance["release"], "6.18.68-1-lts");
        assert_eq!(
            provenance["version_string"],
            "6.18.68-1-lts (baseline fixture)"
        );
        assert_eq!(provenance["protocol_version"], 0x020f);
        assert_eq!(provenance["sha256"], sha256(&path).unwrap());
        assert_eq!(provenance["override_requested"], false);
        let _ = fs::remove_file(path);
    }

    #[test]
    fn rtc_pause_classifier_recognizes_delayed_delivery() {
        let samples = vec![
            RtcPauseSample {
                elapsed_ms: 0,
                state: Some("armed".into()),
                guest_epoch_seconds: Some(104),
                rtc_time_of_day: Some("00:01:44".into()),
                alarm_time_of_day: Some("00:01:45".into()),
                qmp_status: Some("running".into()),
                interrupt_count: Some(7),
                alarm_enabled: Some(true),
                alarm_pending: Some(false),
                alarm_events: Some(0),
                alarm_flags: Some(0),
            },
            RtcPauseSample {
                elapsed_ms: 1_000,
                state: Some("fired".into()),
                guest_epoch_seconds: Some(106),
                rtc_time_of_day: Some("00:01:46".into()),
                alarm_time_of_day: Some("00:01:45".into()),
                qmp_status: Some("running".into()),
                interrupt_count: Some(8),
                alarm_enabled: Some(false),
                alarm_pending: Some(false),
                alarm_events: Some(1),
                alarm_flags: Some(160),
            },
        ];
        assert_eq!(
            classify_rtc_pause(Some(100), Some(105), Some(7), Some("00:01:40"), &samples).0,
            "delivered"
        );
    }

    #[test]
    fn rtc_pause_classifier_reports_stopped_guest_clock_before_deadline() {
        let samples = vec![RtcPauseSample {
            elapsed_ms: 12_000,
            state: Some("armed".into()),
            guest_epoch_seconds: Some(100),
            rtc_time_of_day: Some("00:01:40".into()),
            alarm_time_of_day: Some("00:01:45".into()),
            qmp_status: Some("running".into()),
            interrupt_count: Some(4),
            alarm_enabled: Some(true),
            alarm_pending: Some(false),
            alarm_events: Some(0),
            alarm_flags: Some(0),
        }];
        assert_eq!(
            classify_rtc_pause(Some(100), Some(105), Some(4), Some("00:01:40"), &samples),
            (
                "deadline_not_reached",
                "guest RTC did not advance during the observation window"
            )
        );
    }

    #[test]
    fn rtc_pause_classifier_reports_passed_deadline_without_delivery() {
        let samples = vec![RtcPauseSample {
            elapsed_ms: 12_000,
            state: Some("armed".into()),
            guest_epoch_seconds: Some(110),
            rtc_time_of_day: Some("00:01:50".into()),
            alarm_time_of_day: Some("00:01:45".into()),
            qmp_status: Some("running".into()),
            interrupt_count: Some(4),
            alarm_enabled: Some(true),
            alarm_pending: Some(false),
            alarm_events: Some(0),
            alarm_flags: Some(0),
        }];
        assert_eq!(
            classify_rtc_pause(Some(100), Some(105), Some(4), Some("00:01:40"), &samples).0,
            "passed_without_observed_delivery"
        );
    }

    #[test]
    fn rtc_pause_classifier_keeps_missing_counters_unknown() {
        let reading = parse_rtc_pause_reading(
            "RTC-ALARM-STATE events=UNKNOWN flags=UNKNOWN rtc_epoch_seconds=110 alarm_IRQ=yes alrm_pending=no rtc_interrupt_count=UNKNOWN",
        )
        .unwrap();
        assert_eq!(reading.interrupt_count, None);
        assert_eq!(reading.alarm_events, None);
        let sample = RtcPauseSample {
            elapsed_ms: 12_000,
            state: reading.state,
            guest_epoch_seconds: reading.guest_epoch_seconds,
            rtc_time_of_day: reading.rtc_time_of_day,
            alarm_time_of_day: reading.alarm_time_of_day,
            qmp_status: Some("running".into()),
            interrupt_count: reading.interrupt_count,
            alarm_enabled: reading.alarm_enabled,
            alarm_pending: reading.alarm_pending,
            alarm_events: reading.alarm_events,
            alarm_flags: reading.alarm_flags,
        };
        assert_eq!(
            classify_rtc_pause(Some(100), Some(105), None, Some("00:01:40"), &[sample]).0,
            "inconclusive"
        );
    }

    #[test]
    fn rtc_pause_classifier_uses_time_of_day_when_guest_epoch_is_missing() {
        let before_deadline = RtcPauseSample {
            elapsed_ms: 0,
            state: Some("armed".into()),
            guest_epoch_seconds: None,
            rtc_time_of_day: Some("23:59:59".into()),
            alarm_time_of_day: Some("00:00:04".into()),
            qmp_status: Some("running".into()),
            interrupt_count: Some(7),
            alarm_enabled: Some(true),
            alarm_pending: Some(false),
            alarm_events: Some(0),
            alarm_flags: Some(0),
        };
        let after_deadline = RtcPauseSample {
            elapsed_ms: 12_000,
            state: Some("armed".into()),
            guest_epoch_seconds: None,
            rtc_time_of_day: Some("00:00:08".into()),
            alarm_time_of_day: Some("00:00:04".into()),
            qmp_status: Some("running".into()),
            interrupt_count: Some(300),
            alarm_enabled: Some(true),
            alarm_pending: Some(false),
            alarm_events: Some(0),
            alarm_flags: Some(0),
        };
        assert_eq!(
            classify_rtc_pause(
                Some(86_399),
                Some(86_404),
                Some(7),
                Some("23:59:59"),
                &[before_deadline, after_deadline]
            ),
            (
                "passed_without_observed_delivery",
                "guest RTC passed the deadline, the alarm worker remained armed, and no alarm is pending"
            )
        );
    }

    #[test]
    fn rtc_pause_classifier_does_not_treat_periodic_rtc_interrupts_as_alarm_delivery() {
        let sample = RtcPauseSample {
            elapsed_ms: 12_000,
            state: Some("armed".into()),
            guest_epoch_seconds: Some(110),
            rtc_time_of_day: Some("00:01:50".into()),
            alarm_time_of_day: Some("00:01:45".into()),
            qmp_status: Some("running".into()),
            interrupt_count: Some(8),
            alarm_enabled: Some(true),
            alarm_pending: Some(false),
            alarm_events: Some(0),
            alarm_flags: Some(0),
        };
        assert_eq!(
            classify_rtc_pause(Some(100), Some(105), Some(7), Some("00:01:40"), &[sample]),
            (
                "passed_without_observed_delivery",
                "guest RTC passed the deadline, the alarm worker remained armed, and no alarm is pending"
            )
        );
    }

    #[test]
    #[ignore = "requires modinfo data for modules matching the running host kernel release"]
    fn all_mismatched_kernel_candidates_fail_before_output_creation() {
        let nonce = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("densevm-bad-kernel-{}-{nonce}", std::process::id()));
        let kernel = root.with_extension("bzimage");
        let out = root.with_extension("out");
        fs::write(&kernel, fake_bzimage("6.18.68-1-lts-suffix", 0x100, 4)).unwrap();
        let before_ksm = crate::inspect::ksm_status().ok();
        let options = ProbeOptions {
            count: 2,
            ram_mib: RAM_MIB,
            vcpus: 1,
            ksm: true,
            divergence_pages: 0,
            park_idle: false,
            sibling_timer_isolation: false,
            divergence_all: false,
            divergence_content: DivergenceContent::Random,
            settle_secs: 0,
            guest_dir: None,
            kernel: Some(&kernel),
            range: false,
            skip_guest_oom: true,
            dhcp_identity: false,
            ssh_offered_keys: false,
            vcpu_register_state: false,
            lapic_tpr_state: false,
            nmi_isolation: false,
            maskable_interrupt_isolation: false,
            tsc_aux_state: false,
            rtc_alarm: false,
            rtc_pause_diagnostic: false,
            rtc_clock: None,
        };
        let error = run_options(&out, options).unwrap_err();
        assert!(error.contains("no matching Linux x86 bzImage"));
        assert!(error.contains(kernel.to_str().unwrap()));
        assert!(!out.exists());
        assert_eq!(crate::inspect::ksm_status().ok(), before_ksm);
        let _ = fs::remove_file(kernel);
    }

    #[test]
    fn random_divergence_keeps_the_original_agent_commands() {
        let random = DivergenceContent::Random;
        assert_eq!(
            divergence_command(random, 2048, CLONE_A_MARKER),
            "ram-random-pages 2048 165"
        );
        assert_eq!(
            sibling_divergence_commands(random, 2048, 166),
            ["ram-random-pages 2048 166"]
        );
    }

    #[test]
    fn shared_divergence_uses_one_marker_then_identifies_each_sibling() {
        let shared = DivergenceContent::Shared;
        assert_eq!(
            divergence_command(shared, 2048, CLONE_A_MARKER),
            "ram-shared-pages 2048 165"
        );
        assert_eq!(
            sibling_divergence_commands(shared, 2048, 169),
            ["ram-shared-pages 2048 165", "ram-write-pages 1 169"]
        );
        // Zero requested divergence must not dirty the marker page.
        assert_eq!(
            sibling_divergence_commands(shared, 0, 169),
            ["ram-shared-pages 0 165", "ram-write-pages 0 169"]
        );
    }

    #[test]
    fn prepared_guest_kinds_have_their_own_service_checks() {
        let alpine = PreparedGuestKind::from_metadata(&json!({"kind":"alpine-ext4-v1"})).unwrap();
        assert_eq!(alpine, PreparedGuestKind::Alpine);
        assert_eq!(
            alpine.expected_services(),
            "SERVICES init=true syslogd=true crond=true getty=true"
        );
        let debian = PreparedGuestKind::from_metadata(&json!({"kind":"debian-ext4-v1"})).unwrap();
        assert_eq!(debian, PreparedGuestKind::Debian);
        assert_eq!(
            debian.expected_services(),
            "SERVICES systemd=true journald=true networkd=true getty=true"
        );
    }

    #[test]
    fn rejects_unknown_prepared_guest_kinds() {
        for metadata in [
            json!({"kind":"debian-ext4-v2"}),
            json!({"kind":"synthetic-initramfs"}),
            json!({"kind":null}),
            json!({}),
        ] {
            assert_eq!(
                PreparedGuestKind::from_metadata(&metadata).unwrap_err(),
                "unsupported prepared guest kind"
            );
        }
    }

    #[test]
    fn rejects_missing_synthetic_kernel_override_before_boot() {
        let error = prepare_guest(
            Path::new("/tmp/densevm-kernel-override-test"),
            None,
            Some(Path::new("/tmp/densevm-missing-kernel-image")),
        )
        .err()
        .unwrap();
        assert!(error.contains("guest kernel image does not exist"));
    }
    use std::os::unix::net::UnixListener;
    use std::time::SystemTime;

    fn scripted_qmp(script: Vec<(&'static str, Value)>) -> (Qmp, thread::JoinHandle<()>, PathBuf) {
        let stamp = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "densevm-qmp-test-{}-{stamp}.sock",
            std::process::id()
        ));
        let listener = UnixListener::bind(&path).unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"{\"QMP\":{\"version\":{}}}\n").unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let handshake: Value = serde_json::from_str(&line).unwrap();
            assert_eq!(handshake["execute"], "qmp_capabilities");
            let reply = json!({"return":{},"id":handshake["id"]});
            stream.write_all(format!("{reply}\n").as_bytes()).unwrap();
            for (command, mut reply) in script {
                line.clear();
                reader.read_line(&mut line).unwrap();
                let request: Value = serde_json::from_str(&line).unwrap();
                assert_eq!(request["execute"], command);
                reply["id"] = request["id"].clone();
                stream.write_all(format!("{reply}\n").as_bytes()).unwrap();
            }
        });
        let qmp = Qmp::connect(&path, Duration::from_secs(2)).unwrap();
        (qmp, server, path)
    }

    #[test]
    fn accepts_a_prompt_split_across_many_serial_reads() {
        let (mut client, mut server) = UnixStream::pair().unwrap();
        let writer = thread::spawn(move || {
            for byte in b"\r\nWelcome to Linux\r\nhost login:" {
                if server.write_all(&[*byte]).is_err() {
                    break;
                }
                thread::sleep(Duration::from_millis(2));
            }
        });
        let result = login_prompt(&mut client);
        drop(client);
        writer.join().unwrap();
        assert!(result.unwrap());
    }

    #[test]
    fn converts_scheduler_ticks_to_single_core_cpu_percent() {
        assert_eq!(cpu_ticks_as_percent_of_one_core(100, 1000, 100), 100.0);
        assert_eq!(cpu_ticks_as_percent_of_one_core(50, 1000, 100), 50.0);
        assert_eq!(cpu_ticks_as_percent_of_one_core(100, 0, 100), 0.0);
        assert_eq!(cpu_ticks_as_percent_of_one_core(100, 1000, 0), 0.0);
    }

    #[test]
    fn summarizes_translation_events_within_a_log_phase() {
        let trace = "translate_block pc:0x10\ntranslate_block pc:0x10\n";
        let phase = summarize_translation_phase(trace, 0, trace.len() as u64).unwrap();
        assert_eq!(phase["status"], "recorded");
        assert_eq!(phase["translation_block_events"], 2);
        assert_eq!(phase["guest_pcs_seen_multiple_times"], 1);
    }

    #[test]
    fn reports_translation_phases_without_events() {
        let phase = summarize_translation_phase("", 0, 0).unwrap();
        assert_eq!(phase["status"], "no_translation_events");
        assert_eq!(phase["log_bytes"], 0);
    }

    #[test]
    fn rejects_translation_phase_boundaries_outside_the_log() {
        assert!(summarize_translation_phase("trace", 0, 6).is_err());
        assert!(summarize_translation_phase("trace", 4, 2).is_err());
    }

    #[test]
    fn parses_x86_general_purpose_registers_from_qemu_monitor_output() {
        let registers = parse_qemu_gprs(
            "CPU#0\nRAX=00000000000000aa RBX=00000000000000bb RCX=00000000000000cc\nR8 = 0x8 R9=0000000000000009\nRIP=ffffffff81000000 RFLAGS=00000246",
        )
        .unwrap();
        assert_eq!(registers["CPU#0:RAX"], 0xaa);
        assert_eq!(registers["CPU#0:RBX"], 0xbb);
        assert_eq!(registers["CPU#0:RCX"], 0xcc);
        assert_eq!(registers["CPU#0:R8"], 0x8);
        assert_eq!(registers["CPU#0:R9"], 0x9);
        assert!(!registers.contains_key("RIP"));
        assert!(parse_qemu_gprs("no register dump").is_err());
    }

    #[test]
    fn parses_general_registers_separately_for_every_monitor_cpu() {
        let output = "CPU#0\nRAX=00000000000000aa RBX=00000000000000bb\nCPU#1\nRAX=0000000000000011 RBX=0000000000000022\n";
        let registers = parse_qemu_gprs(output).unwrap();
        assert_eq!(registers["CPU#0:RAX"], 0xaa);
        assert_eq!(registers["CPU#0:RBX"], 0xbb);
        assert_eq!(registers["CPU#1:RAX"], 0x11);
        assert_eq!(registers["CPU#1:RBX"], 0x22);
        assert_eq!(
            parse_qemu_monitor_cpu_indexes(output, 2).unwrap(),
            vec![0, 1]
        );
        assert!(parse_qemu_monitor_cpu_indexes("CPU#0\nRAX=1\n", 2).is_err());
        assert!(parse_qemu_monitor_cpu_indexes("CPU#0\nRAX=1\nCPU#0\nRAX=2\n", 2).is_err());
    }

    #[test]
    fn parses_control_registers_and_efer_separately_for_every_monitor_cpu() {
        let output = "CPU#0\nCR0=80050033 CR2=0000000000001000 CR3=0000000000200003 CR4=00f70ef0\nEFER=0000000000000d01\nCPU#1\nCR0=80050033 CR2=0000000000002000 CR3=0000000000300003 CR4=00f70ef0\nEFER=0000000000000d01\n";

        let registers = parse_qemu_control_registers(output).unwrap();

        assert_eq!(registers["CPU#0:CR0"], 0x8005_0033);
        assert_eq!(registers["CPU#0:CR2"], 0x1000);
        assert_eq!(registers["CPU#0:CR3"], 0x200003);
        assert_eq!(registers["CPU#0:CR4"], 0x00f7_0ef0);
        assert_eq!(registers["CPU#0:EFER"], 0x0d01);
        assert_eq!(registers["CPU#1:CR2"], 0x2000);
        assert_eq!(registers["CPU#1:CR3"], 0x300003);
    }

    #[test]
    fn rejects_incomplete_control_register_snapshots() {
        assert!(
            parse_qemu_control_registers("CPU#0\nCR0=80050033 CR2=0 CR3=200003 CR4=f70ef0\n")
                .is_err()
        );
        assert!(parse_qemu_control_registers("no register dump").is_err());
    }

    #[test]
    fn validates_live_vcpu_topology_from_qmp() {
        let cpus = json!([
            {"cpu-index": 0, "thread-id": 101},
            {"cpu-index": 1, "thread-id": 102}
        ]);
        assert_eq!(parse_qemu_vcpu_indexes(&cpus, 2).unwrap(), vec![0, 1]);
        assert!(parse_qemu_vcpu_indexes(&cpus, 1).is_err());
        assert!(parse_qemu_vcpu_indexes(&json!([{"cpu-index": 0}, {"cpu-index": 0}]), 2).is_err());
        assert!(parse_qemu_vcpu_indexes(&json!([{"thread-id": 101}]), 1).is_err());
        assert!(parse_qemu_vcpu_indexes(&json!({"cpu-index": 0}), 1).is_err());
    }

    #[test]
    fn rejects_output_directories_that_make_qemu_sockets_too_long() {
        let long_output = Path::new("/tmp").join("d".repeat(96));
        let error = validate_output_socket_paths(&long_output, 2, true).unwrap_err();
        assert!(error.contains("Unix socket path"));
        assert!(validate_output_socket_paths(Path::new("/tmp/dv"), 32, true).is_ok());
    }

    #[test]
    fn parses_privilege_level_for_each_qemu_cpu_block() {
        let output = "CPU#0\nRIP=1 RFL=2 CPL=0 II=0\nCPU#1\nRIP=2 RFL=2 CPL=3 II=0\n";
        assert_eq!(
            parse_qemu_cpls_by_cpu(output).unwrap(),
            std::collections::BTreeMap::from([(0, 0), (1, 3)])
        );
    }

    #[test]
    fn selects_expected_user_segment_base_from_any_vcpu() {
        let output = "CPU#0\nRIP=1 RFL=2 CPL=0 II=0\nGS =0000 0000000000001111 ffffffff 00c00100\nCPU#1\nRIP=2 RFL=2 CPL=3 II=0\nGS =0000 0000000011110000 ffffffff 00c00100\n";
        assert_eq!(
            parse_qemu_user_segment_base(output, "GS", 0x1111_0000).unwrap(),
            (1, 0x1111_0000)
        );
    }

    #[test]
    fn parses_qemu_segment_base_from_info_registers() {
        let output = "CPU#0\nGS =0000 0000000000012345 ffffffff 00c00100\n";
        assert_eq!(parse_qemu_segment_base(output, "GS").unwrap(), 0x12345);
        assert!(parse_qemu_segment_base(output, "FS").is_err());
    }

    #[test]
    fn parses_rtc_alarm_interrupt_reply() {
        assert_eq!(
            parse_rtc_alarm_reply("RTC-ALARM-FIRED events=1 flags=160").unwrap(),
            (1, 160)
        );
        assert!(parse_rtc_alarm_reply("RTC-ALARM-FIRED events=no flags=32").is_err());
        assert!(parse_rtc_alarm_reply("RTC-ALARM-TIMEOUT").is_err());
    }

    #[test]
    fn qemu_register_snapshot_preserves_the_full_monitor_text() {
        let monitor_text = "CPU#0\nRAX=00000000000000aa CR0=0000000080010033\n";
        let (mut qmp, server, path) = scripted_qmp(vec![(
            "human-monitor-command",
            json!({"return":monitor_text}),
        )]);
        let (registers, captured_text) = qemu_register_snapshot(&mut qmp, 1).unwrap();
        assert_eq!(registers["CPU#0:RAX"], 0xaa);
        assert_eq!(captured_text, monitor_text);
        server.join().unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn qemu_lapic_snapshot_preserves_monitor_text() {
        let monitor_text = "dumping local APIC state for CPU 1\nTPR 0x0\nLVT Timer: masked\n";
        let (mut qmp, server, path) = scripted_qmp(vec![(
            "human-monitor-command",
            json!({"return":monitor_text}),
        )]);
        assert_eq!(qemu_lapic_snapshot(&mut qmp, 1).unwrap(), monitor_text);
        server.join().unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn parses_task_priority_from_qemu_lapic_output() {
        assert_eq!(parse_qemu_lapic_tpr("APR 0x00 TPR 0x20 DFR 0x0f"), Ok(0x20));
        assert!(parse_qemu_lapic_tpr("APIC ID 0\nISR (none)").is_err());
        assert!(parse_qemu_lapic_tpr("TPR 0xnothex").is_err());
    }

    #[test]
    fn parses_guest_tsc_aux_readbacks_for_the_requested_cpu() {
        assert_eq!(
            parse_guest_tsc_aux("TSC-AUX cpu=1 value=0xabcdef01", 1),
            Ok(0xabcdef01)
        );
        assert!(parse_guest_tsc_aux("TSC-AUX cpu=0 value=0x1", 1).is_err());
        assert!(parse_guest_tsc_aux("TSC-AUX cpu=1 value=invalid", 1).is_err());
    }

    #[test]
    fn parses_pending_lapic_interrupt_bitmaps() {
        assert_eq!(parse_qemu_lapic_irr_pending("IRR (none)"), Ok(false));
        assert_eq!(
            parse_qemu_lapic_irr_pending("IRR 0x00000000 0x00000000"),
            Ok(false)
        );
        assert_eq!(
            parse_qemu_lapic_irr_pending("IRR 0x00000010 0x00000000"),
            Ok(true)
        );
        assert_eq!(
            parse_qemu_lapic_irr_pending("IRR[0x00]=0x00000010"),
            Ok(true)
        );
        assert!(parse_qemu_lapic_irr_pending("ISR (none)").is_err());
        assert_eq!(parse_qemu_lapic_isr_pending("ISR (none)"), Ok(false));
        assert_eq!(
            parse_qemu_lapic_isr_pending("ISR 0x00000000 0x00000004"),
            Ok(true)
        );
        assert_eq!(
            parse_qemu_lapic_isr_pending("ISR[0x00]=0x00000000"),
            Ok(false)
        );
    }

    #[test]
    fn parses_pending_ioapic_interrupt_bitmaps_from_info_pic() {
        assert_eq!(
            parse_qemu_ioapic_irr_pending("ioapic0:\n IRR (none)\n Remote IRR (none)\n"),
            Ok(false)
        );
        assert_eq!(
            parse_qemu_ioapic_irr_pending("ioapic0:\n IRR 0x00000010\n"),
            Ok(true)
        );
        assert!(parse_qemu_ioapic_irr_pending("pic0: irr=00\n").is_err());
    }

    #[test]
    fn selects_distinct_low_priority_task_priorities() {
        let (a, b) = choose_lapic_tpr_targets(0x10, 0x10).unwrap();
        assert_eq!((a, b), (0x11, 0x12));
        assert_eq!(choose_lapic_tpr_targets(0x20, 0x30).unwrap(), (0x21, 0x31));
    }

    #[test]
    fn parses_disk_io_benchmark_fields_as_numbers() {
        let result = parse_disk_benchmark(
            "DISK-BENCH iterations=16 block_bytes=4096 mean_us=120 p50_us=100 p95_us=301",
        )
        .unwrap();
        assert_eq!(result["iterations"], 16);
        assert_eq!(result["block_bytes"], 4096);
        assert_eq!(result["mean_us"], 120);
        assert_eq!(result["p95_us"], 301);
        assert!(parse_disk_benchmark("DISK-BENCH iterations=bad").is_err());
    }

    #[test]
    fn rejects_qcow2_overlay_with_stale_backing_path() {
        let overlay = Path::new("/tmp/densevm/clone-000.qcow2");
        let base = Path::new("/tmp/densevm/base.qcow2");
        let chain = json!([
            {
                "filename":overlay.display().to_string(),
                "format":"qcow2",
                "full-backing-filename":"/tmp/old-template/base.qcow2",
                "backing-filename-format":"qcow2"
            },
            {"filename":base.display().to_string(),"format":"qcow2"}
        ]);
        assert!(verify_backing_chain(&chain, overlay, base).is_err());
    }

    #[test]
    fn accepts_only_the_requested_overlay_and_base_chain() {
        let overlay = Path::new("/tmp/densevm/clone-000.qcow2");
        let base = Path::new("/tmp/densevm/base.qcow2");
        let chain = json!([
            {
                "filename":overlay.display().to_string(),
                "format":"qcow2",
                "full-backing-filename":base.display().to_string(),
                "backing-filename-format":"qcow2"
            },
            {"filename":base.display().to_string(),"format":"qcow2"}
        ]);
        assert!(verify_backing_chain(&chain, overlay, base).is_ok());
        assert!(
            verify_backing_chain(&chain, Path::new("/tmp/densevm/clone-001.qcow2"), base).is_err()
        );
    }

    #[test]
    fn parking_fails_immediately_when_stop_does_not_pause_the_guest() {
        let (mut qmp, server, path) = scripted_qmp(vec![
            ("stop", json!({"return":{}})),
            ("query-status", json!({"return":{"status":"running"}})),
        ]);
        let error = stop_and_verify(&mut qmp).unwrap_err();
        assert!(error.contains("running"));
        server.join().unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn resume_fails_immediately_when_the_guest_remains_paused() {
        let (mut qmp, server, path) = scripted_qmp(vec![
            ("cont", json!({"return":{}})),
            ("query-status", json!({"return":{"status":"paused"}})),
        ]);
        let error = resume_and_verify(&mut qmp).unwrap_err();
        assert!(error.contains("paused"));
        server.join().unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn dropping_one_vm_reaps_only_its_owned_process() {
        let owned = Command::new("sleep").arg("30").spawn().unwrap();
        let owned_pid = owned.id();
        let mut sibling = Command::new("sleep").arg("30").spawn().unwrap();
        let sibling_pid = sibling.id();
        let vm = Vm {
            child: owned,
            qmp_path: PathBuf::new(),
            serial_path: PathBuf::new(),
            command: Vec::new(),
            login_stream: None,
        };

        drop(vm);
        let owned_reaped = !Path::new(&format!("/proc/{owned_pid}")).exists();
        let sibling_survived = Path::new(&format!("/proc/{sibling_pid}")).exists();
        sibling.kill().unwrap();
        sibling.wait().unwrap();
        assert!(owned_reaped, "dropping the VM did not reap its child");
        assert!(
            sibling_survived,
            "dropping the VM affected an unrelated child"
        );
    }

    #[test]
    fn parses_guest_oom_kill_counter_delta_without_confusing_other_termination() {
        assert_eq!(
            parse_oom_kill_delta(
                "PRESSURE-OOM workers_killed=1 oom_kill_delta=1 allocation_failures=0 spawn_failures=0"
            ),
            Ok(1)
        );
        assert_eq!(
            parse_oom_kill_delta(
                "PRESSURE-NO-OOM oom_kill_delta=0 allocation_failures=8 spawn_failures=0"
            ),
            Ok(0)
        );
        assert!(parse_oom_kill_delta("PRESSURE-TIMEOUT").is_err());
    }

    #[test]
    fn parses_guest_wall_and_monotonic_clock_samples() {
        assert_eq!(
            parse_guest_clock("CLOCK realtime_ms=1792843200123 uptime_ms=481234"),
            Ok((1_792_843_200_123, 481_234))
        );
        assert!(parse_guest_clock("CLOCK realtime_ms=1").is_err());
    }

    #[test]
    fn parses_guest_timerfd_expiration_samples() {
        assert_eq!(
            parse_guest_timer_expirations("TIMER-EXPIRATIONS count=123"),
            Ok(123)
        );
        assert!(parse_guest_timer_expirations("TIMER-UNKNOWN").is_err());
        assert!(parse_guest_timer_expirations("TIMER-EXPIRATIONS count=-1").is_err());
    }

    #[test]
    fn parses_optional_guest_interrupt_and_rtc_samples() {
        assert_eq!(
            parse_guest_local_timer_interrupts("LOCAL-TIMER-INTERRUPTS count=70"),
            Ok(Some(70))
        );
        assert_eq!(
            parse_guest_local_timer_interrupts_per_cpu(
                "LOCAL-TIMER-INTERRUPTS count=70 per_cpu=31,39"
            ),
            Ok(Some(vec![31, 39]))
        );
        assert_eq!(
            parse_guest_local_timer_interrupts_per_cpu("LOCAL-TIMER-INTERRUPTS count=70"),
            Ok(None)
        );
        assert_eq!(
            parse_guest_local_timer_interrupts_per_cpu("LOCAL-TIMER-INTERRUPTS UNKNOWN"),
            Ok(None)
        );
        assert_eq!(
            parse_guest_local_timer_interrupts("LOCAL-TIMER-INTERRUPTS UNKNOWN"),
            Ok(None)
        );
        assert_eq!(
            parse_guest_nmi_interrupts("NMI-INTERRUPTS count=5"),
            Ok(Some(5))
        );
        assert_eq!(
            parse_guest_nmi_interrupts("NMI-INTERRUPTS UNKNOWN unavailable"),
            Ok(None)
        );
        assert_eq!(
            parse_guest_rtc_epoch("RTC epoch_seconds=1792822284"),
            Ok(Some(1_792_822_284))
        );
        assert_eq!(parse_guest_rtc_epoch("RTC UNKNOWN"), Ok(None));
        assert!(parse_guest_local_timer_interrupts("LOCAL-TIMER-INTERRUPTS count=x").is_err());
        assert!(
            parse_guest_local_timer_interrupts_per_cpu(
                "LOCAL-TIMER-INTERRUPTS count=1 per_cpu=1,x"
            )
            .is_err()
        );
        assert!(parse_guest_nmi_interrupts("NMI-INTERRUPTS count=x").is_err());
        assert_eq!(
            parse_guest_ps2_interrupts("PS2-KEYBOARD-INTERRUPTS count=7"),
            Ok(Some(7))
        );
        assert_eq!(
            parse_guest_ps2_interrupts("PS2-KEYBOARD-INTERRUPTS UNKNOWN unavailable"),
            Ok(None)
        );
        assert!(parse_guest_ps2_interrupts("PS2-KEYBOARD-INTERRUPTS count=x").is_err());
        assert!(parse_guest_rtc_epoch("RTC epoch_seconds=x").is_err());
    }

    #[test]
    fn accepts_absent_ssh_keys_and_rejects_duplicated_present_keys() {
        let absent = vec![
            "IDENTITY a densevm-a RNG-RESEEDED | SSH-IDENTITY ABSENT".to_string(),
            "IDENTITY b densevm-b RNG-RESEEDED | SSH-IDENTITY ABSENT".to_string(),
        ];
        assert!(ssh_identities_are_unique(&absent));
        let unique = vec![
            "IDENTITY a densevm-a RNG-RESEEDED | SSH-IDENTITY SHA256:first".to_string(),
            "IDENTITY b densevm-b RNG-RESEEDED | SSH-IDENTITY SHA256:second".to_string(),
        ];
        assert!(ssh_identities_are_unique(&unique));
        let duplicate = vec![unique[0].clone(), unique[0].clone()];
        assert!(!ssh_identities_are_unique(&duplicate));
        let overlapping = vec![
            "IDENTITY a densevm-a RNG-RESEEDED | SSH-IDENTITY SHA256:first,SHA256:shared"
                .to_string(),
            "IDENTITY b densevm-b RNG-RESEEDED | SSH-IDENTITY SHA256:shared,SHA256:second"
                .to_string(),
        ];
        assert!(!ssh_identities_are_unique(&overlapping));
        assert!(!ssh_identities_are_unique(&[
            unique[0].clone(),
            absent[1].clone()
        ]));
        assert_eq!(
            guest_identity_value(
                "IDENTITY a densevm-a RNG-RESEEDED | SSH-IDENTITY ABSENT | DHCP-IDENTITY UNKNOWN"
            ),
            Some("IDENTITY a densevm-a RNG-RESEEDED")
        );
        assert_eq!(
            dhcp_identity_value(
                "IDENTITY a densevm-a RNG-RESEEDED | SSH-IDENTITY ABSENT | DHCP-IDENTITY UNKNOWN"
            ),
            Some("DHCP-IDENTITY UNKNOWN")
        );
    }

    #[test]
    fn accepts_only_distinct_dhcp_client_identifiers() {
        let distinct = vec![
            "DHCP-IDENTITY VERIFIED 0000112233445566778899aabbccddeeff".to_string(),
            "DHCP-IDENTITY VERIFIED 0000ffeeddccbbaa998877665544332211".to_string(),
        ];
        assert!(dhcp_identities_are_unique(&distinct));
        assert!(!dhcp_identities_are_unique(&[
            distinct[0].clone(),
            distinct[0].clone()
        ]));
        assert!(!dhcp_identities_are_unique(&[
            distinct[0].clone(),
            "DHCP-IDENTITY UNKNOWN".to_string()
        ]));
    }

    fn guest_metadata(kind: &str, identity_validation: bool) -> Value {
        json!({"kind":kind,"identity_validation":identity_validation})
    }

    #[test]
    fn dhcp_identity_step_runs_for_a_declared_profile_or_the_flag() {
        for kind in ["alpine-ext4-v1", "debian-ext4-v1"] {
            assert!(!runs_dhcp_identity(&guest_metadata(kind, false), false));
            assert!(runs_dhcp_identity(&guest_metadata(kind, false), true));
            assert!(runs_dhcp_identity(&guest_metadata(kind, true), false));
            assert!(runs_dhcp_identity(&guest_metadata(kind, true), true));
        }
        // The default Alpine and synthetic metadata have no such key.
        assert!(!runs_dhcp_identity(
            &json!({"kind":"alpine-ext4-v1"}),
            false
        ));
        assert!(!runs_dhcp_identity(
            &json!({"kind":"synthetic-initramfs"}),
            false
        ));
    }

    #[test]
    fn dhcp_identity_flag_needs_a_prepared_guest_without_a_range() {
        let guest = Path::new("/densevm-missing-guest");
        let options = |guest_dir, range| ProbeOptions {
            count: 3,
            ram_mib: RAM_MIB,
            vcpus: 1,
            ksm: false,
            divergence_pages: 0,
            park_idle: false,
            sibling_timer_isolation: false,
            divergence_all: false,
            divergence_content: DivergenceContent::Random,
            settle_secs: 0,
            guest_dir,
            kernel: None,
            range,
            skip_guest_oom: true,
            dhcp_identity: true,
            ssh_offered_keys: false,
            vcpu_register_state: false,
            lapic_tpr_state: false,
            nmi_isolation: false,
            maskable_interrupt_isolation: false,
            tsc_aux_state: false,
            rtc_alarm: false,
            rtc_pause_diagnostic: false,
            rtc_clock: None,
        };
        let out =
            std::env::temp_dir().join(format!("densevm-dhcp-preflight-{}", std::process::id()));
        let error = run_options(&out, options(None, false)).unwrap_err();
        assert!(error.contains("requires a prepared guest"), "{error}");
        let error = run_options(&out, options(Some(guest), true)).unwrap_err();
        assert!(error.contains("cannot run with --range"), "{error}");
        assert!(!out.exists());
    }

    #[test]
    fn unrequested_dhcp_identity_report_keeps_the_alpine_text() {
        let passive = ["IDENTITY a | SSH-IDENTITY ABSENT | DHCP-IDENTITY UNKNOWN idle".to_string()];
        let alpine = json!({"kind":"alpine-ext4-v1"});
        assert_eq!(
            dhcp_identity_report(&alpine, false, &[], &passive),
            json!({
                "requested_by_flag":false,
                "status":"UNKNOWN",
                "unique":null,
                "method":"not measured",
                "guest_responses":["DHCP-IDENTITY UNKNOWN idle"],
                "reason":"the tested guest does not run a DHCP client; unique MAC and static IP values do not prove DHCP client identity"
            })
        );
        let debian = guest_metadata("debian-ext4-v1", false);
        let report = dhcp_identity_report(&debian, false, &[], &passive);
        assert_eq!(report["status"], "UNKNOWN");
        assert!(
            report["reason"]
                .as_str()
                .unwrap()
                .contains("--dhcp-identity")
        );
    }

    #[test]
    fn dhcp_identity_report_separates_verified_failed_and_unsupported() {
        let verified = [
            "DHCP-IDENTITY VERIFIED 0000112233445566778899aabbccddeeff".to_string(),
            "DHCP-IDENTITY VERIFIED 0000ffeeddccbbaa998877665544332211".to_string(),
        ];
        let debian = guest_metadata("debian-ext4-v1", false);
        let report = dhcp_identity_report(&debian, true, &verified, &[]);
        assert_eq!(report["requested_by_flag"], true);
        assert_eq!(report["status"], "VERIFIED");
        assert_eq!(report["unique"], true);
        assert!(report["method"].as_str().unwrap().contains("dhcpcd"));

        let failed = [
            verified[0].clone(),
            "DHCP-IDENTITY FAILED ERROR DHCP identity: dhcpcd did not obtain a lease".to_string(),
        ];
        let report = dhcp_identity_report(&debian, true, &failed, &[]);
        assert_eq!(report["status"], "FAILED");
        assert_eq!(report["unique"], false);
        assert_eq!(report["guest_responses"], json!(failed));

        let unsupported = [
            "DHCP-IDENTITY UNKNOWN test profile is not installed".to_string(),
            "DHCP-IDENTITY UNKNOWN test profile is not installed".to_string(),
        ];
        let alpine = json!({"kind":"alpine-ext4-v1"});
        let report = dhcp_identity_report(&alpine, true, &unsupported, &[]);
        assert_eq!(report["status"], "UNKNOWN");
        assert_eq!(report["unique"], Value::Null);
        assert_eq!(report["method"], "not measured");

        // The profile declared by the Alpine identity fixture, without the flag.
        let profile = guest_metadata("alpine-ext4-v1", true);
        let report = dhcp_identity_report(&profile, false, &verified, &[]);
        assert_eq!(report["requested_by_flag"], false);
        assert_eq!(report["status"], "VERIFIED");
        assert_eq!(
            report["method"],
            "BusyBox udhcpc lease plus AF_PACKET observation of DHCP option 61"
        );
    }

    #[test]
    fn recorded_dhcp_identity_failure_comes_from_the_agent_reply() {
        let ask = |requested, reply: &'static str| {
            let (host, mut agent) = UnixStream::pair().unwrap();
            let mut serial = Serial::new(host).unwrap();
            writeln!(agent, "DENSEVM {reply}").unwrap();
            dhcp_identity_probe(&mut serial, requested)
        };
        let error = "ERROR DHCP identity: no lease";
        assert_eq!(ask(false, error), Err(error.to_string()));
        assert_eq!(
            ask(true, error),
            Ok(format!("DHCP-IDENTITY FAILED {error}"))
        );
        let unknown = "DHCP-IDENTITY UNKNOWN test profile is not installed";
        assert_eq!(ask(true, unknown), Ok(unknown.to_string()));
    }

    #[test]
    fn ssh_offered_flag_needs_a_prepared_guest() {
        let options = ProbeOptions {
            count: 2,
            ram_mib: RAM_MIB,
            vcpus: 1,
            ksm: false,
            divergence_pages: 0,
            park_idle: false,
            sibling_timer_isolation: false,
            divergence_all: false,
            divergence_content: DivergenceContent::Random,
            settle_secs: 0,
            guest_dir: None,
            kernel: None,
            range: false,
            skip_guest_oom: true,
            dhcp_identity: false,
            ssh_offered_keys: true,
            vcpu_register_state: false,
            lapic_tpr_state: false,
            nmi_isolation: false,
            maskable_interrupt_isolation: false,
            tsc_aux_state: false,
            rtc_alarm: false,
            rtc_pause_diagnostic: false,
            rtc_clock: None,
        };
        let out =
            std::env::temp_dir().join(format!("densevm-ssh-preflight-{}", std::process::id()));
        let error = run_options(&out, options).unwrap_err();
        assert!(
            error.contains("--ssh-offered-keys requires a prepared guest"),
            "{error}"
        );
        assert!(!out.exists());
    }

    fn ssh_identity_reply(clone: &str, key_files: &str) -> String {
        format!("IDENTITY {clone} RNG-RESEEDED | SSH-IDENTITY {key_files} | DHCP-IDENTITY UNKNOWN")
    }

    #[test]
    fn ssh_offered_keys_verify_when_each_clone_offers_its_own_key_files() {
        let key_files = [
            ssh_identity_reply("a", "SHA256:second,SHA256:first"),
            ssh_identity_reply("b", "SHA256:third"),
        ];
        let replies = [
            "SSH-OFFERED SHA256:first,SHA256:second".to_string(),
            "SSH-OFFERED SHA256:third".to_string(),
        ];
        let report = ssh_offered_report(true, &replies, &key_files);
        assert_eq!(report["requested"], true);
        assert_eq!(report["status"], "VERIFIED");
        assert_eq!(report["unique"], true);
        assert_eq!(report["matches_key_files"], true);
        assert_eq!(report["guest_responses"], json!(replies));

        // No reply at all is not a verified result, even with no key files.
        let report = ssh_offered_report(true, &[], &[]);
        assert_eq!(report["status"], "FAILED");
    }

    #[test]
    fn ssh_offered_keys_fail_when_clones_share_a_key() {
        let key_files = [
            ssh_identity_reply("a", "SHA256:shared"),
            ssh_identity_reply("b", "SHA256:shared"),
        ];
        let replies = [
            "SSH-OFFERED SHA256:shared".to_string(),
            "SSH-OFFERED SHA256:shared".to_string(),
        ];
        let report = ssh_offered_report(true, &replies, &key_files);
        assert_eq!(report["status"], "FAILED");
        assert_eq!(report["unique"], false);
        assert_eq!(report["matches_key_files"], true);
    }

    #[test]
    fn ssh_offered_keys_fail_when_sshd_offers_a_key_other_than_the_file() {
        let key_files = [ssh_identity_reply("a", "SHA256:new")];
        let stale = ["SSH-OFFERED SHA256:old".to_string()];
        let report = ssh_offered_report(true, &stale, &key_files);
        assert_eq!(report["status"], "FAILED");
        assert_eq!(report["unique"], true);
        assert_eq!(report["matches_key_files"], false);

        // A clone with key files that offers none is also a mismatch.
        let mismatched = ["SSH-OFFERED ABSENT".to_string(), stale[0].clone()];
        let two = [
            ssh_identity_reply("a", "SHA256:new"),
            ssh_identity_reply("b", "ABSENT"),
        ];
        let report = ssh_offered_report(true, &mismatched, &two);
        assert_eq!(report["status"], "FAILED");
        assert_eq!(report["matches_key_files"], false);
    }

    #[test]
    fn ssh_offered_keys_fail_on_an_error_reply() {
        let key_files = [ssh_identity_reply("a", "SHA256:first")];
        let error =
            ["SSH-OFFERED FAILED ERROR SSH offered keys: ssh-keyscan timed out".to_string()];
        let report = ssh_offered_report(true, &error, &key_files);
        assert_eq!(report["status"], "FAILED");
        assert_eq!(report["unique"], false);
        assert_eq!(report["matches_key_files"], false);
    }

    #[test]
    fn ssh_offered_keys_are_unknown_when_absent_or_not_requested() {
        let key_files = [
            ssh_identity_reply("a", "ABSENT"),
            ssh_identity_reply("b", "ABSENT"),
        ];
        let absent = [
            "SSH-OFFERED ABSENT".to_string(),
            "SSH-OFFERED ABSENT".to_string(),
        ];
        let report = ssh_offered_report(true, &absent, &key_files);
        assert_eq!(report["requested"], true);
        assert_eq!(report["status"], "UNKNOWN");
        assert_eq!(report["unique"], Value::Null);
        assert_eq!(report["matches_key_files"], Value::Null);
        assert_eq!(report["guest_responses"], json!(absent));

        let report = ssh_offered_report(false, &[], &key_files);
        assert_eq!(
            report,
            json!({
                "requested":false,
                "status":"UNKNOWN",
                "unique":null,
                "matches_key_files":null,
                "guest_responses":[]
            })
        );
    }

    /// Every command that the network and process steps send, as (clone, command)
    /// in the order the clones' agents received them.
    fn clone_step_commands(range: bool, dhcp_identity: bool) -> Vec<(usize, String)> {
        let log = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut serials = Vec::new();
        for clone in 0..3 {
            let (host, agent) = UnixStream::pair().unwrap();
            serials.push(Serial::new(host).unwrap());
            let log = std::sync::Arc::clone(&log);
            thread::spawn(move || {
                let mut writer = agent.try_clone().unwrap();
                for line in BufReader::new(agent).lines().map_while(Result::ok) {
                    log.lock().unwrap().push((clone, line.clone()));
                    let reply = match line.split_whitespace().next().unwrap() {
                        "network-set" => "NETWORK 10.77.0.10".to_string(),
                        "dhcp-identity-probe" => "DHCP-IDENTITY UNKNOWN test".to_string(),
                        "process-start" => "PROCESS-STARTED".to_string(),
                        "process-count" => format!("PROCESS-COUNT {}", u8::from(clone == 0)),
                        other => format!("ERROR unexpected {other}"),
                    };
                    writeln!(writer, "DENSEVM {reply}").unwrap();
                }
            });
        }
        let mut serials: Vec<_> = serials.iter_mut().collect();
        let replies =
            clone_network_step(&mut serials, range, dhcp_identity, dhcp_identity).unwrap();
        assert_eq!(replies.len(), if dhcp_identity { 3 } else { 0 });
        assert_eq!(process_isolation_step(&mut serials), Ok(vec![true; 3]));
        log.lock().unwrap().clone()
    }

    fn for_each_clone(command: impl Fn(usize) -> String) -> Vec<(usize, String)> {
        (0..3).map(|clone| (clone, command(clone))).collect()
    }

    #[test]
    fn clone_steps_without_dhcp_identity_send_only_the_process_commands() {
        let mut process = vec![(0, "process-start".to_string())];
        process.extend(for_each_clone(|_| "process-count".into()));
        assert_eq!(clone_step_commands(false, false), process);

        let network = for_each_clone(|clone| format!("network-set 10.77.0.{}", clone + 10));
        assert_eq!(
            clone_step_commands(true, false),
            [network.clone(), process.clone()].concat()
        );
        // The flag adds commands before process-start and changes nothing after.
        let dhcp = for_each_clone(|_| "dhcp-identity-probe".into());
        assert_eq!(
            clone_step_commands(false, true),
            [network, dhcp, process].concat()
        );
    }

    #[test]
    fn unexpected_process_count_is_reported_as_a_serial_timeout() {
        let (host, mut agent) = UnixStream::pair().unwrap();
        host.set_read_timeout(Some(Duration::from_millis(20)))
            .unwrap();
        let mut serial = Serial {
            writer: host.try_clone().unwrap(),
            reader: BufReader::new(host),
        };
        writeln!(agent, "DENSEVM PROCESS-COUNT 0").unwrap();
        assert_eq!(
            serial.expect("PROCESS-COUNT 1", Duration::from_millis(100)),
            Err("serial timeout waiting for PROCESS-COUNT 1".to_string())
        );
    }

    #[test]
    fn identity_validation_keys_say_whether_the_profile_was_checked() {
        let fields = |declared, ssh, dhcp| {
            let mut result = json!({});
            let verified = identity_validation_verified(declared, ssh, dhcp);
            record_identity_validation(&mut result, declared, verified);
            result
        };
        // Without a declared profile the check did not run, whatever the other
        // steps, including one started by --dhcp-identity, found.
        for (ssh, dhcp) in [(false, false), (true, false), (true, true)] {
            assert_eq!(
                fields(false, ssh, dhcp),
                json!({"identity_validation":false,"identity_validation_verified":null})
            );
        }
        for (ssh, dhcp, verified) in [
            (true, true, true),
            (true, false, false),
            (false, true, false),
        ] {
            assert_eq!(
                fields(true, ssh, dhcp),
                json!({"identity_validation":true,"identity_validation_verified":verified})
            );
        }
    }

    #[test]
    fn recognizes_vmgenid_rng_reactions_only_with_a_positive_event_delta() {
        assert!(vmgenid_reactions_verified(&[
            "IDENTITY a densevm-a RNG-RESEEDED | SSH-IDENTITY ABSENT | DHCP-IDENTITY UNKNOWN | VMGENID-REACTION VERIFIED event_delta=1".to_string(),
            "IDENTITY b densevm-b RNG-RESEEDED | SSH-IDENTITY ABSENT | DHCP-IDENTITY UNKNOWN | VMGENID-REACTION VERIFIED event_delta=2".to_string(),
        ]));
        assert!(!vmgenid_reactions_verified(&[
            "IDENTITY a densevm-a RNG-RESEEDED | SSH-IDENTITY ABSENT | DHCP-IDENTITY UNKNOWN | VMGENID-REACTION UNKNOWN event_delta=0".to_string(),
        ]));
    }

    #[test]
    fn reads_cgroup_memory_from_an_explicit_scope_path() {
        let stamp = SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "densevm-cgroup-sample-{}-{stamp}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        fs::write(path.join("memory.current"), "1234\n").unwrap();
        fs::write(path.join("memory.max"), "3221225472\n").unwrap();
        fs::write(path.join("memory.stat"), "anon 1000\nkernel 100\n").unwrap();
        fs::write(path.join("memory.peak"), "4321\n").unwrap();
        fs::write(
            path.join("memory.events"),
            "high 0\nmax 2\noom 0\noom_kill 0\n",
        )
        .unwrap();

        let sample = cgroup_memory_snapshot_at(Some(path.as_path()));

        assert_eq!(sample["status"], "measured");
        assert_eq!(sample["current_bytes"], 1234);
        assert_eq!(sample["memory_max_bytes"], 3_221_225_472u64);
        assert_eq!(sample["memory_stat"]["kernel"], 100);
        assert_eq!(sample["memory_peak_bytes"], 4321);
        assert_eq!(sample["memory_events"]["max"], 2);

        fs::write(path.join("memory.peak"), "not-a-number\n").unwrap();
        fs::write(path.join("memory.events"), "oom not-a-number\n").unwrap();
        let malformed = cgroup_memory_snapshot_at(Some(path.as_path()));
        assert_eq!(malformed["status"], "measured");
        assert!(malformed["memory_peak_bytes"].is_null());
        assert!(malformed["memory_peak_error"].is_string());
        assert!(malformed["memory_events"].is_null());
        assert!(malformed["memory_events_error"].is_string());
        fs::remove_dir_all(path).unwrap();
    }
}

fn qemu_trace_event_supported(event: &str) -> Result<bool, String> {
    let output = Command::new("qemu-system-x86_64")
        .args(["-d", "trace:help"])
        .output()
        .map_err(|error| format!("query QEMU trace events: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "query QEMU trace events failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let events = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(events.lines().any(|line| line.trim() == event))
}

fn launch(config: LaunchConfig<'_>) -> Result<Vm, String> {
    let LaunchConfig {
        out,
        name,
        disk,
        backend,
        guest,
        mac_at_boot,
        incoming,
        vcpus,
        ram_mib,
        tcg,
        translation_trace,
        rtc_clock,
    } = config;
    let qmp_path = out.join(format!("{name}.qmp.sock"));
    let serial_path = out.join(format!("{name}.serial.sock"));
    let log = File::create(out.join(format!("{name}.qemu.log"))).map_err(|e| e.to_string())?;
    let mut cmd = Command::new("qemu-system-x86_64");
    let machine = format!(
        "{},accel={},mem-merge={}",
        crate::capabilities::MACHINE,
        if tcg { "tcg" } else { "kvm" },
        if guest.merge { "on" } else { "off" }
    );
    let vcpu_arg = vcpus.to_string();
    let ram_arg = format!("{ram_mib}M");
    cmd.args([
        "-machine",
        &machine,
        "-cpu",
        if tcg { "max" } else { "host" },
        "-m",
        &ram_arg,
        "-smp",
        &vcpu_arg,
    ]);
    if let Some(clock) = rtc_clock {
        cmd.args(["-rtc", &format!("clock={}", clock.qemu_value())]);
    }
    if let RamBackend::File { path, source } = backend {
        let opts = if source {
            format!(
                "memory-backend-file,id=ram,mem-path={},size={ram_mib}M,share=on,readonly=off",
                path.display()
            )
        } else {
            format!(
                "memory-backend-file,id=ram,mem-path={},size={ram_mib}M,share=off,readonly=on,rom=off",
                path.display()
            )
        };
        let opts = format!("{opts},merge={}", if guest.merge { "on" } else { "off" });
        cmd.args(["-object", &opts, "-machine", "memory-backend=ram"]);
    }
    cmd.arg("-kernel")
        .arg(&guest.kernel)
        .arg("-initrd")
        .arg(&guest.initramfs)
        .args([
            "-append",
            "console=ttyS0 rdinit=/init panic=-1 loglevel=3",
            "-display",
            "none",
            "-monitor",
            "none",
            "-nodefaults",
            "-no-reboot",
        ]);
    cmd.arg("-drive").arg(format!(
        "if=none,id=disk,file={},format=qcow2",
        disk.display()
    ));
    cmd.args(["-device", "virtio-blk-pci,drive=disk,id=blk0", "-netdev"]);
    cmd.arg(
        guest
            .netdev
            .as_deref()
            .unwrap_or("user,id=net0,restrict=on"),
    );
    cmd.args(["-device", "pcie-root-port,id=rp1,slot=2,chassis=1"]);
    if let Some(mac) = mac_at_boot {
        cmd.arg("-device").arg(format!(
            "virtio-net-pci,bus=rp1,netdev=net0,mac={mac},id=nic0"
        ));
    }
    cmd.args(["-device", "vmgenid,guid=auto"]);
    cmd.arg("-chardev").arg(format!(
        "socket,id=serial,path={},server=on,wait=off",
        serial_path.display()
    ));
    cmd.args(["-serial", "chardev:serial"]);
    if guest.disk.is_some() {
        cmd.arg("-chardev").arg(format!(
            "socket,id=login,path={},server=on,wait=on",
            out.join(format!("{name}.login.sock")).display()
        ));
        cmd.args(["-serial", "chardev:login"]);
    }
    cmd.arg("-qmp")
        .arg(format!("unix:{},server=on,wait=off", qmp_path.display()));
    if incoming {
        cmd.args(["-incoming", "defer"]);
    }
    if let Some((path, trace_codegen_complete)) = translation_trace {
        let events = if trace_codegen_complete {
            "trace:translate_block,trace:translate_block_complete"
        } else {
            "trace:translate_block"
        };
        cmd.args(["-d", events, "-D"]).arg(path);
    }
    let command = std::iter::once("qemu-system-x86_64".to_string())
        .chain(cmd.get_args().map(|arg| arg.to_string_lossy().into_owned()))
        .collect();
    let child = cmd
        .stderr(Stdio::from(log))
        .stdout(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .map_err(|e| format!("launch {name}: {e}"))?;
    let mut vm = Vm {
        child,
        qmp_path,
        serial_path,
        command,
        login_stream: None,
    };
    if guest.disk.is_some() {
        let login = out.join(format!("{name}.login.sock"));
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            crate::interrupt::check()?;
            match UnixStream::connect(&login) {
                Ok(stream) => {
                    vm.login_stream = Some(stream);
                    break;
                }
                Err(_) if Instant::now() < deadline => thread::sleep(Duration::from_millis(10)),
                Err(error) => return Err(format!("connect login console: {error}")),
            }
        }
    }
    Ok(vm)
}

fn measure(pid: u32) -> Result<MemoryTotals, String> {
    let text =
        fs::read_to_string(format!("/proc/{pid}/smaps_rollup")).map_err(|e| e.to_string())?;
    parse_smaps_rollup(&text)
}

fn process_cpu_ticks(pid: u32) -> Result<u64, String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).map_err(|e| e.to_string())?;
    let (_, tail) = stat
        .rsplit_once(')')
        .ok_or_else(|| format!("malformed /proc/{pid}/stat"))?;
    let fields: Vec<_> = tail.split_whitespace().collect();
    let user = fields
        .get(11)
        .ok_or_else(|| format!("missing user CPU time in /proc/{pid}/stat"))?
        .parse::<u64>()
        .map_err(|e| e.to_string())?;
    let system = fields
        .get(12)
        .ok_or_else(|| format!("missing system CPU time in /proc/{pid}/stat"))?
        .parse::<u64>()
        .map_err(|e| e.to_string())?;
    Ok(user + system)
}

fn sample_cpu_ticks(pids: &[u32]) -> Result<(u128, Vec<u64>), String> {
    let before = pids
        .iter()
        .map(|pid| process_cpu_ticks(*pid))
        .collect::<Result<Vec<_>, _>>()?;
    let start = Instant::now();
    thread::sleep(Duration::from_secs(1));
    let elapsed_ms = start.elapsed().as_millis();
    let after = pids
        .iter()
        .map(|pid| process_cpu_ticks(*pid))
        .collect::<Result<Vec<_>, _>>()?;
    let deltas = before
        .into_iter()
        .zip(after)
        .map(|(before, after)| after.saturating_sub(before))
        .collect();
    Ok((elapsed_ms, deltas))
}

fn sample_active_cpu_ticks(
    pids: &[u32],
    serials: &mut [&mut Serial],
) -> Result<(u128, Vec<u64>), String> {
    if pids.len() != serials.len() {
        return Err("active CPU sample must include one serial endpoint per VM".into());
    }
    for serial in serials.iter_mut() {
        serial.send(&format!("cpu-burn {ACTIVE_CPU_BURN_MS}"))?;
    }
    let sample = sample_cpu_ticks(pids)?;
    for serial in serials.iter_mut() {
        serial.expect("CPU-BURN ", Duration::from_secs(5))?;
    }
    Ok(sample)
}

fn parse_disk_benchmark(line: &str) -> Result<Value, String> {
    if !line.starts_with("DISK-BENCH ") {
        return Err(format!("invalid disk benchmark response {line:?}"));
    }
    let mut fields = std::collections::HashMap::new();
    for field in line.split_whitespace().skip(1) {
        let (key, value) = field
            .split_once('=')
            .ok_or_else(|| format!("invalid disk benchmark field {field:?}"))?;
        fields.insert(key, value);
    }
    let parse = |key: &str| -> Result<u64, String> {
        fields
            .get(key)
            .ok_or_else(|| format!("missing disk benchmark field {key}"))?
            .parse::<u64>()
            .map_err(|error| format!("invalid disk benchmark field {key}: {error}"))
    };
    Ok(json!({
        "iterations":parse("iterations")?,
        "block_bytes":parse("block_bytes")?,
        "mean_us":parse("mean_us")?,
        "p50_us":parse("p50_us")?,
        "p95_us":parse("p95_us")?,
    }))
}

fn parse_oom_kill_delta(response: &str) -> Result<u64, String> {
    if !response.starts_with("PRESSURE-") {
        return Err(format!(
            "invalid guest memory-pressure response {response:?}"
        ));
    }
    response
        .split_whitespace()
        .find_map(|field| field.strip_prefix("oom_kill_delta="))
        .ok_or_else(|| "guest memory-pressure response omitted oom_kill_delta".to_string())?
        .parse::<u64>()
        .map_err(|error| format!("invalid guest oom_kill_delta: {error}"))
}

fn parse_guest_clock(response: &str) -> Result<(u64, u64), String> {
    if !response.starts_with("CLOCK ") {
        return Err(format!("invalid guest clock response {response:?}"));
    }
    let field = |name: &str| {
        response
            .split_whitespace()
            .find_map(|part| part.strip_prefix(&format!("{name}=")))
            .ok_or_else(|| format!("guest clock response omitted {name}"))?
            .parse::<u64>()
            .map_err(|error| format!("invalid guest clock {name}: {error}"))
    };
    Ok((field("realtime_ms")?, field("uptime_ms")?))
}

fn parse_guest_timer_expirations(response: &str) -> Result<u64, String> {
    if !response.starts_with("TIMER-EXPIRATIONS ") {
        return Err(format!("invalid guest timer response {response:?}"));
    }
    response
        .split_whitespace()
        .find_map(|part| part.strip_prefix("count="))
        .ok_or_else(|| "guest timer response omitted count".to_string())?
        .parse::<u64>()
        .map_err(|error| format!("invalid guest timer expiration count: {error}"))
}

fn parse_guest_local_timer_interrupts(response: &str) -> Result<Option<u64>, String> {
    if response.starts_with("LOCAL-TIMER-INTERRUPTS UNKNOWN") {
        return Ok(None);
    }
    if !response.starts_with("LOCAL-TIMER-INTERRUPTS ") {
        return Err(format!(
            "invalid local timer interrupt response {response:?}"
        ));
    }
    response
        .split_whitespace()
        .find_map(|part| part.strip_prefix("count="))
        .ok_or_else(|| "local timer interrupt response omitted count".to_string())?
        .parse::<u64>()
        .map(Some)
        .map_err(|error| format!("invalid local timer interrupt count: {error}"))
}

fn parse_guest_local_timer_interrupts_per_cpu(response: &str) -> Result<Option<Vec<u64>>, String> {
    if response.starts_with("LOCAL-TIMER-INTERRUPTS UNKNOWN") {
        return Ok(None);
    }
    if !response.starts_with("LOCAL-TIMER-INTERRUPTS ") {
        return Err(format!(
            "invalid local timer interrupt response {response:?}"
        ));
    }
    let Some(value) = response
        .split_whitespace()
        .find_map(|part| part.strip_prefix("per_cpu="))
    else {
        return Ok(None);
    };
    let counts = value
        .split(',')
        .map(|count| {
            count
                .parse::<u64>()
                .map_err(|error| format!("invalid per-CPU local timer count: {error}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    if counts.is_empty() {
        return Err("per-CPU local timer counts were empty".into());
    }
    Ok(Some(counts))
}

fn parse_guest_nmi_interrupts(response: &str) -> Result<Option<u64>, String> {
    if response.starts_with("NMI-INTERRUPTS UNKNOWN") {
        return Ok(None);
    }
    if !response.starts_with("NMI-INTERRUPTS ") {
        return Err(format!("invalid guest NMI interrupt response {response:?}"));
    }
    response
        .split_whitespace()
        .find_map(|part| part.strip_prefix("count="))
        .ok_or_else(|| "guest NMI interrupt response omitted count".to_string())?
        .parse::<u64>()
        .map(Some)
        .map_err(|error| format!("invalid guest NMI interrupt count: {error}"))
}

fn guest_nmi_interrupts(serial: &mut Serial) -> Result<Option<u64>, String> {
    parse_guest_nmi_interrupts(&serial.command("nmi-interrupts-read", "NMI-INTERRUPTS ")?)
}

fn parse_guest_ps2_interrupts(response: &str) -> Result<Option<u64>, String> {
    if response.starts_with("PS2-KEYBOARD-INTERRUPTS UNKNOWN") {
        return Ok(None);
    }
    if !response.starts_with("PS2-KEYBOARD-INTERRUPTS ") {
        return Err(format!(
            "invalid guest PS/2 interrupt response {response:?}"
        ));
    }
    response
        .split_whitespace()
        .find_map(|part| part.strip_prefix("count="))
        .ok_or_else(|| "guest PS/2 interrupt response omitted count".to_string())?
        .parse::<u64>()
        .map(Some)
        .map_err(|error| format!("invalid guest PS/2 interrupt count: {error}"))
}

fn guest_ps2_interrupts(serial: &mut Serial) -> Result<Option<u64>, String> {
    parse_guest_ps2_interrupts(
        &serial.command("ps2-keyboard-interrupts-read", "PS2-KEYBOARD-INTERRUPTS ")?,
    )
}

fn parse_guest_tsc_aux(response: &str, cpu_index: u8) -> Result<u32, String> {
    if !response.starts_with("TSC-AUX ") {
        return Err(format!("invalid guest TSC_AUX response {response:?}"));
    }
    let field = |name: &str| {
        response
            .split_ascii_whitespace()
            .find_map(|part| part.strip_prefix(&format!("{name}=")))
            .ok_or_else(|| format!("guest TSC_AUX response omitted {name}"))
    };
    let observed_cpu = field("cpu")?
        .parse::<u8>()
        .map_err(|error| format!("invalid guest TSC_AUX CPU index: {error}"))?;
    if observed_cpu != cpu_index {
        return Err(format!(
            "guest TSC_AUX response selected CPU {observed_cpu}, expected {cpu_index}"
        ));
    }
    let value = field("value")?;
    let hex = value
        .strip_prefix("0x")
        .ok_or_else(|| format!("invalid guest TSC_AUX value {value:?}"))?;
    u32::from_str_radix(hex, 16).map_err(|error| format!("invalid guest TSC_AUX value: {error}"))
}

fn guest_tsc_aux_read(serial: &mut Serial, cpu_index: u8) -> Result<u32, String> {
    parse_guest_tsc_aux(
        &serial.command(&format!("tsc-aux-read {cpu_index}"), "TSC-AUX ")?,
        cpu_index,
    )
}

fn guest_tsc_aux_write(serial: &mut Serial, cpu_index: u8, value: u32) -> Result<u32, String> {
    parse_guest_tsc_aux(
        &serial.command(&format!("tsc-aux-write {cpu_index} {value}"), "TSC-AUX ")?,
        cpu_index,
    )
}

fn parse_guest_rtc_epoch(response: &str) -> Result<Option<u64>, String> {
    if response.starts_with("RTC UNKNOWN") {
        return Ok(None);
    }
    if !response.starts_with("RTC ") {
        return Err(format!("invalid guest RTC response {response:?}"));
    }
    response
        .split_whitespace()
        .find_map(|part| part.strip_prefix("epoch_seconds="))
        .ok_or_else(|| "guest RTC response omitted epoch_seconds".to_string())?
        .parse::<u64>()
        .map(Some)
        .map_err(|error| format!("invalid guest RTC epoch: {error}"))
}

fn run_disk_benchmark(serials: &mut [&mut Serial]) -> Result<Vec<Value>, String> {
    for serial in serials.iter_mut() {
        serial.send("disk-bench 16")?;
    }
    serials
        .iter_mut()
        .map(|serial| {
            let result = serial.expect("DISK-BENCH ", Duration::from_secs(15))?;
            parse_disk_benchmark(&result)
        })
        .collect()
}

fn cpu_ticks_as_percent_of_one_core(ticks: u64, interval_ms: u128, ticks_per_second: u64) -> f64 {
    if interval_ms == 0 || ticks_per_second == 0 {
        return 0.0;
    }
    ticks as f64 * 100_000.0 / (interval_ms as f64 * ticks_per_second as f64)
}

fn measure_mapping(pid: u32, path: &Path, page_size_bytes: u64) -> Result<Value, String> {
    let text = fs::read_to_string(format!("/proc/{pid}/smaps")).map_err(|e| e.to_string())?;
    crate::metrics::verify_private_ram_mapping(&text, path.to_str().ok_or("non-UTF8 RAM path")?)?;
    let totals = parse_smaps_for_path(&text, path.to_str().ok_or("non-UTF8 RAM path")?)?;
    crate::metrics::ram_mapping_report(&totals, page_size_bytes)
}

fn snapshot(pids: &[u32], ram: &Path, page_size_bytes: u64) -> Result<Value, String> {
    let mut clones = Vec::new();
    for pid in pids {
        clones.push(
            json!({"pid":pid,"memory":measure(*pid)?,"ram_mapping":measure_mapping(*pid, ram, page_size_bytes)?,"ksm_stat":measure_ksm_stat(*pid)}),
        );
    }
    Ok(json!({
        "clones":clones,
        "template_file_resident_bytes":resident_file_bytes(ram)?,
        "cgroup_memory":cgroup_memory_snapshot(),
        "sampling":"sequential procfs reads while all clones are alive"
    }))
}

fn measure_ksm_stat(pid: u32) -> Value {
    match fs::read_to_string(format!("/proc/{pid}/ksm_stat")) {
        Ok(input) => match parse_ksm_stat(&input) {
            Ok(fields) => json!({"status":"available", "fields":fields}),
            Err(error) => json!({"status":"unavailable", "reason":error}),
        },
        Err(error) => json!({"status":"unavailable", "reason":error.to_string()}),
    }
}

fn cgroup_memory_snapshot() -> Value {
    cgroup_memory_snapshot_at(
        std::env::var_os("DENSEVM_CGROUP_PATH")
            .map(PathBuf::from)
            .as_deref(),
    )
}

fn cgroup_memory_snapshot_at(path: Option<&Path>) -> Value {
    let Some(path) = path else {
        return json!({"status":"not-requested"});
    };
    let path = path.to_path_buf();
    let current = match fs::read_to_string(path.join("memory.current")) {
        Ok(value) => value,
        Err(error) => {
            return json!({
                "status":"unavailable",
                "path":path,
                "reason":format!("read memory.current: {error}")
            });
        }
    };
    let stat = match fs::read_to_string(path.join("memory.stat")) {
        Ok(value) => value,
        Err(error) => {
            return json!({
                "status":"unavailable",
                "path":path,
                "reason":format!("read memory.stat: {error}")
            });
        }
    };
    match crate::metrics::parse_cgroup_memory(&current, &stat) {
        Ok(mut sample) => {
            let memory_limit = fs::read_to_string(path.join("memory.max"))
                .ok()
                .map(|value| value.trim().to_string());
            let memory_max_bytes = memory_limit
                .as_deref()
                .filter(|value| *value != "max")
                .and_then(|value| value.parse::<u64>().ok());
            sample["status"] = json!("measured");
            sample["path"] = json!(path);
            sample["memory_limit"] = json!(memory_limit);
            sample["memory_max_bytes"] = json!(memory_max_bytes);
            let (memory_peak_bytes, memory_peak_error) =
                match fs::read_to_string(path.join("memory.peak")) {
                    Ok(value) => match value.trim().parse::<u64>() {
                        Ok(value) => (Some(value), None),
                        Err(error) => (None, Some(error.to_string())),
                    },
                    Err(error) => (None, Some(error.to_string())),
                };
            sample["memory_peak_bytes"] = json!(memory_peak_bytes);
            sample["memory_peak_error"] = json!(memory_peak_error);
            let memory_events = fs::read_to_string(path.join("memory.events"));
            let (events, events_error) = match memory_events {
                Ok(contents) => {
                    let parsed = contents
                        .lines()
                        .try_fold(serde_json::Map::new(), |mut events, line| {
                            let mut fields = line.split_whitespace();
                            let key = fields
                                .next()
                                .ok_or_else(|| "empty memory.events line".to_string())?;
                            let value = fields
                                .next()
                                .ok_or_else(|| format!("missing memory.events value for {key}"))?
                                .parse::<u64>()
                                .map_err(|error| format!("invalid memory.events {key}: {error}"))?;
                            if fields.next().is_some() || events.contains_key(key) {
                                return Err(format!(
                                    "malformed or duplicate memory.events key: {key}"
                                ));
                            }
                            events.insert(key.to_string(), json!(value));
                            Ok(events)
                        })
                        .and_then(|events| {
                            if events.is_empty() {
                                Err("memory.events was empty".to_string())
                            } else {
                                Ok(events)
                            }
                        });
                    match parsed {
                        Ok(events) => (Some(json!(events)), None),
                        Err(error) => (None, Some(error)),
                    }
                }
                Err(error) => (None, Some(error.to_string())),
            };
            sample["memory_events"] = json!(events);
            sample["memory_events_error"] = json!(events_error);
            sample["scope"] = json!(
                "cgroup-v2 memory accounting for the isolated probe process tree; values include file cache and charged kernel memory"
            );
            sample
        }
        Err(error) => json!({
            "status":"unavailable",
            "path":path,
            "reason":error
        }),
    }
}

fn allocated_bytes(path: &Path) -> Result<u64, String> {
    use std::os::unix::fs::MetadataExt;
    fs::metadata(path)
        .map(|x| x.blocks() * 512)
        .map_err(|e| e.to_string())
}

fn ksmd_cpu_ticks() -> Option<u64> {
    let entries = fs::read_dir("/proc").ok()?;
    let mut total = 0u64;
    let mut found = false;
    for entry in entries.flatten() {
        let pid = entry.file_name().to_string_lossy().parse::<u32>().ok();
        let Some(pid) = pid else { continue };
        let proc_dir = PathBuf::from("/proc").join(pid.to_string());
        let Ok(comm) = fs::read_to_string(proc_dir.join("comm")) else {
            continue;
        };
        if comm.trim() != "ksmd" {
            continue;
        }
        let Ok(stat) = fs::read_to_string(proc_dir.join("stat")) else {
            continue;
        };
        let Some((_, tail)) = stat.rsplit_once(')') else {
            continue;
        };
        let fields: Vec<_> = tail.split_whitespace().collect();
        let (Some(user), Some(system)) = (fields.get(11), fields.get(12)) else {
            continue;
        };
        let (Ok(user_ticks), Ok(system_ticks)) = (user.parse::<u64>(), system.parse::<u64>())
        else {
            continue;
        };
        total += user_ticks + system_ticks;
        found = true;
    }
    found.then_some(total)
}

fn resident_file_bytes(path: &Path) -> Result<u64, String> {
    let raw = output(
        Command::new("fincore")
            .args(["--json", "--bytes", "--output", "FILE,SIZE,RES"])
            .arg(path),
    )?;
    let data: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    data["fincore"][0]["res"]
        .as_u64()
        .ok_or_else(|| format!("invalid fincore output: {data}"))
}

fn verify_backing(overlay: &Path, base: &Path) -> Result<(), String> {
    let raw = output(
        Command::new("qemu-img")
            .args(["info", "--output=json", "--backing-chain"])
            .arg(overlay),
    )?;
    let chain: Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    verify_backing_chain(&chain, overlay, base)
}

fn verify_backing_chain(chain: &Value, overlay: &Path, base: &Path) -> Result<(), String> {
    if !chain.is_array()
        || chain.as_array().is_none_or(|items| items.len() != 2)
        || chain[0]["filename"] != overlay.to_string_lossy().as_ref()
        || chain[0]["format"] != "qcow2"
        || chain[0]["full-backing-filename"] != base.to_string_lossy().as_ref()
        || chain[0]["backing-filename-format"] != "qcow2"
        || chain[1]["filename"] != base.to_string_lossy().as_ref()
        || chain[1]["format"] != "qcow2"
    {
        return Err(format!("overlay backing chain mismatch: {chain}"));
    }
    Ok(())
}

fn wait_migration(qmp: &mut Qmp) -> Result<Value, String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let state = qmp.execute("query-migrate", None)?;
        match state["status"].as_str() {
            Some("completed") => return Ok(state),
            Some("failed" | "cancelled") => return Err(format!("migration failed: {state}")),
            _ if Instant::now() >= deadline => return Err(format!("migration timeout: {state}")),
            _ => thread::sleep(Duration::from_millis(100)),
        }
    }
}

fn enable_ignore_shared(qmp: &mut Qmp) -> Result<(), String> {
    let capabilities = qmp.execute("query-migrate-capabilities", None)?;
    let supported = capabilities.as_array().is_some_and(|items| {
        items
            .iter()
            .any(|item| item["capability"] == "x-ignore-shared")
    });
    if !supported {
        return Err("this QEMU lacks x-ignore-shared".into());
    }
    qmp.execute(
        "migrate-set-capabilities",
        Some(json!({"capabilities":[{"capability":"x-ignore-shared","state":true}]})),
    )?;
    Ok(())
}

fn restore(qmp: &mut Qmp, state: &Path) -> Result<Value, String> {
    enable_ignore_shared(qmp)?;
    qmp.execute(
        "migrate-incoming",
        Some(json!({"uri":format!("file:{}", state.display())})),
    )?;
    let result = wait_migration(qmp)?;
    if qmp.execute("query-status", None)?["status"] == "paused" {
        qmp.execute("cont", None)?;
    }
    Ok(result)
}

fn parse_qemu_vcpu_indexes(cpus: &Value, expected: u8) -> Result<Vec<u64>, String> {
    let cpus = cpus
        .as_array()
        .ok_or_else(|| "QMP query-cpus-fast did not return an array".to_string())?;
    if cpus.len() != usize::from(expected) {
        return Err(format!(
            "QMP reported {} vCPUs, expected {expected}",
            cpus.len()
        ));
    }
    let mut indexes = cpus
        .iter()
        .map(|cpu| {
            cpu["cpu-index"]
                .as_u64()
                .ok_or_else(|| "QMP query-cpus-fast entry omitted a valid cpu-index".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    indexes.sort_unstable();
    let expected_indexes = (0..u64::from(expected)).collect::<Vec<_>>();
    if indexes != expected_indexes {
        return Err(format!(
            "QMP vCPU indexes were {indexes:?}, expected {expected_indexes:?}"
        ));
    }
    Ok(indexes)
}

fn add_nic(qmp: &mut Qmp, mac: &str) -> Result<(), String> {
    qmp.execute(
        "device_add",
        Some(json!({"driver":"virtio-net-pci","bus":"rp1","netdev":"net0","mac":mac,"id":"nic0"})),
    )?;
    Ok(())
}

fn stop_and_verify(qmp: &mut Qmp) -> Result<bool, String> {
    qmp.execute("stop", None)?;
    let state = qmp.execute("query-status", None)?;
    let status = state["status"]
        .as_str()
        .ok_or("QMP query-status omitted guest status after stop")?;
    if status != "paused" {
        return Err(format!("QMP stop left guest in unexpected state {status}"));
    }
    Ok(true)
}

fn resume_and_verify(qmp: &mut Qmp) -> Result<bool, String> {
    qmp.execute("cont", None)?;
    let state = qmp.execute("query-status", None)?;
    let status = state["status"]
        .as_str()
        .ok_or("QMP query-status omitted guest status after resume")?;
    if status != "running" {
        return Err(format!("QMP cont left guest in unexpected state {status}"));
    }
    Ok(true)
}

fn qmp_status(qmp: &mut Qmp) -> Result<String, String> {
    qmp.execute("query-status", None)?["status"]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| "QMP query-status omitted guest status".into())
}

fn ensure_qmp_running(qmp: &mut Qmp) -> Result<(), String> {
    match qmp_status(qmp)?.as_str() {
        "running" => Ok(()),
        "paused" => {
            resume_and_verify(qmp)?;
            Ok(())
        }
        status => Err(format!(
            "cannot restore QEMU from unexpected status {status}"
        )),
    }
}

fn run_sibling_timer_isolation(
    aq: &mut Qmp,
    bq: &mut Qmp,
    aserial: &mut Serial,
    bserial: &mut Serial,
) -> Result<(bool, Value), String> {
    const TRIALS_PER_DIRECTION: usize = 3;
    const PAUSE_MS: u64 = 1_200;
    aserial.command("timer-start", "TIMER-STARTED ")?;
    bserial.command("timer-start", "TIMER-STARTED ")?;

    let mut trials = Vec::with_capacity(TRIALS_PER_DIRECTION * 2);
    let mut all_verified = true;
    for trial_index in 1..=TRIALS_PER_DIRECTION {
        for pause_a in [true, false] {
            let result = if pause_a {
                run_one_sibling_timer_trial("a", aq, "b", bq, bserial, trial_index, PAUSE_MS)
            } else {
                run_one_sibling_timer_trial("b", bq, "a", aq, aserial, trial_index, PAUSE_MS)
            };
            let mut detail = match result {
                Ok(detail) => detail,
                Err(error) => {
                    all_verified = false;
                    json!({
                        "trial": trial_index,
                        "paused_clone": if pause_a {"a"} else {"b"},
                        "sibling_clone": if pause_a {"b"} else {"a"},
                        "requested_pause_ms": PAUSE_MS,
                        "error": error,
                        "verified": false
                    })
                }
            };
            let verified = detail["verified"].as_bool().unwrap_or(false);
            all_verified &= verified;
            trials.push(std::mem::take(&mut detail));
        }
    }
    // A final pair check prevents a failed trial from leaving either owned VM paused.
    ensure_qmp_running(aq)?;
    ensure_qmp_running(bq)?;
    Ok((
        all_verified,
        json!({
            "requested": true,
            "timerfd_interval_ms": 10,
            "trials_per_direction": TRIALS_PER_DIRECTION,
            "trials": trials,
            "verified": all_verified,
            "interpretation": "timerfd expiration counts and ping responsiveness were sampled while the sibling QMP status was paused; this does not claim exact interrupt delivery timing"
        }),
    ))
}

fn run_one_sibling_timer_trial(
    paused_name: &str,
    paused_qmp: &mut Qmp,
    sibling_name: &str,
    sibling_qmp: &mut Qmp,
    sibling_serial: &mut Serial,
    trial_index: usize,
    pause_ms: u64,
) -> Result<Value, String> {
    let before_response = sibling_serial.command("timer-read", "TIMER-EXPIRATIONS ")?;
    let before = parse_guest_timer_expirations(&before_response)?;
    let loc_before_response =
        sibling_serial.command("local-timer-interrupts-read", "LOCAL-TIMER-INTERRUPTS ")?;
    let loc_before = parse_guest_local_timer_interrupts(&loc_before_response)?;
    let loc_per_cpu_before = parse_guest_local_timer_interrupts_per_cpu(&loc_before_response)?;
    let result = (|| -> Result<Value, String> {
        stop_and_verify(paused_qmp)?;
        let paused_status = qmp_status(paused_qmp)?;
        let sibling_status = qmp_status(sibling_qmp)?;
        if paused_status != "paused" || sibling_status != "running" {
            return Err(format!(
                "unexpected statuses during pause: target={paused_status}, sibling={sibling_status}"
            ));
        }
        let started = Instant::now();
        thread::sleep(Duration::from_millis(pause_ms));
        let timer_response = sibling_serial.command("timer-read", "TIMER-EXPIRATIONS ")?;
        let after = parse_guest_timer_expirations(&timer_response)?;
        let loc_after_response =
            sibling_serial.command("local-timer-interrupts-read", "LOCAL-TIMER-INTERRUPTS ")?;
        let loc_after = parse_guest_local_timer_interrupts(&loc_after_response)?;
        let loc_per_cpu_after = parse_guest_local_timer_interrupts_per_cpu(&loc_after_response)?;
        let ping = sibling_serial.command("ping", "PONG")?;
        let interval_ns = started.elapsed().as_nanos();
        let paused_status_after_sample = qmp_status(paused_qmp)?;
        let sibling_status_after_sample = qmp_status(sibling_qmp)?;
        let delta = after
            .checked_sub(before)
            .ok_or_else(|| format!("sibling timerfd count decreased from {before} to {after}"))?;
        let loc_delta = loc_before
            .zip(loc_after)
            .and_then(|(before, after)| after.checked_sub(before));
        let loc_per_cpu_delta = match (&loc_per_cpu_before, &loc_per_cpu_after) {
            (Some(before), Some(after)) if before.len() == after.len() => before
                .iter()
                .zip(after)
                .map(|(before, after)| after.checked_sub(*before))
                .collect::<Option<Vec<_>>>(),
            _ => None,
        };
        let interval_ok = (1_000_000_000..=2_000_000_000).contains(&interval_ns);
        let verified = interval_ok
            && delta > 0
            && ping.trim() == "PONG"
            && paused_status_after_sample == "paused"
            && sibling_status_after_sample == "running";
        Ok(json!({
            "trial": trial_index,
            "paused_clone": paused_name,
            "sibling_clone": sibling_name,
            "requested_pause_ms": pause_ms,
            "host_monotonic_interval_ns": interval_ns,
            "sibling_timerfd_expirations_before": before,
            "sibling_timerfd_expirations_after": after,
            "sibling_timerfd_expirations_delta": delta,
            "sibling_local_timer_interrupts_before": loc_before,
            "sibling_local_timer_interrupts_after": loc_after,
            "sibling_local_timer_interrupts_delta": loc_delta,
            "sibling_local_timer_interrupts_per_cpu_before": loc_per_cpu_before,
            "sibling_local_timer_interrupts_per_cpu_after": loc_per_cpu_after,
            "sibling_local_timer_interrupts_per_cpu_delta": loc_per_cpu_delta,
            "sibling_ping_response": ping.trim(),
            "paused_clone_qmp_status_during_sample": paused_status_after_sample,
            "sibling_qmp_status_during_sample": sibling_status_after_sample,
            "paused_clone_qmp_status_after_resume": "pending",
            "verified": verified
        }))
    })();
    // Recover even if a command fails after QMP accepted `stop`.
    let recovery = ensure_qmp_running(paused_qmp);
    if let Err(recovery_error) = recovery {
        return Err(format!(
            "failed to restore paused clone {paused_name} after timer trial: {recovery_error}"
        ));
    }
    let mut detail = result?;
    let resumed_status = qmp_status(paused_qmp)?;
    detail["paused_clone_qmp_status_after_resume"] = json!(resumed_status);
    detail["verified"] = json!(detail["verified"] == true && resumed_status == "running");
    Ok(detail)
}

fn freeze_translation_traces(vms: &[Vm], logs: &[Option<PathBuf>]) -> Result<Vec<u64>, String> {
    if vms.len() != logs.len() {
        return Err("translation trace boundary must include one log per VM".into());
    }
    let mut offsets = Vec::with_capacity(vms.len());
    for (vm, log) in vms.iter().zip(logs) {
        let mut qmp = vm.qmp()?;
        stop_and_verify(&mut qmp)?;
        let offset = log
            .as_ref()
            .map(|path| {
                fs::metadata(path)
                    .map(|metadata| metadata.len())
                    .map_err(|error| format!("measure TCG trace {}: {error}", path.display()))
            })
            .transpose()?
            .unwrap_or(0);
        offsets.push(offset);
    }
    for vm in vms {
        let mut qmp = vm.qmp()?;
        resume_and_verify(&mut qmp)?;
    }
    Ok(offsets)
}

fn summarize_translation_phase(trace: &str, start: u64, end: u64) -> Result<Value, String> {
    let start = usize::try_from(start).map_err(|_| "TCG trace offset exceeds usize")?;
    let end = usize::try_from(end).map_err(|_| "TCG trace offset exceeds usize")?;
    if start > end || end > trace.len() {
        return Err(format!("invalid TCG trace phase range {start}..{end}"));
    }
    let phase = trace
        .get(start..end)
        .ok_or("TCG trace phase boundary is not a UTF-8 boundary")?;
    if !phase
        .lines()
        .any(|line| line.starts_with("translate_block "))
    {
        return Ok(json!({
            "status":"no_translation_events",
            "start_log_byte":start,
            "end_log_byte":end,
            "log_bytes":end-start
        }));
    }
    let summary = crate::metrics::parse_tcg_translation_summary(phase)?;
    Ok(json!({
        "status":"recorded",
        "start_log_byte":start,
        "end_log_byte":end,
        "log_bytes":end-start,
        "translation_block_events":summary.translation_block_events,
        "unique_guest_pc_count":summary.unique_guest_pc_count,
        "events_at_guest_pcs_seen_multiple_times":summary.events_at_guest_pcs_seen_multiple_times,
        "guest_pcs_seen_multiple_times":summary.guest_pcs_seen_multiple_times,
        "max_events_for_one_guest_pc":summary.max_events_for_one_guest_pc,
        "guest_pc_metric_interpretation":summary.interpretation,
        "generated_block_events":summary.generated_block_events,
        "generated_host_code_bytes_cumulative":summary.generated_host_code_bytes_cumulative,
        "translation_start_completion_event_count_delta":summary.translation_start_completion_event_count_delta,
        "generated_translation_wall_duration_us_cumulative":summary.generated_translation_wall_duration_us_cumulative,
        "generated_translation_wall_duration_us_max":summary.generated_translation_wall_duration_us_max
    }))
}

fn parse_qemu_gprs(output: &str) -> Result<std::collections::BTreeMap<String, u64>, String> {
    const GPRS: [&str; 16] = [
        "RAX", "RBX", "RCX", "RDX", "RSI", "RDI", "RSP", "RBP", "R8", "R9", "R10", "R11", "R12",
        "R13", "R14", "R15",
    ];
    let fields: Vec<_> = output.split_ascii_whitespace().collect();
    let mut registers = std::collections::BTreeMap::new();
    let mut current_cpu = None;
    let mut index = 0;
    while index < fields.len() {
        let field = fields[index];
        if let Some(cpu) = field.strip_prefix("CPU#") {
            current_cpu = Some(
                cpu.parse::<u8>()
                    .map_err(|error| format!("invalid QEMU monitor CPU header: {error}"))?,
            );
            index += 1;
            continue;
        }
        let register = if let Some((name, value)) = field.split_once('=') {
            index += 1;
            Some((name, value))
        } else if GPRS.contains(&field) {
            match fields.get(index + 1).copied() {
                Some("=") => {
                    index += 3;
                    fields
                        .get(index.saturating_sub(1))
                        .copied()
                        .map(|value| (field, value))
                }
                Some(value) if value.starts_with('=') => {
                    index += 2;
                    Some((field, value.trim_start_matches('=')))
                }
                _ => {
                    index += 1;
                    None
                }
            }
        } else {
            index += 1;
            None
        };
        let Some((name, value)) = register else {
            continue;
        };
        if !GPRS.contains(&name) {
            continue;
        }
        let value = value
            .strip_prefix("0x")
            .or_else(|| value.strip_prefix("0X"))
            .unwrap_or(value);
        let value = u64::from_str_radix(value, 16)
            .map_err(|error| format!("invalid QEMU {name} register value: {error}"))?;
        let name = current_cpu
            .map(|cpu| format!("CPU#{cpu}:{name}"))
            .unwrap_or_else(|| name.to_string());
        registers.insert(name, value);
    }
    if registers.is_empty() {
        return Err("QEMU monitor output contained no x86-64 general-purpose registers".into());
    }
    Ok(registers)
}

fn parse_qemu_control_registers(
    output: &str,
) -> Result<std::collections::BTreeMap<String, u64>, String> {
    const REQUIRED: [&str; 5] = ["CR0", "CR2", "CR3", "CR4", "EFER"];
    let mut current_cpu = None;
    let mut cpu_indexes = Vec::new();
    let mut registers = std::collections::BTreeMap::new();
    for line in output.lines() {
        if let Some(index) = line.trim().strip_prefix("CPU#") {
            let index = index
                .parse::<u8>()
                .map_err(|error| format!("invalid QEMU monitor CPU header: {error}"))?;
            current_cpu = Some(index);
            cpu_indexes.push(index);
        }
        let Some(cpu) = current_cpu else {
            continue;
        };
        for field in line.split_ascii_whitespace() {
            let Some((name, value)) = field.split_once('=') else {
                continue;
            };
            if !REQUIRED.contains(&name) {
                continue;
            }
            let value = value
                .strip_prefix("0x")
                .or_else(|| value.strip_prefix("0X"))
                .unwrap_or(value);
            let value = u64::from_str_radix(value, 16)
                .map_err(|error| format!("invalid QEMU {name} control-register value: {error}"))?;
            let key = format!("CPU#{cpu}:{name}");
            if registers.insert(key.clone(), value).is_some() {
                return Err(format!("QEMU register output repeated {key}"));
            }
        }
    }
    cpu_indexes.sort_unstable();
    cpu_indexes.dedup();
    if cpu_indexes.is_empty() {
        return Err("QEMU monitor output contained no CPU register blocks".into());
    }
    parse_qemu_monitor_cpu_indexes(output, cpu_indexes.len() as u8)?;
    for cpu in cpu_indexes {
        for name in REQUIRED {
            let key = format!("CPU#{cpu}:{name}");
            if !registers.contains_key(&key) {
                return Err(format!("QEMU CPU#{cpu} register output omitted {name}"));
            }
        }
    }
    Ok(registers)
}

fn parse_qemu_monitor_cpu_indexes(output: &str, expected: u8) -> Result<Vec<u8>, String> {
    let mut indexes = Vec::new();
    for line in output.lines() {
        let Some(cpu) = line.trim().strip_prefix("CPU#") else {
            continue;
        };
        let index = cpu
            .parse::<u8>()
            .map_err(|error| format!("invalid QEMU monitor CPU header: {error}"))?;
        if indexes.contains(&index) {
            return Err(format!("QEMU monitor repeated CPU#{index} register block"));
        }
        indexes.push(index);
    }
    indexes.sort_unstable();
    let expected_indexes = (0..expected).collect::<Vec<_>>();
    if indexes != expected_indexes {
        return Err(format!(
            "QEMU monitor reported CPU blocks {indexes:?}, expected {expected_indexes:?}"
        ));
    }
    Ok(indexes)
}

fn parse_qemu_cpls_by_cpu(output: &str) -> Result<std::collections::BTreeMap<u8, u8>, String> {
    let mut current_cpu = None;
    let mut cpls = std::collections::BTreeMap::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(index) = trimmed.strip_prefix("CPU#") {
            current_cpu = Some(
                index
                    .parse::<u8>()
                    .map_err(|error| format!("invalid QEMU CPU header {trimmed:?}: {error}"))?,
            );
        }
        let Some(value) = trimmed
            .split_ascii_whitespace()
            .find_map(|field| field.strip_prefix("CPL="))
        else {
            continue;
        };
        let cpu = current_cpu.ok_or("QEMU CPL appeared before a CPU header")?;
        let cpl = value
            .parse::<u8>()
            .map_err(|error| format!("invalid QEMU CPL for CPU {cpu}: {error}"))?;
        if cpls.insert(cpu, cpl).is_some() {
            return Err(format!("QEMU register output repeated CPL for CPU {cpu}"));
        }
    }
    if cpls.is_empty() {
        return Err("QEMU register output omitted per-CPU CPL fields".into());
    }
    Ok(cpls)
}

fn parse_qemu_lapic_tpr(output: &str) -> Result<u8, String> {
    let value = output
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .find_map(|fields| (fields[0] == "TPR").then_some(fields[1]))
        .ok_or_else(|| "QEMU LAPIC output omitted TPR".to_string())?;
    let value = value
        .strip_prefix("0x")
        .ok_or_else(|| format!("invalid QEMU LAPIC TPR value: {value}"))?;
    u8::from_str_radix(value, 16).map_err(|error| format!("invalid QEMU LAPIC TPR: {error}"))
}

fn parse_qemu_lapic_bitmap_pending(output: &str, register: &str) -> Result<bool, String> {
    let line = output
        .lines()
        .find(|line| line.trim_start().starts_with(register))
        .ok_or_else(|| format!("QEMU LAPIC output omitted {register}"))?;
    if line.contains("(none)") {
        return Ok(false);
    }
    let mut fields: Vec<_> = line.split_ascii_whitespace().skip(1).collect();
    if fields.is_empty()
        && let Some((_, bitmap)) = line.split_once('=')
    {
        fields.push(bitmap);
    }
    if fields.is_empty() {
        return Err("QEMU LAPIC IRR output contained no bitmap".into());
    }
    let mut found_bitmap = false;
    for field in fields {
        let bitmap = field.rsplit_once('=').map_or(field, |(_, value)| value);
        let bitmap = bitmap
            .trim_matches(|character: char| !character.is_ascii_hexdigit() && character != 'x');
        let Some(hex) = bitmap.strip_prefix("0x") else {
            continue;
        };
        let value = u32::from_str_radix(hex, 16)
            .map_err(|error| format!("invalid QEMU LAPIC {register} bitmap {bitmap}: {error}"))?;
        found_bitmap = true;
        if value != 0 {
            return Ok(true);
        }
    }
    if found_bitmap {
        Ok(false)
    } else {
        Err(format!(
            "QEMU LAPIC {register} output contained no recognizable bitmap"
        ))
    }
}

fn parse_qemu_lapic_irr_pending(output: &str) -> Result<bool, String> {
    parse_qemu_lapic_bitmap_pending(output, "IRR")
}

fn parse_qemu_lapic_isr_pending(output: &str) -> Result<bool, String> {
    parse_qemu_lapic_bitmap_pending(output, "ISR")
}

fn parse_qemu_ioapic_irr_pending(output: &str) -> Result<bool, String> {
    let ioapic = output
        .find("ioapic0:")
        .map(|index| &output[index..])
        .ok_or("QEMU PIC output omitted ioapic0")?;
    let irr_line = ioapic
        .lines()
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with("pic"))
        .find(|line| line.trim_start().starts_with("IRR"))
        .ok_or("QEMU PIC output omitted IOAPIC IRR")?;
    parse_qemu_lapic_irr_pending(irr_line)
}

fn parse_qemu_pending_interrupt_state(lapic: &str, pic: &str) -> Result<bool, String> {
    Ok(parse_qemu_lapic_irr_pending(lapic)? || parse_qemu_ioapic_irr_pending(pic)?)
}

fn parse_qemu_segment_base(output: &str, segment: &str) -> Result<u64, String> {
    for line in output.lines() {
        let Some(rest) = line.trim_start().strip_prefix(segment) else {
            continue;
        };
        let fields: Vec<_> = rest.split_ascii_whitespace().collect();
        let base_index = match fields.as_slice() {
            [equals, ..] if *equals == "=" => 2,
            [selector, ..] if selector.starts_with('=') => 1,
            [..] => 1,
        };
        let Some(value) = fields.get(base_index) else {
            return Err(format!("QEMU {segment} segment output omitted its base"));
        };
        let value = value
            .strip_prefix("0x")
            .or_else(|| value.strip_prefix("0X"))
            .unwrap_or(value);
        return u64::from_str_radix(value, 16)
            .map_err(|error| format!("invalid QEMU {segment} segment base: {error}"));
    }
    Err(format!("QEMU monitor output omitted the {segment} segment"))
}

fn parse_qemu_user_segment_base(
    output: &str,
    segment: &str,
    expected_base: u64,
) -> Result<(u8, u64), String> {
    let cpls = parse_qemu_cpls_by_cpu(output)?;
    let mut current_cpu = None;
    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(index) = trimmed.strip_prefix("CPU#") {
            current_cpu = Some(index.parse::<u8>().map_err(|error| error.to_string())?);
            continue;
        }
        if !trimmed.starts_with(segment) {
            continue;
        }
        let cpu = current_cpu.ok_or("QEMU segment appeared before a CPU header")?;
        let base = parse_qemu_segment_base(&format!("{trimmed}\n"), segment)?;
        if cpls.get(&cpu) == Some(&3) && base == expected_base {
            return Ok((cpu, base));
        }
    }
    Err(format!(
        "QEMU did not report expected {segment} base 0x{expected_base:x} on a userspace vCPU; CPL by CPU: {cpls:?}"
    ))
}

fn parse_rtc_alarm_reply(reply: &str) -> Result<(u64, u8), String> {
    let mut fields = reply.split_whitespace();
    if fields.next() != Some("RTC-ALARM-FIRED") {
        return Err(format!("guest RTC alarm did not fire: {reply}"));
    }
    let mut events = None;
    let mut flags = None;
    for field in fields {
        if let Some(value) = field.strip_prefix("events=") {
            events = Some(value.parse::<u64>().map_err(|error| error.to_string())?);
        } else if let Some(value) = field.strip_prefix("flags=") {
            flags = Some(value.parse::<u8>().map_err(|error| error.to_string())?);
        }
    }
    Ok((
        events.ok_or_else(|| format!("RTC alarm event count missing: {reply}"))?,
        flags.ok_or_else(|| format!("RTC alarm flags missing: {reply}"))?,
    ))
}

fn rtc_alarm_arm(serial: &mut Serial) -> String {
    serial
        .send("rtc-alarm 5")
        .and_then(|()| serial.expect("RTC-ALARM-", Duration::from_secs(5)))
        .unwrap_or_else(|error| format!("RTC-ALARM-UNAVAILABLE {error}"))
}

fn rtc_alarm_collect(serial: &mut Serial) -> String {
    serial
        .expect("RTC-ALARM-", Duration::from_secs(22))
        .unwrap_or_else(|error| format!("RTC-ALARM-UNKNOWN {error}"))
}

fn rtc_pause_sample(
    serial: &mut Serial,
    qmp: &mut Qmp,
    elapsed_ms: u64,
) -> Result<RtcPauseSample, String> {
    let reply = serial.command("rtc-alarm-diagnostic-read", "RTC-ALARM-STATE ")?;
    let reading = parse_rtc_pause_reading(&reply)?;
    Ok(RtcPauseSample {
        elapsed_ms,
        state: reading.state,
        guest_epoch_seconds: reading.guest_epoch_seconds,
        rtc_time_of_day: reading.rtc_time_of_day,
        alarm_time_of_day: reading.alarm_time_of_day,
        qmp_status: Some(qmp_status(qmp)?),
        interrupt_count: reading.interrupt_count,
        alarm_enabled: reading.alarm_enabled,
        alarm_pending: reading.alarm_pending,
        alarm_events: reading.alarm_events,
        alarm_flags: reading.alarm_flags,
    })
}

fn rtc_pause_sample_json(sample: &RtcPauseSample) -> Value {
    json!({
        "host_elapsed_since_resume_ms": sample.elapsed_ms,
        "alarm_wait_state": sample.state,
        "guest_rtc_epoch_seconds": sample.guest_epoch_seconds,
        "rtc_time_of_day": sample.rtc_time_of_day,
        "alarm_time_of_day": sample.alarm_time_of_day,
        "qmp_status": sample.qmp_status,
        "rtc_interrupt_count": sample.interrupt_count,
        "alarm_enabled": sample.alarm_enabled,
        "alarm_pending": sample.alarm_pending,
        "alarm_events": sample.alarm_events,
        "alarm_flags": sample.alarm_flags
    })
}

fn run_rtc_pause_diagnostic(
    aq: &mut Qmp,
    bq: &mut Qmp,
    aserial: &mut Serial,
    bserial: &mut Serial,
    clock: RtcClock,
) -> Result<Value, String> {
    const ALARM_DELAY_SECONDS: u32 = 5;
    const PAUSE_SECONDS: u64 = 7;
    const OBSERVATION_SECONDS: u64 = 12;
    const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
    let diagnostic_started = Instant::now();

    let arm_command = format!("rtc-alarm-diagnostic-arm {ALARM_DELAY_SECONDS}");
    bserial.send(&arm_command)?;
    aserial.send(&arm_command)?;
    let b_armed_reply = bserial.expect("RTC-ALARM-ARMED", Duration::from_secs(5))?;
    let a_armed_reply = aserial.expect("RTC-ALARM-ARMED", Duration::from_secs(5))?;
    let b_initial = parse_rtc_pause_reading(&b_armed_reply)?;
    let a_initial = parse_rtc_pause_reading(&a_armed_reply)?;
    let a_deadline = rtc_alarm_deadline_epoch(&a_initial);
    let b_deadline = rtc_alarm_deadline_epoch(&b_initial);

    let mut need_resume_a = false;
    let mut b_during_pause = None;
    let trial = (|| -> Result<RtcPauseTrial, String> {
        let stop_request_elapsed_ms = diagnostic_started.elapsed().as_millis() as u64;
        need_resume_a = true;
        stop_and_verify(aq)?;
        let a_status_after_stop = qmp_status(aq)?;
        let b_status_while_a_paused = qmp_status(bq)?;
        if a_status_after_stop != "paused" || b_status_while_a_paused != "running" {
            return Err(format!(
                "unexpected QMP statuses at pause boundary: A={a_status_after_stop}, B={b_status_while_a_paused}"
            ));
        }
        let pause_confirmed_elapsed_ms = diagnostic_started.elapsed().as_millis() as u64;
        thread::sleep(Duration::from_secs(PAUSE_SECONDS));
        let b_ping_during_pause = bserial.command("ping", "PONG")?;
        let b_reading_during_pause =
            rtc_pause_sample(bserial, bq, diagnostic_started.elapsed().as_millis() as u64)?;
        if b_reading_during_pause.qmp_status.as_deref() != Some("running") {
            return Err("running control B was not QMP-running during A pause".into());
        }
        b_during_pause = Some(json!({
            "qmp_status":b_reading_during_pause.qmp_status,
            "ping_response":b_ping_during_pause,
            "sample":rtc_pause_sample_json(&b_reading_during_pause)
        }));

        resume_and_verify(aq)?;
        need_resume_a = false;
        let resume_confirmed_elapsed_ms = diagnostic_started.elapsed().as_millis() as u64;
        let resumed_at = Instant::now();
        let mut a_samples = Vec::new();
        let mut b_samples = Vec::new();
        loop {
            let elapsed_ms = resumed_at.elapsed().as_millis() as u64;
            a_samples.push(rtc_pause_sample(aserial, aq, elapsed_ms)?);
            b_samples.push(rtc_pause_sample(bserial, bq, elapsed_ms)?);
            if elapsed_ms >= OBSERVATION_SECONDS * 1_000 {
                break;
            }
            thread::sleep(SAMPLE_INTERVAL);
        }
        Ok((
            a_samples,
            b_samples,
            stop_request_elapsed_ms,
            pause_confirmed_elapsed_ms,
            resume_confirmed_elapsed_ms,
        ))
    })();
    if need_resume_a {
        ensure_qmp_running(aq)?;
    }
    let (
        a_samples,
        b_samples,
        stop_request_elapsed_ms,
        pause_confirmed_elapsed_ms,
        resume_confirmed_elapsed_ms,
    ) = trial?;
    let a_classification = classify_rtc_pause(
        a_initial.guest_epoch_seconds,
        a_deadline,
        a_initial.interrupt_count,
        a_initial.rtc_time_of_day.as_deref(),
        &a_samples,
    );
    let b_classification = classify_rtc_pause(
        b_initial.guest_epoch_seconds,
        b_deadline,
        b_initial.interrupt_count,
        b_initial.rtc_time_of_day.as_deref(),
        &b_samples,
    );
    let a_qmp_after = qmp_status(aq)?;
    let b_qmp_after = qmp_status(bq)?;
    Ok(json!({
        "clock_mode":clock.qemu_value(),
        "alarm_delay_seconds":ALARM_DELAY_SECONDS,
        "pause_duration_target_seconds":PAUSE_SECONDS,
        "observation_window_seconds":OBSERVATION_SECONDS,
        "paused_clone":"a",
        "running_control_clone":"b",
        "qmp_timestamps_ms_from_diagnostic_start":{
            "stop_request":stop_request_elapsed_ms,
            "pause_confirmation":pause_confirmed_elapsed_ms,
            "resume_confirmation":resume_confirmed_elapsed_ms
        },
        "paused_clone_qmp_status_after_trial":a_qmp_after,
        "control_clone_qmp_status_after_trial":b_qmp_after,
        "a_before_pause":{"arm_reply":a_armed_reply,"parsed":{
            "alarm_wait_state":a_initial.state,
            "guest_rtc_epoch_seconds":a_initial.guest_epoch_seconds,
            "rtc_time_of_day":a_initial.rtc_time_of_day,
            "alarm_time_of_day":a_initial.alarm_time_of_day,
            "alarm_deadline_epoch_seconds":a_deadline,
            "alarm_enabled":a_initial.alarm_enabled,
            "alarm_pending":a_initial.alarm_pending,
            "rtc_interrupt_count":a_initial.interrupt_count
        }},
        "b_running_control_before_pause":{"arm_reply":b_armed_reply,"parsed":{
            "alarm_wait_state":b_initial.state,
            "guest_rtc_epoch_seconds":b_initial.guest_epoch_seconds,
            "rtc_time_of_day":b_initial.rtc_time_of_day,
            "alarm_time_of_day":b_initial.alarm_time_of_day,
            "alarm_deadline_epoch_seconds":b_deadline,
            "alarm_enabled":b_initial.alarm_enabled,
            "alarm_pending":b_initial.alarm_pending,
            "rtc_interrupt_count":b_initial.interrupt_count
        }},
        "control_sample_while_a_paused":b_during_pause,
        "paused_clone_samples_after_resume":a_samples.iter().map(rtc_pause_sample_json).collect::<Vec<_>>(),
        "control_clone_samples":b_samples.iter().map(rtc_pause_sample_json).collect::<Vec<_>>(),
        "paused_clone_classification":{"result":a_classification.0,"reason":a_classification.1},
        "control_clone_classification":{"result":b_classification.0,"reason":b_classification.1},
        "interpretation":"guest RTC epoch, alarm state, poll-event count, and RTC interrupt count are observations; a missing field remains unknown"
    }))
}

fn rtc_alarm_observation(reply: &str) -> Value {
    match parse_rtc_alarm_reply(reply) {
        Ok((events, flags)) => json!({
            "response":reply,
            "interrupt_events":events,
            "interrupt_flags":flags,
            "alarm_flag_observed":flags & 0x20 != 0
        }),
        Err(_) => json!({
            "response":reply,
            "interrupt_events":Value::Null,
            "interrupt_flags":Value::Null,
            "alarm_flag_observed":false
        }),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RtcPauseReading {
    state: Option<String>,
    guest_epoch_seconds: Option<u64>,
    alarm_time_of_day: Option<String>,
    rtc_time_of_day: Option<String>,
    alarm_enabled: Option<bool>,
    alarm_pending: Option<bool>,
    interrupt_count: Option<u64>,
    alarm_events: Option<u64>,
    alarm_flags: Option<u8>,
}

fn rtc_field<'a>(reply: &'a str, name: &str) -> Option<&'a str> {
    reply
        .split_whitespace()
        .find_map(|token| token.strip_prefix(&format!("{name}=")))
        .filter(|value| !value.is_empty() && *value != "UNKNOWN")
}

fn parse_optional_bool(value: Option<&str>) -> Option<bool> {
    match value? {
        "yes" => Some(true),
        "no" => Some(false),
        _ => None,
    }
}

fn parse_rtc_pause_reading(reply: &str) -> Result<RtcPauseReading, String> {
    if !reply.starts_with("RTC-ALARM-ARMED") && !reply.starts_with("RTC-ALARM-STATE") {
        return Err(format!("invalid RTC diagnostic reply {reply:?}"));
    }
    Ok(RtcPauseReading {
        state: rtc_field(reply, "state").map(str::to_owned),
        guest_epoch_seconds: rtc_field(reply, "rtc_epoch_seconds")
            .and_then(|value| value.parse().ok()),
        alarm_time_of_day: rtc_field(reply, "alarm_time")
            .map(str::to_owned)
            .or_else(|| rtc_field(reply, "rtc_alarm").map(str::to_owned)),
        rtc_time_of_day: rtc_field(reply, "rtc_now").map(str::to_owned),
        alarm_enabled: parse_optional_bool(rtc_field(reply, "alarm_IRQ")),
        alarm_pending: parse_optional_bool(rtc_field(reply, "alrm_pending")),
        interrupt_count: rtc_field(reply, "rtc_interrupt_count")
            .and_then(|value| value.parse().ok()),
        alarm_events: rtc_field(reply, "events").and_then(|value| value.parse().ok()),
        alarm_flags: rtc_field(reply, "flags").and_then(|value| value.parse().ok()),
    })
}

fn rtc_time_of_day_seconds(value: &str) -> Option<u64> {
    let mut parts = value.split(':');
    let hour = parts.next()?.parse::<u64>().ok()?;
    let minute = parts.next()?.parse::<u64>().ok()?;
    let second = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    Some(hour * 3600 + minute * 60 + second)
}

fn rtc_alarm_deadline_epoch(reading: &RtcPauseReading) -> Option<u64> {
    let now_epoch = reading.guest_epoch_seconds?;
    let now = rtc_time_of_day_seconds(reading.rtc_time_of_day.as_deref()?)?;
    let alarm = rtc_time_of_day_seconds(reading.alarm_time_of_day.as_deref()?)?;
    let delta = (alarm + 86_400 - now) % 86_400;
    (delta > 0).then(|| now_epoch.checked_add(delta)).flatten()
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RtcPauseSample {
    elapsed_ms: u64,
    state: Option<String>,
    guest_epoch_seconds: Option<u64>,
    rtc_time_of_day: Option<String>,
    alarm_time_of_day: Option<String>,
    qmp_status: Option<String>,
    interrupt_count: Option<u64>,
    alarm_enabled: Option<bool>,
    alarm_pending: Option<bool>,
    alarm_events: Option<u64>,
    alarm_flags: Option<u8>,
}

type RtcPauseTrial = (Vec<RtcPauseSample>, Vec<RtcPauseSample>, u64, u64, u64);

fn classify_rtc_pause(
    initial_epoch: Option<u64>,
    deadline_epoch: Option<u64>,
    initial_interrupt_count: Option<u64>,
    initial_rtc_time_of_day: Option<&str>,
    samples: &[RtcPauseSample],
) -> (&'static str, &'static str) {
    if samples.iter().any(|sample| {
        sample.alarm_events.is_some_and(|events| events > 0)
            || sample.alarm_flags.is_some_and(|flags| flags & 0x20 != 0)
    }) {
        return ("delivered", "RTC alarm poll event or RTC_AF flag observed");
    }
    let Some(deadline_epoch) = deadline_epoch else {
        return (
            "inconclusive",
            "alarm deadline could not be derived from guest RTC fields",
        );
    };
    let Some(last) = samples.last() else {
        return (
            "inconclusive",
            "no post-resume guest RTC samples were collected",
        );
    };
    let last_epoch = last.guest_epoch_seconds.or_else(|| {
        let initial_epoch = initial_epoch?;
        let initial_time = rtc_time_of_day_seconds(initial_rtc_time_of_day?)?;
        let current_time = rtc_time_of_day_seconds(last.rtc_time_of_day.as_deref()?)?;
        Some(initial_epoch + (current_time + 86_400 - initial_time) % 86_400)
    });
    let Some(last_epoch) = last_epoch else {
        return ("inconclusive", "guest RTC epoch is unknown");
    };
    if last_epoch < deadline_epoch {
        let stopped = initial_epoch.is_some_and(|initial| {
            samples
                .iter()
                .filter_map(|sample| sample.guest_epoch_seconds)
                .all(|epoch| epoch == initial)
        });
        return if stopped {
            (
                "deadline_not_reached",
                "guest RTC did not advance during the observation window",
            )
        } else {
            (
                "deadline_not_reached",
                "final guest RTC sample is before the alarm deadline",
            )
        };
    }
    let _generic_interrupt_count_delta = initial_interrupt_count
        .zip(last.interrupt_count)
        .map(|(before, after)| after.saturating_sub(before));
    let no_alarm_event = (last.alarm_events == Some(0) && last.alarm_flags == Some(0))
        || last.state.as_deref() == Some("armed");
    if no_alarm_event && last.alarm_pending == Some(false) && last.alarm_enabled == Some(true) {
        return (
            "passed_without_observed_delivery",
            "guest RTC passed the deadline, the alarm worker remained armed, and no alarm is pending",
        );
    }
    (
        "inconclusive",
        "RTC deadline passed but alarm-specific delivery evidence or pending state is incomplete",
    )
}

fn qemu_register_snapshot(
    qmp: &mut Qmp,
    expected_vcpus: u8,
) -> Result<(std::collections::BTreeMap<String, u64>, String), String> {
    let output = qmp.execute(
        "human-monitor-command",
        Some(json!({"command-line":"info registers -a"})),
    )?;
    let output = output
        .as_str()
        .ok_or("QMP human-monitor-command returned non-text register output")?;
    parse_qemu_monitor_cpu_indexes(output, expected_vcpus)?;
    Ok((parse_qemu_gprs(output)?, output.to_string()))
}

fn qemu_user_register_snapshot(
    qmp: &mut Qmp,
    expected_vcpus: u8,
) -> Result<(std::collections::BTreeMap<String, u64>, String), String> {
    for attempt in 0..100 {
        let snapshot = qemu_register_snapshot(qmp, expected_vcpus)?;
        if parse_qemu_cpls_by_cpu(&snapshot.1)?
            .values()
            .any(|cpl| *cpl == 3)
        {
            return Ok(snapshot);
        }
        if attempt == 99 {
            let cpls = parse_qemu_cpls_by_cpu(&snapshot.1)
                .map(|values| format!("; last CPL by CPU: {values:?}"))
                .unwrap_or_else(|error| {
                    format!("; could not parse last per-CPU CPL values: {error}")
                });
            return Err(format!(
                "QEMU could not pause the guest in userspace after 100 attempts{cpls}"
            ));
        }
        resume_and_verify(qmp)?;
        thread::sleep(Duration::from_millis(2));
        stop_and_verify(qmp)?;
    }
    unreachable!()
}

fn qemu_monitor_snapshot(qmp: &mut Qmp, command: &str) -> Result<String, String> {
    let output = qmp.execute(
        "human-monitor-command",
        Some(json!({"command-line":command})),
    )?;
    let output = output
        .as_str()
        .ok_or("QMP human-monitor-command returned non-text output")?;
    if output.is_empty() || output.contains("unknown command") {
        return Err(format!("QEMU monitor command unavailable: {output}"));
    }
    Ok(output.to_string())
}

fn qemu_lapic_snapshot(qmp: &mut Qmp, cpu_index: u8) -> Result<String, String> {
    if cpu_index > 3 {
        return Err(format!("unsupported LAPIC CPU index {cpu_index}"));
    }
    let output = qmp.execute(
        "human-monitor-command",
        Some(json!({"command-line":"info lapic","cpu-index":cpu_index})),
    )?;
    let output = output
        .as_str()
        .ok_or("QMP human-monitor-command returned non-text LAPIC output")?;
    if output.is_empty()
        || output.contains("unknown command")
        || output.contains("No CPU available")
    {
        return Err(format!("QEMU info lapic unavailable: {output}"));
    }
    let expected_cpu = format!("dumping local APIC state for CPU {cpu_index}");
    if !output.contains(&expected_cpu) {
        return Err(format!(
            "QEMU LAPIC snapshot did not identify CPU {cpu_index}: {output}"
        ));
    }
    Ok(output.to_string())
}

fn run_paused_serial_irq_probe(
    aq: &mut Qmp,
    bq: &mut Qmp,
    aserial: &mut Serial,
) -> Result<(Option<bool>, Value), String> {
    stop_and_verify(aq)?;
    stop_and_verify(bq)?;
    let a_before = qemu_lapic_snapshot(aq, 0)?;
    let b_before = qemu_lapic_snapshot(bq, 0)?;
    let a_pic_before = qemu_monitor_snapshot(aq, "info pic")?;
    let b_pic_before = qemu_monitor_snapshot(bq, "info pic")?;
    let a_irq_before = qemu_monitor_snapshot(aq, "info irq")?;
    let b_irq_before = qemu_monitor_snapshot(bq, "info irq")?;
    aserial.send("ping")?;
    thread::sleep(Duration::from_millis(50));
    let a_after = qemu_lapic_snapshot(aq, 0)?;
    let b_after = qemu_lapic_snapshot(bq, 0)?;
    let a_pic_after = qemu_monitor_snapshot(aq, "info pic")?;
    let b_pic_after = qemu_monitor_snapshot(bq, "info pic")?;
    let a_irq_after = qemu_monitor_snapshot(aq, "info irq")?;
    let b_irq_after = qemu_monitor_snapshot(bq, "info irq")?;
    let pending = match (
        parse_qemu_pending_interrupt_state(&a_before, &a_pic_before),
        parse_qemu_pending_interrupt_state(&b_before, &b_pic_before),
        parse_qemu_pending_interrupt_state(&a_after, &a_pic_after),
        parse_qemu_pending_interrupt_state(&b_after, &b_pic_after),
    ) {
        (Ok(false), Ok(false), Ok(true), Ok(false)) => (
            Some(true),
            json!({"status":"verified","a_before":false,"b_before":false,"a_after":true,"b_after":false}),
        ),
        (Ok(false), Ok(false), Ok(_), Ok(true)) => (
            Some(false),
            json!({"status":"failed","a_before":false,"b_before":false,"b_after":true}),
        ),
        (Ok(false), Ok(false), Ok(false), Ok(false)) => (
            None,
            json!({"status":"unknown","reason":"serial input did not expose a pending LAPIC or IOAPIC IRR while guests were paused"}),
        ),
        (a_before, b_before, a_after, b_after) => (
            None,
            json!({
                "status":"unknown",
                "reason":"baseline IRR was nonempty or QEMU did not expose a parseable pending bitmap",
                "a_before":a_before.ok(),"b_before":b_before.ok(),
                "a_after":a_after.ok(),"b_after":b_after.ok()
            }),
        ),
    };
    resume_and_verify(aq)?;
    resume_and_verify(bq)?;
    let guest_reply = aserial.expect("PONG", Duration::from_secs(3))?;
    Ok((
        pending.0,
        json!({
            "status":pending.1["status"],
            "method":"write a serial ping while both VMs are QMP-paused, inspect LAPIC IRR, resume, and require A's PONG",
            "pending_lapic_irr":pending.1,
            "lapic_output":{"a_before":a_before,"b_before":b_before,"a_after":a_after,"b_after":b_after},
            "pic_output":{"a_before":a_pic_before,"b_before":b_pic_before,"a_after":a_pic_after,"b_after":b_pic_after},
            "irq_stats":{"a_before":a_irq_before,"b_before":b_irq_before,"a_after":a_irq_after,"b_after":b_irq_after},
            "guest_reply":guest_reply
        }),
    ))
}

fn choose_lapic_tpr_targets(a_original: u8, b_original: u8) -> Result<(u8, u8), String> {
    let a_class = a_original & 0xf0;
    let b_class = b_original & 0xf0;
    let a = (1..=0x0f)
        .map(|subclass| a_class | subclass)
        .find(|value| *value != a_original)
        .ok_or("could not choose a safe clone A LAPIC TPR")?;
    let b = (1..=0x0f)
        .map(|subclass| b_class | subclass)
        .find(|value| *value != b_original && *value != a && *value != a_original)
        .ok_or("could not choose a distinct safe clone B LAPIC TPR")?;
    Ok((a, b))
}

fn set_guest_lapic_tpr(serial: &mut Serial, cpu_index: u8, value: u8) -> Result<String, String> {
    let reply = serial.command(&format!("lapic-tpr {cpu_index} {value}"), "LAPIC-TPR")?;
    let expected_cpu = format!("cpu={cpu_index}");
    let expected_value = format!("value={value:#04x}");
    if !reply.contains(&expected_cpu) || !reply.contains(&expected_value) {
        return Err(format!("guest LAPIC TPR write failed: {reply}"));
    }
    Ok(reply)
}

fn run_tsc_aux_isolation_for_cpu(
    cpu_index: u8,
    aserial: &mut Serial,
    bserial: &mut Serial,
) -> Result<Value, String> {
    let a_original = guest_tsc_aux_read(aserial, cpu_index)?;
    let b_original = guest_tsc_aux_read(bserial, cpu_index)?;
    let a_target = 0xa11c_0000u32 | u32::from(cpu_index);
    let b_target = 0xb0b0_0000u32 | u32::from(cpu_index);
    if a_original == a_target || b_original == b_target || a_target == b_target {
        return Err(format!(
            "could not select distinct TSC_AUX test values for CPU {cpu_index}"
        ));
    }

    let a_write = guest_tsc_aux_write(aserial, cpu_index, a_target)?;
    let a_after_a_write = guest_tsc_aux_read(aserial, cpu_index)?;
    let b_after_a_write = guest_tsc_aux_read(bserial, cpu_index)?;
    let b_write = guest_tsc_aux_write(bserial, cpu_index, b_target)?;
    let a_after_b_write = guest_tsc_aux_read(aserial, cpu_index)?;
    let b_after_b_write = guest_tsc_aux_read(bserial, cpu_index)?;
    let a_restore = guest_tsc_aux_write(aserial, cpu_index, a_original)?;
    let b_restore = guest_tsc_aux_write(bserial, cpu_index, b_original)?;
    let a_restored = guest_tsc_aux_read(aserial, cpu_index)?;
    let b_restored = guest_tsc_aux_read(bserial, cpu_index)?;
    let verified = a_write == a_target
        && a_after_a_write == a_target
        && b_after_a_write == b_original
        && b_write == b_target
        && a_after_b_write == a_target
        && b_after_b_write == b_target
        && a_restored == a_original
        && b_restored == b_original;
    Ok(json!({
        "cpu_index":cpu_index,
        "status":if verified {"verified"} else {"failed"},
        "msr":"IA32_TSC_AUX (0xc0000103)",
        "a":{"original":a_original,"target":a_target,"after_a_write":a_after_a_write,"after_b_write":a_after_b_write,"restored":a_restored},
        "b":{"original":b_original,"target":b_target,"after_a_write":b_after_a_write,"after_b_write":b_after_b_write,"restored":b_restored},
        "write_readbacks":{"a":a_write,"b":b_write,"a_restore":a_restore,"b_restore":b_restore}
    }))
}

fn run_lapic_tpr_isolation_for_cpu(
    cpu_index: u8,
    aq: &mut Qmp,
    bq: &mut Qmp,
    aserial: &mut Serial,
    bserial: &mut Serial,
) -> Result<Value, String> {
    let a_original = parse_qemu_lapic_tpr(&qemu_lapic_snapshot(aq, cpu_index)?)?;
    let b_original = parse_qemu_lapic_tpr(&qemu_lapic_snapshot(bq, cpu_index)?)?;
    let (a_target, b_target) = choose_lapic_tpr_targets(a_original, b_original)?;

    let a_write_reply = set_guest_lapic_tpr(aserial, cpu_index, a_target)?;
    stop_and_verify(aq)?;
    stop_and_verify(bq)?;
    let a_after_a_write = qemu_lapic_snapshot(aq, cpu_index)?;
    let b_after_a_write = qemu_lapic_snapshot(bq, cpu_index)?;
    let a_after_a_write_tpr = parse_qemu_lapic_tpr(&a_after_a_write)?;
    let b_after_a_write_tpr = parse_qemu_lapic_tpr(&b_after_a_write)?;
    resume_and_verify(aq)?;
    resume_and_verify(bq)?;

    let b_write_reply = set_guest_lapic_tpr(bserial, cpu_index, b_target)?;
    stop_and_verify(aq)?;
    stop_and_verify(bq)?;
    let a_after_b_write = qemu_lapic_snapshot(aq, cpu_index)?;
    let b_after_b_write = qemu_lapic_snapshot(bq, cpu_index)?;
    let a_after_b_write_tpr = parse_qemu_lapic_tpr(&a_after_b_write)?;
    let b_after_b_write_tpr = parse_qemu_lapic_tpr(&b_after_b_write)?;
    resume_and_verify(aq)?;
    resume_and_verify(bq)?;

    let a_restore_reply = set_guest_lapic_tpr(aserial, cpu_index, a_original)?;
    let b_restore_reply = set_guest_lapic_tpr(bserial, cpu_index, b_original)?;
    stop_and_verify(aq)?;
    stop_and_verify(bq)?;
    let a_restored = qemu_lapic_snapshot(aq, cpu_index)?;
    let b_restored = qemu_lapic_snapshot(bq, cpu_index)?;
    let a_restored_tpr = parse_qemu_lapic_tpr(&a_restored)?;
    let b_restored_tpr = parse_qemu_lapic_tpr(&b_restored)?;
    resume_and_verify(aq)?;
    resume_and_verify(bq)?;

    let verified = a_after_a_write_tpr == a_target
        && b_after_a_write_tpr == b_original
        && (a_after_b_write_tpr == a_target || a_after_b_write_tpr == a_original)
        && a_after_b_write_tpr != b_target
        && b_after_b_write_tpr == b_target
        && a_restored_tpr == a_original
        && b_restored_tpr == b_original;
    Ok(json!({
        "cpu_index":cpu_index,
        "status":if verified {"verified"} else {"failed"},
        "a":{"original_tpr":a_original,"target_tpr":a_target,"after_a_write":a_after_a_write,"after_b_write":a_after_b_write,"restored":a_restored,"write_reply":a_write_reply,"restore_reply":a_restore_reply},
        "b":{"original_tpr":b_original,"target_tpr":b_target,"after_a_write":b_after_a_write,"after_b_write":b_after_b_write,"restored":b_restored,"write_reply":b_write_reply,"restore_reply":b_restore_reply},
        "observed":{"a_after_a_write":a_after_a_write_tpr,"b_after_a_write":b_after_a_write_tpr,"a_after_b_write":a_after_b_write_tpr,"b_after_b_write":b_after_b_write_tpr,"a_restored":a_restored_tpr,"b_restored":b_restored_tpr},
        "b_write_reply":b_write_reply
    }))
}

/// Let KSM scan before a clone snapshot while staying responsive to signals.
fn settle(seconds: u32) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(u64::from(seconds));
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Ok(());
        }
        crate::interrupt::check()?;
        thread::sleep(remaining.min(Duration::from_millis(200)));
    }
}

/// Byte 0 marker written by clone A's divergence step.
const CLONE_A_MARKER: u32 = 165;

fn divergence_command(content: DivergenceContent, pages: u32, marker: u32) -> String {
    match content {
        DivergenceContent::Random => format!("ram-random-pages {pages} {marker}"),
        DivergenceContent::Shared => format!("ram-shared-pages {pages} {marker}"),
    }
}

/// Commands that diverge a clone other than A and leave `marker` in its first byte.
///
/// `ram-shared-pages` puts its marker in every page, so a per-clone marker would
/// make every page unique to its clone. Shared content therefore reuses clone A's
/// marker and re-marks only the first page for the per-clone isolation check.
fn sibling_divergence_commands(content: DivergenceContent, pages: u32, marker: u32) -> Vec<String> {
    match content {
        DivergenceContent::Random => vec![divergence_command(content, pages, marker)],
        DivergenceContent::Shared => vec![
            divergence_command(content, pages, CLONE_A_MARKER),
            format!("ram-write-pages {} {marker}", pages.min(1)),
        ],
    }
}

fn expect_value(serial: &mut Serial, command: &str, wanted: &str) -> Result<bool, String> {
    Ok(serial.command(command, wanted)? == wanted)
}

pub fn run(out: &Path) -> Result<(), String> {
    run_with_count(out, 2)
}

pub fn run_with_count(out: &Path, count: u32) -> Result<(), String> {
    run_with_options(out, count, false)
}

pub fn run_with_options(out: &Path, count: u32, ksm: bool) -> Result<(), String> {
    run_with_options_and_divergence(out, count, ksm, TEST_REGION_PAGES)
}

pub fn run_with_options_and_divergence(
    out: &Path,
    count: u32,
    ksm: bool,
    divergence_pages: u32,
) -> Result<(), String> {
    run_with_options_and_divergence_and_parking(out, count, ksm, divergence_pages, false)
}

pub fn run_with_options_and_divergence_and_parking(
    out: &Path,
    count: u32,
    ksm: bool,
    divergence_pages: u32,
    park_idle: bool,
) -> Result<(), String> {
    run_experiment(out, count, ksm, divergence_pages, park_idle, false)
}

pub fn run_experiment(
    out: &Path,
    count: u32,
    ksm: bool,
    divergence_pages: u32,
    park_idle: bool,
    divergence_all: bool,
) -> Result<(), String> {
    run_options(
        out,
        ProbeOptions {
            count,
            ram_mib: RAM_MIB,
            vcpus: 1,
            ksm,
            divergence_pages,
            park_idle,
            sibling_timer_isolation: false,
            divergence_all,
            divergence_content: DivergenceContent::Random,
            settle_secs: 0,
            guest_dir: None,
            kernel: None,
            range: false,
            skip_guest_oom: false,
            dhcp_identity: false,
            ssh_offered_keys: false,
            vcpu_register_state: false,
            lapic_tpr_state: false,
            nmi_isolation: false,
            maskable_interrupt_isolation: false,
            tsc_aux_state: false,
            rtc_alarm: false,
            rtc_pause_diagnostic: false,
            rtc_clock: None,
        },
    )
}

#[derive(Clone, Copy)]
pub struct ProbeOptions<'a> {
    pub count: u32,
    pub ram_mib: u64,
    pub vcpus: u8,
    pub ksm: bool,
    pub divergence_pages: u32,
    pub park_idle: bool,
    pub sibling_timer_isolation: bool,
    pub divergence_all: bool,
    pub divergence_content: DivergenceContent,
    pub settle_secs: u32,
    pub guest_dir: Option<&'a Path>,
    pub kernel: Option<&'a Path>,
    pub range: bool,
    pub skip_guest_oom: bool,
    /// Run the DHCP identity step even if the guest metadata does not declare
    /// the identity-validation profile.
    pub dhcp_identity: bool,
    /// Ask each clone's agent for the SSH host keys sshd offers (`ssh-offered-read`)
    /// and require that they match the clone's key files. Needs a prepared guest.
    pub ssh_offered_keys: bool,
    pub vcpu_register_state: bool,
    pub lapic_tpr_state: bool,
    pub nmi_isolation: bool,
    pub maskable_interrupt_isolation: bool,
    pub tsc_aux_state: bool,
    pub rtc_alarm: bool,
    pub rtc_pause_diagnostic: bool,
    pub rtc_clock: Option<RtcClock>,
}

pub fn run_options(out: &Path, options: ProbeOptions<'_>) -> Result<(), String> {
    let ProbeOptions {
        count,
        ram_mib,
        vcpus,
        ksm,
        divergence_pages,
        ..
    } = options;
    if !(2..=32).contains(&count) {
        return Err(
            "the template restore probe supports clone counts from 2 through 32".to_string(),
        );
    }
    if !(1..=4).contains(&vcpus) {
        return Err("the template restore probe supports 1 through 4 vCPUs".into());
    }
    validate_ram_mib(ram_mib)?;
    if divergence_pages > TEST_REGION_PAGES {
        return Err(format!(
            "RAM divergence must be at most {TEST_REGION_PAGES} pages"
        ));
    }
    crate::cli::validate_settle_secs(options.settle_secs).map_err(|error| error.to_string())?;
    if options.range && (options.guest_dir.is_none() || count < 3) {
        return Err("--range requires a prepared Alpine guest and at least 3 clones".into());
    }
    if options.dhcp_identity && options.guest_dir.is_none() {
        return Err("--dhcp-identity requires a prepared guest; pass --guest".into());
    }
    if options.dhcp_identity && options.range {
        return Err("--dhcp-identity uses QEMU user-mode DHCP and cannot run with --range".into());
    }
    if options.ssh_offered_keys && options.guest_dir.is_none() {
        return Err("--ssh-offered-keys requires a prepared guest; pass --guest".into());
    }
    if options.lapic_tpr_state && !options.vcpu_register_state {
        return Err("LAPIC TPR sampling requires vCPU register sampling".into());
    }
    if options.sibling_timer_isolation && count != 2 {
        return Err("--sibling-timer-isolation requires exactly 2 clones".into());
    }
    if options.guest_dir.is_some() && options.kernel.is_some() {
        return Err("--kernel applies only to the synthetic guest; omit it with --guest".into());
    }
    if options.rtc_pause_diagnostic {
        if count != 2 || vcpus != 1 {
            return Err("--rtc-pause-diagnostic requires exactly 2 clones and 1 vCPU".into());
        }
        if options.rtc_alarm || options.rtc_clock.is_none() {
            return Err(
                "--rtc-pause-diagnostic requires --rtc-clock and cannot combine with --rtc-alarm"
                    .into(),
            );
        }
    }
    let selected_kernel = if options.guest_dir.is_none() {
        let expected_release = expected_synthetic_module_release()?;
        Some(resolve_synthetic_kernel(&expected_release, options.kernel)?.0)
    } else {
        None
    };
    let socket_dir = prospective_output_dir(out)?;
    validate_output_socket_paths(&socket_dir, count, options.guest_dir.is_some())?;
    let mut ksm_guard = if ksm {
        Some(crate::ksm::KsmGuard::enable()?)
    } else {
        None
    };
    let result = run_two_clone(out, options, selected_kernel.as_deref());
    if let Some(guard) = &mut ksm_guard {
        guard.restore()?;
    }
    result
}

fn run_two_clone(
    out: &Path,
    options: ProbeOptions<'_>,
    selected_kernel: Option<&Path>,
) -> Result<(), String> {
    let ProbeOptions {
        count,
        ram_mib,
        vcpus,
        ksm,
        divergence_pages,
        park_idle,
        sibling_timer_isolation,
        divergence_all,
        divergence_content,
        settle_secs,
        guest_dir,
        kernel,
        range,
        skip_guest_oom,
        dhcp_identity: dhcp_identity_requested,
        ssh_offered_keys: ssh_offered_requested,
        vcpu_register_state: capture_vcpu_register_state,
        lapic_tpr_state: capture_lapic_tpr_state,
        nmi_isolation: capture_nmi_isolation,
        maskable_interrupt_isolation: capture_maskable_interrupt_isolation,
        tsc_aux_state: capture_tsc_aux_state,
        rtc_alarm: capture_rtc_alarm,
        rtc_pause_diagnostic: capture_rtc_pause_diagnostic,
        rtc_clock,
    } = options;
    let qemu_rtc_clock = (capture_rtc_alarm || capture_rtc_pause_diagnostic)
        .then_some(rtc_clock.unwrap_or(RtcClock::Host));
    let ksm_counters_before = crate::inspect::ksm_status().ok();
    let host = crate::capabilities::host_report();
    crate::capabilities::require_template_support(&host)?;
    let page_size_bytes = host["page_size_bytes"]
        .as_u64()
        .ok_or("host page size unavailable for RAM page estimates")?;
    let clone_identities = (0..count)
        .map(|_| CloneIdentity::generate())
        .collect::<Result<Vec<_>, _>>()?;
    let ids = clone_identities
        .iter()
        .map(|id| &id.machine_id)
        .collect::<std::collections::HashSet<_>>();
    let macs = clone_identities
        .iter()
        .map(|id| &id.mac)
        .collect::<std::collections::HashSet<_>>();
    if ids.len() != count as usize || macs.len() != count as usize {
        return Err(
            "host RNG returned duplicate clone identities; refusing network attachment".into(),
        );
    }
    let ksmd_cpu_ticks_before = ksmd_cpu_ticks();
    let meminfo = fs::read_to_string("/proc/meminfo").map_err(|e| e.to_string())?;
    let available_kib: u64 = meminfo
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))
        .and_then(|tail| tail.split_whitespace().next())
        .ok_or("MemAvailable missing from /proc/meminfo")?
        .parse()
        .map_err(|e| format!("invalid MemAvailable: {e}"))?;
    let required_available_kib = required_probe_mem_available_kib(count, vcpus, ram_mib);
    if available_kib < required_available_kib {
        return Err(format!(
            "need at least {required_available_kib} KiB MemAvailable for {count} clones, found {available_kib} KiB"
        ));
    }
    let output_dir = prospective_output_dir(out)?;
    require_probe_disk_space(&output_dir, count, ram_mib)?;
    fs::DirBuilder::new()
        .mode(0o700)
        .create(out)
        .map_err(|e| format!("create new output directory: {e}"))?;
    let out = out.canonicalize().map_err(|e| e.to_string())?;
    let mut guest = prepare_guest(&out, guest_dir, selected_kernel)?;
    let kernel_provenance =
        kernel_provenance(&guest.kernel, kernel.is_some(), guest_dir.is_none())?;
    guest.merge = ksm;
    let identity_validation = guest.metadata["identity_validation"] == true;
    if identity_validation && range {
        return Err(
            "the identity-validation fixture uses QEMU user-mode DHCP and cannot run as a range"
                .into(),
        );
    }
    let run_dhcp_identity = runs_dhcp_identity(&guest.metadata, dhcp_identity_requested);
    let base = out.join("base.qcow2");
    create_base(&base, &guest)?;

    let mut baseline_vms = Vec::new();
    let mut baseline_serials = Vec::new();
    let mut baseline_identity_guests = Vec::with_capacity(count as usize);
    let baseline_start = Instant::now();
    for index in 0..count {
        let name = format!("baseline-{index:03}");
        let disk = out.join(format!("{name}.qcow2"));
        checked(
            Command::new("qemu-img")
                .args(["convert", "-f", "qcow2", "-O", "qcow2"])
                .arg(&base)
                .arg(&disk),
        )?;
        let baseline_identity = CloneIdentity::generate()?;
        let mac = &baseline_identity.mac;
        let vm = launch(LaunchConfig {
            out: &out,
            name: &name,
            disk: &disk,
            backend: RamBackend::Anonymous,
            guest: &guest,
            mac_at_boot: Some(mac),
            incoming: false,
            vcpus,
            ram_mib,
            tcg: false,
            translation_trace: None,
            rtc_clock: qemu_rtc_clock,
        })?;
        let mut serial = vm.serial()?;
        serial.expect("READY", Duration::from_secs(60))?;
        baseline_identity_guests.push(prepare_identity(&mut serial, &baseline_identity)?);
        baseline_serials.push(serial);
        baseline_vms.push(vm);
    }
    let baseline_elapsed_ms = baseline_start.elapsed().as_millis();
    let baseline_pids: Vec<_> = baseline_vms.iter().map(Vm::pid).collect();
    let (baseline_cpu_sample_interval_ms, baseline_cpu_ticks) = sample_cpu_ticks(&baseline_pids)?;
    let mut baseline_serial_refs: Vec<_> = baseline_serials.iter_mut().collect();
    let (baseline_active_cpu_sample_interval_ms, baseline_active_cpu_ticks) =
        sample_active_cpu_ticks(&baseline_pids, &mut baseline_serial_refs)?;
    let baseline_disk_benchmark = if guest.disk.is_some() {
        run_disk_benchmark(&mut baseline_serial_refs)?
    } else {
        vec![Value::Null; count as usize]
    };
    let ticks_per_second = host["clock_ticks_per_second"].as_u64().unwrap_or(100);
    let mut baseline_measurements = Vec::new();
    for (index, vm) in baseline_vms.iter().enumerate() {
        let disk = out.join(format!("baseline-{index:03}.qcow2"));
        baseline_measurements.push(json!({"index":index,"pid":vm.pid(),"qemu_command":vm.command,"memory":measure(vm.pid())?,"ksm_stat":measure_ksm_stat(vm.pid()),"identity_guest":baseline_identity_guests[index],"idle_cpu_ticks":baseline_cpu_ticks[index],"active_cpu_ticks":baseline_active_cpu_ticks[index],"active_cpu_percent_one_core":cpu_ticks_as_percent_of_one_core(baseline_active_cpu_ticks[index], baseline_active_cpu_sample_interval_ms, ticks_per_second),"disk_benchmark":if guest.disk.is_some(){json!(baseline_disk_benchmark[index])}else{Value::Null},"disk_allocated_bytes":allocated_bytes(&disk)?}));
    }
    let baseline_cgroup_memory = cgroup_memory_snapshot();
    drop(baseline_serial_refs);
    drop(baseline_serials);
    drop(baseline_vms);

    if range {
        let port = 30000
            + u32::from_str_radix(&clone_identities[0].machine_id[..4], 16)
                .map_err(|e| e.to_string())?
                % 30000;
        guest.netdev = Some(format!(
            "socket,id=net0,mcast=230.0.0.1:{port},localaddr=127.0.0.1"
        ));
    }

    let ram = out.join("memory.img");
    File::create(&ram)
        .and_then(|file| file.set_len(ram_mib * 1024 * 1024))
        .map_err(|e| e.to_string())?;
    let mut template = launch(LaunchConfig {
        out: &out,
        name: "template",
        disk: &base,
        backend: RamBackend::File {
            path: &ram,
            source: true,
        },
        guest: &guest,
        mac_at_boot: None,
        incoming: false,
        vcpus,
        ram_mib,
        tcg: false,
        translation_trace: None,
        rtc_clock: qemu_rtc_clock,
    })?;
    let mut template_serial = template.serial()?;
    template_serial.expect("READY", Duration::from_secs(60))?;
    if !expect_value(&mut template_serial, "ram-read", "RAM 90")?
        || !expect_value(&mut template_serial, "disk-read", "DISK 0")?
    {
        return Err("template guest initial values differ".into());
    }
    let mut template_qmp = template.qmp()?;
    template_serial.command("sync", "SYNCED")?;
    let distribution = if guest.disk.is_some() {
        let expected_services =
            PreparedGuestKind::from_metadata(&guest.metadata)?.expected_services();
        let services = template_serial.command("services-read", "SERVICES ")?;
        let login = login_prompt(
            template
                .login_stream
                .as_mut()
                .ok_or("missing login console")?,
        )?;
        if services != expected_services || !login {
            return Err(format!(
                "distribution checkpoint is not ready: {services}; login_prompt={login}"
            ));
        }
        json!({"services":services,"serial_login_prompt":login,"disk_probe_scope":"64 MiB root filesystem test file"})
    } else {
        json!({"kind":"synthetic","disk_probe_scope":"entire 64 MiB raw test disk"})
    };
    if template_qmp.execute("query-kvm", None)?["enabled"] != true {
        return Err("template is not executing with KVM".into());
    }
    let template_command = template.command.clone();
    let template_vmgenid = template_qmp.execute("query-vm-generation-id", None)?["guid"]
        .as_str()
        .ok_or("template vmgenid missing")?
        .to_string();
    template_qmp.execute("stop", None)?;
    if template_qmp.execute("query-status", None)?["status"] != "paused" {
        return Err("template did not stop".into());
    }
    enable_ignore_shared(&mut template_qmp)?;
    let state = out.join("machine-state");
    template_qmp.execute(
        "migrate",
        Some(json!({"uri":format!("file:{}",state.display())})),
    )?;
    let template_migration = wait_migration(&mut template_qmp)?;
    template_qmp.execute("quit", None)?;
    let shutdown_deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if template
            .child
            .try_wait()
            .map_err(|e| e.to_string())?
            .is_some()
        {
            break;
        }
        if Instant::now() >= shutdown_deadline {
            return Err("template QEMU did not exit after QMP quit".into());
        }
        thread::sleep(Duration::from_millis(20));
    }
    drop(template);
    for artifact in [&ram, &base, &state] {
        File::open(artifact)
            .and_then(|file| file.sync_all())
            .map_err(|e| format!("sync {}: {e}", artifact.display()))?;
    }
    fs::set_permissions(&ram, fs::Permissions::from_mode(0o444)).map_err(|e| e.to_string())?;
    fs::set_permissions(&base, fs::Permissions::from_mode(0o444)).map_err(|e| e.to_string())?;
    let ram_hash_before = sha256(&ram)?;

    let clone_start = Instant::now();
    let mut overlays = Vec::new();
    for index in 0..count {
        let name = format!("clone-{index:03}");
        let overlay = out.join(format!("{name}.qcow2"));
        checked(
            Command::new("qemu-img")
                .args(["create", "-f", "qcow2", "-b"])
                .arg(&base)
                .args(["-B", "qcow2"])
                .arg(&overlay),
        )?;
        verify_backing(&overlay, &base)?;
        overlays.push(overlay);
    }
    let mut a = launch(LaunchConfig {
        out: &out,
        name: "clone-000",
        disk: &overlays[0],
        backend: RamBackend::File {
            path: &ram,
            source: false,
        },
        guest: &guest,
        mac_at_boot: None,
        incoming: true,
        vcpus,
        ram_mib,
        tcg: false,
        translation_trace: None,
        rtc_clock: qemu_rtc_clock,
    })?;
    let b = launch(LaunchConfig {
        out: &out,
        name: "clone-001",
        disk: &overlays[1],
        backend: RamBackend::File {
            path: &ram,
            source: false,
        },
        guest: &guest,
        mac_at_boot: None,
        incoming: true,
        vcpus,
        ram_mib,
        tcg: false,
        translation_trace: None,
        rtc_clock: qemu_rtc_clock,
    })?;
    let mut aq = a.qmp()?;
    let mut bq = b.qmp()?;
    let a_migration = restore(&mut aq, &state)?;
    let b_migration = restore(&mut bq, &state)?;
    let a_vcpu_indexes = parse_qemu_vcpu_indexes(&aq.execute("query-cpus-fast", None)?, vcpus)?;
    let b_vcpu_indexes = parse_qemu_vcpu_indexes(&bq.execute("query-cpus-fast", None)?, vcpus)?;
    let a_vmgenid = aq.execute("query-vm-generation-id", None)?["guid"]
        .as_str()
        .ok_or("clone A vmgenid missing")?
        .to_string();
    let b_vmgenid = bq.execute("query-vm-generation-id", None)?["guid"]
        .as_str()
        .ok_or("clone B vmgenid missing")?
        .to_string();
    let mut vmgenid_unique =
        a_vmgenid != b_vmgenid && a_vmgenid != template_vmgenid && b_vmgenid != template_vmgenid;
    let mut extra_clones = Vec::new();
    let mut extra_vcpu_indexes = Vec::new();
    for index in 2..count {
        let name = format!("clone-{index:03}");
        let vm = launch(LaunchConfig {
            out: &out,
            name: &name,
            disk: &overlays[index as usize],
            backend: RamBackend::File {
                path: &ram,
                source: false,
            },
            guest: &guest,
            mac_at_boot: None,
            incoming: true,
            vcpus,
            ram_mib,
            tcg: false,
            translation_trace: None,
            rtc_clock: qemu_rtc_clock,
        })?;
        let mut qmp = vm.qmp()?;
        let migration = restore(&mut qmp, &state)?;
        extra_vcpu_indexes.push(parse_qemu_vcpu_indexes(
            &qmp.execute("query-cpus-fast", None)?,
            vcpus,
        )?);
        let identity = &clone_identities[index as usize];
        let mut serial = vm.serial()?;
        let identity_guest = prepare_identity(&mut serial, identity)?;
        add_nic(&mut qmp, &identity.mac)?;
        let mac_guest = serial.command("mac-read", "MAC ")?;
        let vmgenid = qmp.execute("query-vm-generation-id", None)?["guid"]
            .as_str()
            .ok_or("extra clone vmgenid missing")?
            .to_string();
        extra_clones.push((
            vm,
            migration,
            serial,
            index,
            identity_guest,
            mac_guest,
            vmgenid,
        ));
    }
    let mut aserial = a.serial()?;
    let mut bserial = b.serial()?;
    aserial.command("ping", "PONG")?;
    bserial.command("ping", "PONG")?;
    let a_identity = &clone_identities[0].machine_id;
    let b_identity = &clone_identities[1].machine_id;
    let a_identity_guest = prepare_identity(&mut aserial, &clone_identities[0])?;
    let b_identity_guest = prepare_identity(&mut bserial, &clone_identities[1])?;
    add_nic(&mut aq, &clone_identities[0].mac)?;
    add_nic(&mut bq, &clone_identities[1].mac)?;
    let (nmi_isolation_verified, nmi_isolation) = if capture_nmi_isolation {
        let a_before = guest_nmi_interrupts(&mut aserial)?;
        let b_before = guest_nmi_interrupts(&mut bserial)?;
        if let (Some(a_before), Some(b_before)) = (a_before, b_before) {
            let injection = aq.execute("inject-nmi", None)?;
            let mut a_after = a_before;
            let mut b_after = b_before;
            for _ in 0..40 {
                thread::sleep(Duration::from_millis(50));
                a_after = guest_nmi_interrupts(&mut aserial)?
                    .ok_or("guest NMI interrupt counter became unavailable")?;
                b_after = guest_nmi_interrupts(&mut bserial)?
                    .ok_or("sibling guest NMI interrupt counter became unavailable")?;
                if a_after > a_before {
                    break;
                }
            }
            let verified = a_after > a_before && b_after == b_before;
            (
                Some(verified),
                json!({
                    "status":if verified {"verified"} else {"failed"},
                    "method":"QMP inject-nmi to clone A, then guest /proc/interrupts NMI counters sampled in A and B",
                    "scope":"NMI delivery to one QEMU process; does not test queued maskable interrupts or exact delivery timing",
                    "a":{"before":a_before,"after":a_after,"delta":a_after.saturating_sub(a_before)},
                    "b":{"before":b_before,"after":b_after,"delta":b_after.saturating_sub(b_before)},
                    "qmp_reply":injection
                }),
            )
        } else {
            (
                None,
                json!({"status":"unknown","reason":"guest /proc/interrupts does not expose an NMI counter"}),
            )
        }
    } else {
        (
            None,
            json!({"status":"not-requested","how_to_enable":"densevm probe --nmi-isolation"}),
        )
    };
    let (maskable_interrupt_isolation_verified, maskable_interrupt_isolation) =
        if capture_maskable_interrupt_isolation {
            let a_before = guest_ps2_interrupts(&mut aserial)?;
            let b_before = guest_ps2_interrupts(&mut bserial)?;
            if let (Some(a_before), Some(b_before)) = (a_before, b_before) {
                stop_and_verify(&mut aq)?;
                stop_and_verify(&mut bq)?;
                let a_lapic_before = qemu_lapic_snapshot(&mut aq, 0)?;
                let b_lapic_before = qemu_lapic_snapshot(&mut bq, 0)?;
                let paused_injection = aq.execute(
                    "send-key",
                    Some(json!({"keys":[{"type":"qcode","data":"a"}],"hold-time":100})),
                )?;
                let a_lapic_after = qemu_lapic_snapshot(&mut aq, 0)?;
                let b_lapic_after = qemu_lapic_snapshot(&mut bq, 0)?;
                let mut lapic_per_vcpu = Vec::with_capacity(usize::from(vcpus));
                for cpu_index in 0..vcpus {
                    let (a_before, b_before, a_after, b_after) = if cpu_index == 0 {
                        (
                            a_lapic_before.clone(),
                            b_lapic_before.clone(),
                            a_lapic_after.clone(),
                            b_lapic_after.clone(),
                        )
                    } else {
                        (
                            qemu_lapic_snapshot(&mut aq, cpu_index)?,
                            qemu_lapic_snapshot(&mut bq, cpu_index)?,
                            qemu_lapic_snapshot(&mut aq, cpu_index)?,
                            qemu_lapic_snapshot(&mut bq, cpu_index)?,
                        )
                    };
                    lapic_per_vcpu.push(json!({
                        "cpu_index":cpu_index,
                        "a_irr_before":parse_qemu_lapic_irr_pending(&a_before).ok(),
                        "b_irr_before":parse_qemu_lapic_irr_pending(&b_before).ok(),
                        "a_irr_after_paused_send":parse_qemu_lapic_irr_pending(&a_after).ok(),
                        "b_irr_after_paused_send":parse_qemu_lapic_irr_pending(&b_after).ok(),
                        "a_isr_before":parse_qemu_lapic_isr_pending(&a_before).ok(),
                        "b_isr_before":parse_qemu_lapic_isr_pending(&b_before).ok(),
                        "a_isr_after_paused_send":parse_qemu_lapic_isr_pending(&a_after).ok(),
                        "b_isr_after_paused_send":parse_qemu_lapic_isr_pending(&b_after).ok(),
                    }));
                }
                let pending_state = match (
                    parse_qemu_lapic_irr_pending(&a_lapic_before),
                    parse_qemu_lapic_irr_pending(&b_lapic_before),
                    parse_qemu_lapic_irr_pending(&a_lapic_after),
                    parse_qemu_lapic_irr_pending(&b_lapic_after),
                ) {
                    (Ok(false), Ok(false), Ok(true), Ok(false)) => (
                        Some(true),
                        json!({"status":"verified","a_before":false,"b_before":false,"a_after":true,"b_after":false}),
                    ),
                    (Ok(false), Ok(false), Ok(_), Ok(true)) => (
                        Some(false),
                        json!({"status":"failed","a_before":false,"b_before":false,"a_after":parse_qemu_lapic_irr_pending(&a_lapic_after)?,"b_after":true}),
                    ),
                    (Ok(false), Ok(false), Ok(false), Ok(false)) => (
                        None,
                        json!({"status":"unknown","reason":"no pending IRR was observed after QMP send-key while both guests were paused"}),
                    ),
                    (a_before, b_before, a_after, b_after) => (
                        None,
                        json!({
                            "status":"unknown",
                            "reason":"baseline IRR was nonempty or QEMU did not expose a parseable pending bitmap",
                            "a_before":a_before.ok(),"b_before":b_before.ok(),
                            "a_after":a_after.ok(),"b_after":b_after.ok()
                        }),
                    ),
                };
                resume_and_verify(&mut aq)?;
                resume_and_verify(&mut bq)?;
                thread::sleep(Duration::from_millis(200));
                let a_after_paused_send = guest_ps2_interrupts(&mut aserial)?
                    .ok_or("guest PS/2 interrupt counter became unavailable after resume")?;
                let b_after_paused_send = guest_ps2_interrupts(&mut bserial)?.ok_or(
                    "sibling guest PS/2 interrupt counter became unavailable after resume",
                )?;
                let injection = aq.execute(
                    "send-key",
                    Some(json!({"keys":[{"type":"qcode","data":"a"}],"hold-time":100})),
                )?;
                let mut a_after = a_after_paused_send;
                let mut b_after = b_after_paused_send;
                for _ in 0..40 {
                    thread::sleep(Duration::from_millis(50));
                    a_after = guest_ps2_interrupts(&mut aserial)?
                        .ok_or("guest PS/2 interrupt counter became unavailable")?;
                    b_after = guest_ps2_interrupts(&mut bserial)?
                        .ok_or("sibling guest PS/2 interrupt counter became unavailable")?;
                    if a_after > a_after_paused_send {
                        break;
                    }
                }
                let (serial_pending_verified, serial_pending) =
                    run_paused_serial_irq_probe(&mut aq, &mut bq, &mut aserial)?;
                let verified = a_after > a_after_paused_send
                    && b_after == b_after_paused_send
                    && pending_state.0.unwrap_or(true)
                    && serial_pending_verified.unwrap_or(true);
                (
                    Some(verified),
                    json!({
                        "status":if verified {"verified"} else {"failed"},
                        "method":"pause both guests, sample QEMU LAPIC IRR/ISR, QMP send-key to clone A, sample IRR/ISR again, resume, and compare guest /proc/interrupts i8042 counters",
                        "scope":"one emulated PS/2 keyboard IRQ path; paused send-key is checked separately from a running send-key; pending IRR is verified only if a queued vector appears in a clean baseline",
                        "a":{"before":a_before,"after_paused_send_resume":a_after_paused_send,"after_running_send":a_after,"paused_send_delta":a_after_paused_send.saturating_sub(a_before),"running_send_delta":a_after.saturating_sub(a_after_paused_send)},
                        "b":{"before":b_before,"after_paused_send_resume":b_after_paused_send,"after_running_send":b_after,"paused_send_delta":b_after_paused_send.saturating_sub(b_before),"running_send_delta":b_after.saturating_sub(b_after_paused_send)},
                        "pending_lapic_irr":pending_state.1,
                        "lapic_isr_in_service":json!({
                            "a_before":parse_qemu_lapic_isr_pending(&a_lapic_before).ok(),
                            "b_before":parse_qemu_lapic_isr_pending(&b_lapic_before).ok(),
                            "a_after_paused_send":parse_qemu_lapic_isr_pending(&a_lapic_after).ok(),
                            "b_after_paused_send":parse_qemu_lapic_isr_pending(&b_lapic_after).ok(),
                            "unknown_fields_remain_null":true
                        }),
                        "lapic_per_vcpu":lapic_per_vcpu,
                        "paused_serial_input":serial_pending,
                        "lapic_output":{"a_before":a_lapic_before,"b_before":b_lapic_before,"a_after":a_lapic_after,"b_after":b_lapic_after},
                        "paused_qmp_reply":paused_injection,
                        "running_qmp_reply":injection
                    }),
                )
            } else {
                (
                    None,
                    json!({"status":"unknown","reason":"guest /proc/interrupts does not expose an i8042 counter"}),
                )
            }
        } else {
            (
                None,
                json!({"status":"not-requested","how_to_enable":"densevm probe --maskable-interrupt-isolation"}),
            )
        };
    let (tsc_aux_state_verified, tsc_aux_state) = if capture_tsc_aux_state {
        let mut per_vcpu = Vec::with_capacity(usize::from(vcpus));
        for cpu_index in 0..vcpus {
            per_vcpu.push(run_tsc_aux_isolation_for_cpu(
                cpu_index,
                &mut aserial,
                &mut bserial,
            )?);
        }
        let verified = per_vcpu.iter().all(|state| state["status"] == "verified");
        (
            Some(verified),
            json!({
                "status":if verified {"verified"} else {"failed"},
                "method":"write and read IA32_TSC_AUX through each guest vCPU's MSR device; cross-check sibling value after each write and restore originals",
                "tested_vcpu_indexes":(0..vcpus).collect::<Vec<_>>(),
                "per_vcpu":per_vcpu
            }),
        )
    } else {
        (
            None,
            json!({"status":"not-requested","how_to_enable":"densevm probe --tsc-aux-state"}),
        )
    };
    let (vcpu_register_state_verified, vcpu_register_state) = if capture_vcpu_register_state {
        let a_register_seed = 0x00a1_1ce5_5d15_ca11_u64;
        let b_register_seed = 0x000b_0b5e_edc0_de22_u64;
        let a_gs_base = 0x1111_0000u64;
        let b_gs_base = 0x2222_0000u64;
        aserial.send(&format!(
            "cpu-register-burn {a_register_seed} 10000 {a_gs_base}"
        ))?;
        let a_register_workload_armed = aserial.expect(
            &format!("CPU-REGISTER-ARMED {a_gs_base}"),
            Duration::from_secs(3),
        )?;
        bserial.send(&format!(
            "cpu-register-burn {b_register_seed} 10000 {b_gs_base}"
        ))?;
        let b_register_workload_armed = bserial.expect(
            &format!("CPU-REGISTER-ARMED {b_gs_base}"),
            Duration::from_secs(3),
        )?;
        stop_and_verify(&mut aq)?;
        stop_and_verify(&mut bq)?;
        let (a_vcpu_registers, a_vcpu_register_text) = qemu_user_register_snapshot(&mut aq, vcpus)?;
        let (b_vcpu_registers, b_vcpu_register_text) = qemu_user_register_snapshot(&mut bq, vcpus)?;
        let a_control_registers = parse_qemu_control_registers(&a_vcpu_register_text)?;
        let b_control_registers = parse_qemu_control_registers(&b_vcpu_register_text)?;
        let a_lapic_text = qemu_lapic_snapshot(&mut aq, 0)?;
        let b_lapic_text = qemu_lapic_snapshot(&mut bq, 0)?;
        let (a_gs_vcpu_index, a_gs_base_observed) =
            parse_qemu_user_segment_base(&a_vcpu_register_text, "GS", a_gs_base)?;
        let (b_gs_vcpu_index, b_gs_base_observed) =
            parse_qemu_user_segment_base(&b_vcpu_register_text, "GS", b_gs_base)?;
        let differing_vcpu_registers: Vec<_> = a_vcpu_registers
            .iter()
            .filter_map(|(name, a_value)| {
                b_vcpu_registers
                    .get(name)
                    .filter(|b_value| *b_value != a_value)
                    .map(|_| name.clone())
            })
            .collect();
        resume_and_verify(&mut aq)?;
        resume_and_verify(&mut bq)?;
        let a_register_workload_done =
            aserial.expect("CPU-REGISTER-DONE", Duration::from_secs(12))?;
        let b_register_workload_done =
            bserial.expect("CPU-REGISTER-DONE", Duration::from_secs(12))?;
        let (lapic_tpr_state_verified, lapic_tpr_state) = if capture_lapic_tpr_state {
            let mut per_vcpu = Vec::with_capacity(usize::from(vcpus));
            for cpu_index in 0..vcpus {
                per_vcpu.push(run_lapic_tpr_isolation_for_cpu(
                    cpu_index,
                    &mut aq,
                    &mut bq,
                    &mut aserial,
                    &mut bserial,
                )?);
            }
            let verified = per_vcpu.iter().all(|state| state["status"] == "verified");
            (
                Some(verified),
                json!({
                    "status":if verified {"verified"} else {"failed"},
                    "method":"guest writes selected x2APIC TPR MSR; QMP selects the same vCPU and verifies info lapic; xAPIC MMIO fallback is supported only for vCPU 0",
                    "tested_vcpu_indexes":(0..vcpus).collect::<Vec<_>>(),
                    "per_vcpu":per_vcpu
                }),
            )
        } else {
            (
                None,
                json!({"status":"not-requested","how_to_enable":"densevm probe --lapic-tpr-state"}),
            )
        };
        let verified = a_register_workload_armed.starts_with("CPU-REGISTER-ARMED")
            && b_register_workload_armed.starts_with("CPU-REGISTER-ARMED")
            && a_register_workload_done.contains(&format!("seed={a_register_seed}"))
            && b_register_workload_done.contains(&format!("seed={b_register_seed}"))
            && a_gs_base_observed != b_gs_base_observed
            && !differing_vcpu_registers.is_empty()
            && lapic_tpr_state_verified.unwrap_or(true);
        (
            Some(verified),
            json!({
                "status":if verified {"verified"} else {"failed"},
                "capture":"QMP human-monitor-command info registers and info lapic while each clone was paused",
                "workload":"guest CPU arithmetic with clone-specific seed and user GS base, stopped after both workloads announced readiness",
                "a":{"seed":a_register_seed,"gs_base_expected":a_gs_base,"gs_base_observed":a_gs_base_observed,"gs_base_vcpu_index":a_gs_vcpu_index,"registers":a_vcpu_registers,"control_registers":a_control_registers,"monitor_output":a_vcpu_register_text,"lapic_output":a_lapic_text,"workload_done":a_register_workload_done},
                "b":{"seed":b_register_seed,"gs_base_expected":b_gs_base,"gs_base_observed":b_gs_base_observed,"gs_base_vcpu_index":b_gs_vcpu_index,"registers":b_vcpu_registers,"control_registers":b_control_registers,"monitor_output":b_vcpu_register_text,"lapic_output":b_lapic_text,"workload_done":b_register_workload_done},
                "control_register_snapshot_interpretation":"QEMU-reported per-vCPU CR0/CR2/CR3/CR4/EFER values; equal values are observations and do not prove shared or independently writable state",
                "differing_general_purpose_registers":differing_vcpu_registers,
                "lapic_tpr_state":lapic_tpr_state
            }),
        )
    } else {
        (
            None,
            json!({"status":"not-requested","how_to_enable":"densevm probe --vcpu-register-state"}),
        )
    };
    let (rtc_alarm_verified, rtc_alarm) = if capture_rtc_alarm {
        let a_control_armed = rtc_alarm_arm(&mut aserial);
        let b_control_armed = rtc_alarm_arm(&mut bserial);
        let (a_control_reply, b_control_reply) = if a_control_armed.starts_with("RTC-ALARM-ARMED")
            && b_control_armed.starts_with("RTC-ALARM-ARMED")
        {
            thread::sleep(Duration::from_secs(7));
            (
                rtc_alarm_collect(&mut aserial),
                rtc_alarm_collect(&mut bserial),
            )
        } else {
            (a_control_armed.clone(), b_control_armed.clone())
        };

        let a_paused_armed = rtc_alarm_arm(&mut aserial);
        let b_paused_armed = rtc_alarm_arm(&mut bserial);
        let (a_paused_reply, b_paused_reply) = if a_paused_armed.starts_with("RTC-ALARM-ARMED")
            && b_paused_armed.starts_with("RTC-ALARM-ARMED")
        {
            stop_and_verify(&mut aq)?;
            stop_and_verify(&mut bq)?;
            thread::sleep(Duration::from_secs(7));
            resume_and_verify(&mut aq)?;
            resume_and_verify(&mut bq)?;
            (
                rtc_alarm_collect(&mut aserial),
                rtc_alarm_collect(&mut bserial),
            )
        } else {
            (a_paused_armed.clone(), b_paused_armed.clone())
        };
        let a_control = rtc_alarm_observation(&a_control_reply);
        let b_control = rtc_alarm_observation(&b_control_reply);
        let a_paused = rtc_alarm_observation(&a_paused_reply);
        let b_paused = rtc_alarm_observation(&b_paused_reply);
        let verified = a_paused["alarm_flag_observed"] == true
            && b_paused["alarm_flag_observed"] == true
            && a_paused["interrupt_events"]
                .as_u64()
                .is_some_and(|events| events > 0)
            && b_paused["interrupt_events"]
                .as_u64()
                .is_some_and(|events| events > 0);
        (
            Some(verified),
            json!({
                "status":if verified {"paused_delivery_verified"} else {"paused_delivery_failed_or_unavailable"},
                "method":"compare an alarm while both guests run against a second alarm armed before a seven-second QMP pause",
                "qemu_rtc_clock":rtc_clock.unwrap_or(RtcClock::Host).qemu_value(),
                "alarm_delay_seconds":5,
                "pause_duration_seconds":7,
                "rtc_alarm_flag":"RTC_AF (0x20)",
                "control_running":{"a_armed":a_control_armed,"a":a_control,"b_armed":b_control_armed,"b":b_control},
                "paused":{"a_armed":a_paused_armed,"a":a_paused,"b_armed":b_paused_armed,"b":b_paused}
            }),
        )
    } else {
        (
            None,
            json!({"status":"not-requested","how_to_enable":"densevm probe --rtc-alarm"}),
        )
    };
    let rtc_pause_diagnostic = if capture_rtc_pause_diagnostic {
        Some(run_rtc_pause_diagnostic(
            &mut aq,
            &mut bq,
            &mut aserial,
            &mut bserial,
            rtc_clock.ok_or("RTC pause diagnostic clock mode is missing")?,
        )?)
    } else {
        None
    };
    let mut guest_identities = vec![a_identity_guest.clone(), b_identity_guest.clone()];
    let mut clone_identity_guests = vec![a_identity_guest.clone(), b_identity_guest.clone()];
    let mut identity_unique = identity_matches(&a_identity_guest, a_identity)
        && identity_matches(&b_identity_guest, b_identity)
        && a_identity_guest != b_identity_guest;
    let mut all_vmgenids = vec![
        a_vmgenid.clone(),
        b_vmgenid.clone(),
        template_vmgenid.clone(),
    ];
    for (_, _, _, index, identity_guest, _, vmgenid) in &extra_clones {
        let expected_identity = &clone_identities[*index as usize].machine_id;
        identity_unique &= identity_matches(identity_guest, expected_identity)
            && !guest_identities.contains(identity_guest);
        guest_identities.push(identity_guest.clone());
        clone_identity_guests.push(identity_guest.clone());
        vmgenid_unique &= !all_vmgenids.iter().any(|existing| existing == vmgenid);
        all_vmgenids.push(vmgenid.clone());
    }
    let mut all_ssh_identity_guests = baseline_identity_guests.clone();
    all_ssh_identity_guests.extend(clone_identity_guests.iter().cloned());
    let ssh_host_keys_unique = ssh_identities_are_unique(&all_ssh_identity_guests);
    let ssh_host_keys_present = all_ssh_identity_guests
        .iter()
        .any(|reply| ssh_identity_value(reply).is_some_and(|value| value != "ABSENT"));
    let a_mac_guest = aserial.command("mac-read", "MAC ")?;
    let b_mac_guest = bserial.command("mac-read", "MAC ")?;
    let mut serials = vec![&mut aserial, &mut bserial];
    serials.extend(extra_clones.iter_mut().map(|clone| &mut clone.2));
    let dhcp_identity_responses = clone_network_step(
        &mut serials,
        range,
        run_dhcp_identity,
        dhcp_identity_requested,
    )?;
    let ssh_offered_responses: Vec<String> = if ssh_offered_requested {
        serials
            .iter_mut()
            .map(|serial| ssh_offered_probe(serial))
            .collect()
    } else {
        Vec::new()
    };
    let mut range_before_verified = !range;
    let mut range_network_benchmark = None;
    let dhcp_identity_unique =
        run_dhcp_identity && dhcp_identities_are_unique(&dhcp_identity_responses);
    let identity_validation_verified = identity_validation_verified(
        identity_validation,
        ssh_host_keys_present && ssh_host_keys_unique,
        dhcp_identity_unique,
    );
    if range {
        let attacker = &mut extra_clones.last_mut().ok_or("missing attacker")?.2;
        range_before_verified = true;
        for index in 0..count - 1 {
            let reply = attacker.command(&format!("udp-probe 10.77.0.{}", index + 10), "UDP ")?;
            range_before_verified &=
                reply == format!("UDP {}", clone_identities[index as usize].machine_id);
        }
        let benchmark = attacker.command("udp-bench 10.77.0.10 64", "UDP-BENCH ")?;
        range_before_verified &= benchmark.contains(&clone_identities[0].machine_id);
        range_network_benchmark = Some(benchmark);
    }
    let clone_elapsed_ms = clone_start.elapsed().as_millis();
    let (
        process_isolation,
        process_isolation_status,
        process_isolation_scope,
        pair_process_isolation,
    ) = if guest.disk.is_some() {
        let mut serials = vec![&mut aserial, &mut bserial];
        serials.extend(extra_clones.iter_mut().map(|clone| &mut clone.2));
        let isolated = process_isolation_step(&mut serials)?;
        let pair_verified = isolated[..2].iter().all(|value| *value);
        let verified = isolated.iter().all(|value| *value);
        (
            Some(verified),
            if verified { "verified" } else { "failed" },
            "clone-000 started /bin/sleep 137; every other live clone reported zero matching processes",
            Some(pair_verified),
        )
    } else {
        (
            None,
            "not-requested",
            "not sampled for the synthetic initramfs guest profile",
            None,
        )
    };
    let guest_oom_response = if skip_guest_oom {
        "PRESSURE-SKIPPED".to_string()
    } else {
        aserial.command("memory-pressure", "PRESSURE-")?
    };
    let guest_oom_kill_delta = if skip_guest_oom {
        0
    } else {
        parse_oom_kill_delta(&guest_oom_response)?
    };
    let guest_oom_killed_worker = !skip_guest_oom
        && guest_oom_response.starts_with("PRESSURE-OOM ")
        && guest_oom_kill_delta > 0;
    let guests_survive_oom_pressure = if skip_guest_oom {
        false
    } else {
        let mut survived = expect_value(&mut aserial, "ping", "PONG")?
            && expect_value(&mut bserial, "ping", "PONG")?;
        for (_, _, serial, _, _, _, _) in &mut extra_clones {
            survived &= expect_value(serial, "ping", "PONG")?;
        }
        survived
    };
    let guest_oom_isolation_verified = guest_oom_killed_worker && guests_survive_oom_pressure;
    let guest_oom_check_passed = skip_guest_oom || guest_oom_isolation_verified;
    let mut extra_guest_isolation = true;
    for (_, _, serial, index, _, _, _) in &mut extra_clones {
        let ram_value = 100 + *index as u8;
        let disk_value = 10 + *index as u8;
        serial.command(
            &format!("ram-write-pages 1 {ram_value}"),
            &format!("RAM-WROTE-PAGES 1 {ram_value}"),
        )?;
        serial.command(
            &format!("disk-write {disk_value}"),
            &format!("DISK-WROTE {disk_value}"),
        )?;
    }
    let mut clone_pids = vec![a.pid(), b.pid()];
    clone_pids.extend(extra_clones.iter().map(|(vm, _, _, _, _, _, _)| vm.pid()));
    let (clone_cpu_sample_interval_ms, clone_idle_cpu_ticks) = sample_cpu_ticks(&clone_pids)?;
    let mut clone_serial_refs: Vec<_> = vec![&mut aserial, &mut bserial];
    for (_, _, serial, _, _, _, _) in &mut extra_clones {
        clone_serial_refs.push(serial);
    }
    let (clone_active_cpu_sample_interval_ms, clone_active_cpu_ticks) =
        sample_active_cpu_ticks(&clone_pids, &mut clone_serial_refs)?;
    drop(clone_serial_refs);
    let clone_disk_benchmark = if guest.disk.is_some() {
        let mut disk_serial_refs: Vec<_> = vec![&mut aserial, &mut bserial];
        for (_, _, serial, _, _, _, _) in &mut extra_clones {
            disk_serial_refs.push(serial);
        }
        run_disk_benchmark(&mut disk_serial_refs)?
    } else {
        vec![Value::Null; count as usize]
    };
    for (_, _, serial, index, _, _, _) in &mut extra_clones {
        let ram_value = 100 + *index as u8;
        let disk_value = 10 + *index as u8;
        extra_guest_isolation &= serial.command("ram-read", "RAM ")? == format!("RAM {ram_value}")
            && serial.command("disk-read", "DISK ")? == format!("DISK {disk_value}");
    }
    extra_guest_isolation &= expect_value(&mut aserial, "ram-read", "RAM 90")?
        && expect_value(&mut bserial, "ram-read", "RAM 90")?
        && expect_value(&mut aserial, "disk-read", "DISK 0")?
        && expect_value(&mut bserial, "disk-read", "DISK 0")?;
    let initial_ok = expect_value(&mut aserial, "ram-read", "RAM 90")?
        && expect_value(&mut bserial, "ram-read", "RAM 90")?
        && expect_value(&mut aserial, "disk-read", "DISK 0")?
        && expect_value(&mut bserial, "disk-read", "DISK 0")?;
    let before_a = measure(a.pid())?;
    let before_b = measure(b.pid())?;
    let before_ram_a = measure_mapping(a.pid(), &ram, page_size_bytes)?;
    let before_ram_b = measure_mapping(b.pid(), &ram, page_size_bytes)?;
    let overlay_before = [
        allocated_bytes(&overlays[0])?,
        allocated_bytes(&overlays[1])?,
    ];
    settle(settle_secs)?;
    let snapshot_before = snapshot(&clone_pids, &ram, page_size_bytes)?;
    aserial.command(
        &divergence_command(divergence_content, divergence_pages, CLONE_A_MARKER),
        &format!("RAM-WROTE-PAGES {divergence_pages} 165"),
    )?;
    let a_expected_ram = if divergence_pages == 0 { 90 } else { 165 };
    let ram_isolation = initial_ok
        && expect_value(&mut aserial, "ram-read", &format!("RAM {a_expected_ram}"))?
        && expect_value(&mut bserial, "ram-read", "RAM 90")?;
    let after_ram_a = measure(a.pid())?;
    let after_ram_b = measure(b.pid())?;
    let after_ram_mapping_a = measure_mapping(a.pid(), &ram, page_size_bytes)?;
    let after_ram_mapping_b = measure_mapping(b.pid(), &ram, page_size_bytes)?;
    let memory_file_resident_bytes = resident_file_bytes(&ram)?;
    let mut divergence_all_verified = true;
    if divergence_all {
        for command in sibling_divergence_commands(divergence_content, divergence_pages, 166) {
            bserial.command(&command, "RAM-WROTE-PAGES ")?;
        }
        for (_, _, serial, index, _, _, _) in &mut extra_clones {
            for command in
                sibling_divergence_commands(divergence_content, divergence_pages, 167 + *index)
            {
                serial.command(&command, "RAM-WROTE-PAGES ")?;
            }
        }
        divergence_all_verified &=
            expect_value(&mut aserial, "ram-read", &format!("RAM {a_expected_ram}"))?;
        divergence_all_verified &= expect_value(
            &mut bserial,
            "ram-read",
            if divergence_pages == 0 {
                "RAM 90"
            } else {
                "RAM 166"
            },
        )?;
        for (_, _, serial, index, _, _, _) in &mut extra_clones {
            let value = if divergence_pages == 0 {
                100 + *index
            } else {
                167 + *index
            };
            divergence_all_verified &= expect_value(serial, "ram-read", &format!("RAM {value}"))?;
        }
    }
    settle(settle_secs)?;
    let snapshot_after = snapshot(&clone_pids, &ram, page_size_bytes)?;
    aserial.command("disk-write 165", "DISK-WROTE 165")?;
    let disk_isolation = expect_value(&mut aserial, "disk-read", "DISK 165")?
        && expect_value(&mut bserial, "disk-read", "DISK 0")?;
    bserial.command("disk-write 66", "DISK-WROTE 66")?;
    let disk_isolation = disk_isolation
        && expect_value(&mut aserial, "disk-read", "DISK 165")?
        && expect_value(&mut bserial, "disk-read", "DISK 66")?;
    aserial.command("disk-fill 165", "DISK-FILLED 165")?;
    let full_disk_isolation = expect_value(&mut bserial, "disk-read", "DISK 66")?;
    let a_overlay_after_full_write = allocated_bytes(&overlays[0])?;
    let mut parking_verified = !park_idle;
    let mut parking_details = json!({"requested":park_idle});
    if park_idle {
        aserial.command("timer-start", "TIMER-STARTED ")?;
        bserial.command("timer-start", "TIMER-STARTED ")?;
        for (_, _, serial, _, _, _, _) in &mut extra_clones {
            serial.command("timer-start", "TIMER-STARTED ")?;
        }
        thread::sleep(Duration::from_millis(50));
        let mut guest_timer_before = vec![
            aserial.command("timer-read", "TIMER-EXPIRATIONS ")?,
            bserial.command("timer-read", "TIMER-EXPIRATIONS ")?,
        ];
        for (_, _, serial, _, _, _, _) in &mut extra_clones {
            guest_timer_before.push(serial.command("timer-read", "TIMER-EXPIRATIONS ")?);
        }
        let mut guest_interrupts_before = vec![
            aserial.command("local-timer-interrupts-read", "LOCAL-TIMER-INTERRUPTS ")?,
            bserial.command("local-timer-interrupts-read", "LOCAL-TIMER-INTERRUPTS ")?,
        ];
        let mut guest_rtc_before = vec![
            aserial.command("rtc-read", "RTC ")?,
            bserial.command("rtc-read", "RTC ")?,
        ];
        for (_, _, serial, _, _, _, _) in &mut extra_clones {
            guest_interrupts_before
                .push(serial.command("local-timer-interrupts-read", "LOCAL-TIMER-INTERRUPTS ")?);
            guest_rtc_before.push(serial.command("rtc-read", "RTC ")?);
        }
        let mut guest_clock_before = vec![
            aserial.command("clock-read", "CLOCK ")?,
            bserial.command("clock-read", "CLOCK ")?,
        ];
        for (_, _, serial, _, _, _, _) in &mut extra_clones {
            guest_clock_before.push(serial.command("clock-read", "CLOCK ")?);
        }
        let mut paused_statuses = Vec::new();
        let mut resumed_statuses = Vec::new();
        paused_statuses.push(stop_and_verify(&mut aq)?);
        paused_statuses.push(stop_and_verify(&mut bq)?);
        let mut extra_qmps = Vec::new();
        for (vm, _, _, _, _, _, _) in &extra_clones {
            let mut qmp = vm.qmp()?;
            paused_statuses.push(stop_and_verify(&mut qmp)?);
            extra_qmps.push(qmp);
        }
        let (parked_cpu_sample_interval_ms, parked_cpu_ticks) = sample_cpu_ticks(&clone_pids)?;
        let resume_started = Instant::now();
        resumed_statuses.push(resume_and_verify(&mut aq)?);
        resumed_statuses.push(resume_and_verify(&mut bq)?);
        for qmp in &mut extra_qmps {
            resumed_statuses.push(resume_and_verify(qmp)?);
        }
        let resume_qmp_elapsed_ms = resume_started.elapsed().as_millis();
        let mut guest_clock_after = vec![
            aserial.command("clock-read", "CLOCK ")?,
            bserial.command("clock-read", "CLOCK ")?,
        ];
        for (_, _, serial, _, _, _, _) in &mut extra_clones {
            guest_clock_after.push(serial.command("clock-read", "CLOCK ")?);
        }
        let mut guest_timer_after = vec![
            aserial.command("timer-read", "TIMER-EXPIRATIONS ")?,
            bserial.command("timer-read", "TIMER-EXPIRATIONS ")?,
        ];
        for (_, _, serial, _, _, _, _) in &mut extra_clones {
            guest_timer_after.push(serial.command("timer-read", "TIMER-EXPIRATIONS ")?);
        }
        let mut guest_interrupts_after = vec![
            aserial.command("local-timer-interrupts-read", "LOCAL-TIMER-INTERRUPTS ")?,
            bserial.command("local-timer-interrupts-read", "LOCAL-TIMER-INTERRUPTS ")?,
        ];
        let mut guest_rtc_after = vec![
            aserial.command("rtc-read", "RTC ")?,
            bserial.command("rtc-read", "RTC ")?,
        ];
        for (_, _, serial, _, _, _, _) in &mut extra_clones {
            guest_interrupts_after
                .push(serial.command("local-timer-interrupts-read", "LOCAL-TIMER-INTERRUPTS ")?);
            guest_rtc_after.push(serial.command("rtc-read", "RTC ")?);
        }
        let guest_timer_deltas = guest_timer_before
            .iter()
            .zip(&guest_timer_after)
            .enumerate()
            .map(|(index, (before, after))| {
                let before = parse_guest_timer_expirations(before)?;
                let after = parse_guest_timer_expirations(after)?;
                Ok(json!({
                    "clone_index":index,
                    "expirations_before_pause":before,
                    "expirations_after_resume":after,
                    "observed_delta":after.checked_sub(before)
                }))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let guest_clock_deltas = guest_clock_before
            .iter()
            .zip(&guest_clock_after)
            .enumerate()
            .map(|(index, (before, after))| {
                let before = parse_guest_clock(before)?;
                let after = parse_guest_clock(after)?;
                let local_interrupts_before =
                    parse_guest_local_timer_interrupts(&guest_interrupts_before[index])?;
                let local_interrupts_after =
                    parse_guest_local_timer_interrupts(&guest_interrupts_after[index])?;
                let local_interrupts_per_cpu_before =
                    parse_guest_local_timer_interrupts_per_cpu(&guest_interrupts_before[index])?;
                let local_interrupts_per_cpu_after =
                    parse_guest_local_timer_interrupts_per_cpu(&guest_interrupts_after[index])?;
                let local_interrupts_per_cpu_delta =
                    match (&local_interrupts_per_cpu_before, &local_interrupts_per_cpu_after) {
                        (Some(before), Some(after)) if before.len() == after.len() => before
                            .iter()
                            .zip(after)
                            .map(|(before, after)| after.checked_sub(*before))
                            .collect::<Option<Vec<_>>>(),
                        _ => None,
                    };
                let rtc_before = parse_guest_rtc_epoch(&guest_rtc_before[index])?;
                let rtc_after = parse_guest_rtc_epoch(&guest_rtc_after[index])?;
                Ok(json!({
                    "clone_index":index,
                    "realtime_before_ms":before.0,
                    "realtime_after_ms":after.0,
                    "realtime_delta_ms":after.0 as i128 - before.0 as i128,
                    "uptime_before_ms":before.1,
                    "uptime_after_ms":after.1,
                    "uptime_delta_ms":after.1 as i128 - before.1 as i128,
                    "local_timer_interrupts_before":local_interrupts_before,
                    "local_timer_interrupts_after":local_interrupts_after,
                    "local_timer_interrupts_delta":local_interrupts_before.zip(local_interrupts_after).and_then(|(before, after)| after.checked_sub(before)),
                    "local_timer_interrupts_per_cpu_before":local_interrupts_per_cpu_before,
                    "local_timer_interrupts_per_cpu_after":local_interrupts_per_cpu_after,
                    "local_timer_interrupts_per_cpu_delta":local_interrupts_per_cpu_delta,
                    "rtc_epoch_before_seconds":rtc_before,
                    "rtc_epoch_after_seconds":rtc_after,
                    "rtc_epoch_delta_seconds":rtc_before.zip(rtc_after).and_then(|(before, after)| after.checked_sub(before))
                }))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut guests_responsive_after_resume = expect_value(&mut aserial, "ping", "PONG")?
            && expect_value(&mut bserial, "ping", "PONG")?;
        for (_, _, serial, _, _, _, _) in &mut extra_clones {
            guests_responsive_after_resume &= expect_value(serial, "ping", "PONG")?;
        }
        parking_verified = paused_statuses.iter().all(|paused| *paused)
            && resumed_statuses.iter().all(|running| *running)
            && guests_responsive_after_resume;
        parking_details = json!({
            "requested":true,
            "paused_statuses":paused_statuses,
            "resumed_statuses":resumed_statuses,
            "cpu_sample_interval_ms":parked_cpu_sample_interval_ms,
            "qemu_process_cpu_ticks":parked_cpu_ticks,
            "resume_qmp_elapsed_ms":resume_qmp_elapsed_ms,
            "guest_clock_samples":guest_clock_deltas,
            "guest_timerfd_expiration_samples":guest_timer_deltas,
            "guests_responsive_after_resume":guests_responsive_after_resume,
            "guest_clock_scope":"wall time, /proc/uptime, /proc/interrupts LOC counters, and /sys/class/rtc/rtc0/since_epoch sampled around QMP pause; timerfd expiration counters sampled before pause and after resume; post-resume reads include execution after resume and do not isolate events during pause"
        });
    }
    let (sibling_timer_isolation_verified, sibling_timer_isolation_details) =
        if sibling_timer_isolation {
            run_sibling_timer_isolation(&mut aq, &mut bq, &mut aserial, &mut bserial)?
        } else {
            (true, json!({"requested": false}))
        };
    // `-no-reboot` turns a guest reboot into QEMU shutdown. The guest may reset
    // its UART before the acknowledgement drains, so observe the process/QMP
    // state instead of waiting for a serial reply that can be lost on reset.
    aserial.send("reboot")?;
    let reboot_deadline = Instant::now() + Duration::from_secs(5);
    let mut a_reboot_process_status = None;
    let mut a_reboot_qmp_status = None;
    while Instant::now() < reboot_deadline {
        a_reboot_process_status = a.child.try_wait().map_err(|e| e.to_string())?;
        if a_reboot_process_status.is_some() {
            a_reboot_qmp_status = None;
            break;
        }
        a_reboot_qmp_status = aq
            .execute("query-status", None)
            .ok()
            .and_then(|status| status["status"].as_str().map(str::to_owned));
        if a_reboot_qmp_status
            .as_deref()
            .is_some_and(|status| status != "running")
        {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    let a_reboot_observed = a_reboot_process_status.is_some()
        || a_reboot_qmp_status
            .as_deref()
            .is_some_and(|status| status != "running");
    let b_survives_guest_reboot = expect_value(&mut bserial, "ping", "PONG")?;
    let overlay_after = [
        allocated_bytes(&overlays[0])?,
        allocated_bytes(&overlays[1])?,
    ];
    let ram_hash_after = sha256(&ram)?;
    let template_ram_unchanged = ram_hash_before == ram_hash_after;
    let mac_unique = a_mac_guest == format!("MAC {}", clone_identities[0].mac)
        && b_mac_guest == format!("MAC {}", clone_identities[1].mac);
    a.child.kill().map_err(|e| e.to_string())?;
    a.child.wait().map_err(|e| e.to_string())?;
    let b_survives_a_kill = expect_value(&mut bserial, "ping", "PONG")?;
    let mut range_after_verified = !range;
    if range {
        let attacker = &mut extra_clones.last_mut().ok_or("missing attacker")?.2;
        range_after_verified = attacker.command("udp-probe 10.77.0.11", "UDP ")?
            == format!("UDP {}", clone_identities[1].machine_id);
    }
    let mut surviving_clones_verified = expect_value(&mut bserial, "disk-read", "DISK 66")?;
    surviving_clones_verified &= expect_value(
        &mut bserial,
        "ram-read",
        if divergence_all && divergence_pages > 0 {
            "RAM 166"
        } else {
            "RAM 90"
        },
    )?;
    for (_, _, serial, index, identity, _, _) in &mut extra_clones {
        let expected_ram = if divergence_all && divergence_pages > 0 {
            167 + *index
        } else {
            100 + *index
        };
        let identity_reply = serial.command("identity-read", "IDENTITY ")?;
        surviving_clones_verified &= expect_value(serial, "ping", "PONG")?
            && guest_identity_value(identity).is_some_and(|expected| expected == identity_reply)
            && serial.command("disk-read", "DISK ")? == format!("DISK {}", 10 + *index)
            && serial.command("ram-read", "RAM ")? == format!("RAM {expected_ram}");
    }
    let guest_crash_requested = !extra_clones.is_empty();
    let (guest_crash_observed, guest_crash_survivors_verified, guest_crash_qemu_alive) =
        if let Some((crash_vm, _, crash_serial, _, _, _, _)) = extra_clones.first_mut() {
            crash_serial.send("kernel-crash")?;
            let crash_observed =
                crash_serial.observe_raw("Kernel panic", Duration::from_secs(8))?;
            let qemu_alive = crash_vm
                .child
                .try_wait()
                .map_err(|error| error.to_string())?
                .is_none()
                && crash_vm.qmp()?.execute("query-status", None).is_ok();
            let mut survivors = expect_value(&mut bserial, "ping", "PONG")?;
            for (_, _, serial, _, _, _, _) in extra_clones.iter_mut().skip(1) {
                survivors &= expect_value(serial, "ping", "PONG")?;
            }
            (crash_observed, survivors, qemu_alive)
        } else {
            (false, false, false)
        };
    let guest_crash_isolation_verified = guest_crash_requested
        && guest_crash_observed
        && guest_crash_survivors_verified
        && guest_crash_qemu_alive;
    let extra_measurements = extra_clones
        .iter()
        .map(
            |(vm, migration, _, index, identity_guest, mac_guest, vmgenid)| {
                Ok(json!({
                    "index": index,
                    "pid": vm.pid(),
                    "qemu_command": vm.command,
                    "memory": measure(vm.pid())?,
                    "ram_mapping": measure_mapping(vm.pid(), &ram, page_size_bytes)?,
                    "idle_cpu_ticks": clone_idle_cpu_ticks[*index as usize],
                    "active_cpu_ticks": clone_active_cpu_ticks[*index as usize],
                    "active_cpu_percent_one_core": cpu_ticks_as_percent_of_one_core(clone_active_cpu_ticks[*index as usize], clone_active_cpu_sample_interval_ms, ticks_per_second),
                    "disk_benchmark": if guest.disk.is_some(){json!(clone_disk_benchmark[*index as usize])}else{Value::Null},
                    "overlay_allocated_bytes": allocated_bytes(&overlays[*index as usize])?,
                    "identity_guest": identity_guest,
                    "mac_guest": mac_guest,
                    "vmgenid": vmgenid,
                    "vcpu_indexes": extra_vcpu_indexes[*index as usize - 2],
                    "migration": migration,
                }))
            },
        )
        .collect::<Result<Vec<_>, String>>()?;
    let mut all_macs_unique = mac_unique;
    for (_, _, _, index, _, mac_guest, _) in &extra_clones {
        all_macs_unique &= mac_guest == &format!("MAC {}", clone_identities[*index as usize].mac);
    }
    let total_overlay_allocated_bytes = overlays
        .iter()
        .map(|overlay| allocated_bytes(overlay))
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .sum::<u64>();
    let ksm_counters_after = crate::inspect::ksm_status().ok();
    let ksmd_cpu_ticks_after = ksmd_cpu_ticks();
    let ksmd_cpu_ticks_delta = ksmd_cpu_ticks_before
        .zip(ksmd_cpu_ticks_after)
        .and_then(|(before, after)| after.checked_sub(before));
    let guest_crash_result = json!({
        "requested":guest_crash_requested,
        "crash_observed":guest_crash_observed,
        "other_clones_survived":guest_crash_survivors_verified,
        "crashed_clone_qemu_alive":guest_crash_qemu_alive,
        "isolation_verified":guest_crash_isolation_verified,
        "status":if guest_crash_requested {"performed"} else {"not run; requires at least three clones"}
    });
    let mut result = json!({
        "experiment":"two-clone-cow-probe",
        "host":host,
        "guest":guest.metadata,
        "distribution_checkpoint":distribution,
        "qemu_version":output(Command::new("qemu-system-x86_64").arg("--version"))?.lines().next(),
        "kernel_version":output(Command::new("uname").arg("-r"))?.trim(),
        "guest_ram_mib":ram_mib,
        "guest_vcpus":vcpus,
        "divergence_region_bytes":u64::from(TEST_REGION_MIB)*1024*1024,
        "divergence_scope":if divergence_all { "all clones" } else { "clone A only" },
        "divergence_all_verified":divergence_all_verified,
        "snapshots":{"before_divergence":snapshot_before,"after_divergence":snapshot_after},
        "ram_divergence_pages":divergence_pages,
        "ram_divergence_bytes":u64::from(divergence_pages) * 4096,
        "effective_ram_divergence_percent":(u64::from(divergence_pages) * 100 + u64::from(TEST_REGION_PAGES) / 2) / u64::from(TEST_REGION_PAGES),
        "host_mem_available_kib_at_start":available_kib,
        "host_mem_required_kib":required_available_kib,
        "ksm_run":fs::read_to_string("/sys/kernel/mm/ksm/run").unwrap_or_default().trim(),
        "ksm_telemetry":{"scope":"host-global counters; other KSM workloads may affect deltas","counters_before":ksm_counters_before,"counters_after":ksm_counters_after,"ksmd_cpu_ticks_before":ksmd_cpu_ticks_before,"ksmd_cpu_ticks_after":ksmd_cpu_ticks_after,"ksmd_cpu_ticks_delta":ksmd_cpu_ticks_delta},
        "baseline":{"count":count,"vms":baseline_measurements,"cgroup_memory_at_measurement":baseline_cgroup_memory,"time_to_count_ready_ms":baseline_elapsed_ms,"idle_cpu_sample_interval_ms":baseline_cpu_sample_interval_ms,"active_cpu_sample_interval_ms":baseline_active_cpu_sample_interval_ms},
        "template":{"qemu_command":template_command,"memory_file_bytes":ram_mib * 1024 * 1024,"memory_file_allocated_bytes":allocated_bytes(&ram)?,"memory_file_resident_bytes":memory_file_resident_bytes,"memory_sha256":ram_hash_after,"vmgenid":template_vmgenid,"machine_state_allocated_bytes":allocated_bytes(&state)?,"migration":template_migration},
        "disk_storage":{"base_allocated_bytes":allocated_bytes(&base)?,"total_clone_overlay_allocated_bytes":total_overlay_allocated_bytes},
        "clones":{"count":count,"idle_cpu_sample_interval_ms":clone_cpu_sample_interval_ms,"a":{"pid":a.pid(),"qemu_command":a.command,"memory":before_a,"ram_mapping":before_ram_a,"idle_cpu_ticks":clone_idle_cpu_ticks[0],"after_ram_write_memory":after_ram_a,"after_ram_write_ram_mapping":after_ram_mapping_a,"mac_guest":a_mac_guest,"identity_guest":a_identity_guest,"vmgenid":a_vmgenid,"vcpu_indexes":a_vcpu_indexes,"overlay_initial_allocated_bytes":overlay_before[0],"overlay_final_allocated_bytes":overlay_after[0],"overlay_after_full_write_allocated_bytes":a_overlay_after_full_write,"migration":a_migration},
                  "b":{"pid":b.pid(),"qemu_command":b.command,"memory":before_b,"ram_mapping":before_ram_b,"idle_cpu_ticks":clone_idle_cpu_ticks[1],"after_a_ram_write_memory":after_ram_b,"after_a_ram_write_ram_mapping":after_ram_mapping_b,"mac_guest":b_mac_guest,"identity_guest":b_identity_guest,"vmgenid":b_vmgenid,"vcpu_indexes":b_vcpu_indexes,"overlay_initial_allocated_bytes":overlay_before[1],"overlay_final_allocated_bytes":overlay_after[1],"migration":b_migration},
                  "extra":extra_measurements,
                  "time_to_count_resumed_ms":clone_elapsed_ms},
        "ram_isolation":ram_isolation,"disk_isolation":disk_isolation,"extra_clone_isolation":extra_guest_isolation,"full_disk_isolation":full_disk_isolation,"b_survives_guest_reboot":b_survives_guest_reboot,"template_ram_unchanged":template_ram_unchanged,"backing_verified":true,"mac_unique":all_macs_unique,"identity_unique":identity_unique,"vmgenid_unique":vmgenid_unique,"b_survives_a_kill":b_survives_a_kill,"parking_verified":parking_verified,"parking":parking_details,
        "guest_crash":guest_crash_result,
        "vcpu_register_state":vcpu_register_state,
        "vcpu_register_state_verified":vcpu_register_state_verified,
        "rtc_alarm":rtc_alarm,
        "rtc_alarm_verified":rtc_alarm_verified
    });
    result["divergence_content"] = json!(divergence_content.as_str());
    result["settle_secs"] = json!(settle_secs);
    result["sibling_timer_isolation_verified"] = json!(sibling_timer_isolation_verified);
    result["sibling_timer_isolation"] = sibling_timer_isolation_details;
    result["kernel_provenance"] = kernel_provenance;
    result["rtc_pause_diagnostic"] = rtc_pause_diagnostic.unwrap_or_else(|| {
        json!({"status":"not-requested","how_to_enable":"densevm probe --rtc-pause-diagnostic --rtc-clock host|rt|vm"})
    });
    result["nmi_isolation"] = nmi_isolation;
    result["nmi_isolation_verified"] = json!(nmi_isolation_verified);
    result["maskable_interrupt_isolation"] = maskable_interrupt_isolation;
    result["maskable_interrupt_isolation_verified"] = json!(maskable_interrupt_isolation_verified);
    result["tsc_aux_state"] = tsc_aux_state;
    result["tsc_aux_state_verified"] = json!(tsc_aux_state_verified);
    result["clones"]["active_cpu_sample_interval_ms"] = json!(clone_active_cpu_sample_interval_ms);
    result["clones"]["a"]["active_cpu_ticks"] = json!(clone_active_cpu_ticks[0]);
    result["clones"]["a"]["active_cpu_percent_one_core"] = json!(cpu_ticks_as_percent_of_one_core(
        clone_active_cpu_ticks[0],
        clone_active_cpu_sample_interval_ms,
        ticks_per_second
    ));
    result["clones"]["b"]["active_cpu_ticks"] = json!(clone_active_cpu_ticks[1]);
    result["clones"]["b"]["active_cpu_percent_one_core"] = json!(cpu_ticks_as_percent_of_one_core(
        clone_active_cpu_ticks[1],
        clone_active_cpu_sample_interval_ms,
        ticks_per_second
    ));
    result["clones"]["a"]["disk_benchmark"] = if guest.disk.is_some() {
        json!(clone_disk_benchmark[0])
    } else {
        Value::Null
    };
    result["clones"]["b"]["disk_benchmark"] = if guest.disk.is_some() {
        json!(clone_disk_benchmark[1])
    } else {
        Value::Null
    };
    result["active_cpu_workload"] = json!({"guest_command":format!("cpu-burn {ACTIVE_CPU_BURN_MS}"),"sample_interval_ms":clone_active_cpu_sample_interval_ms,"cpu_ticks_units":"raw /proc/<pid>/stat scheduler ticks","ticks_per_second":ticks_per_second});
    result["disk_io_benchmark"] = if guest.disk.is_some() {
        json!({"guest_command":"disk-bench 16","scope":"per-guest ext4 file; each 4 KiB write followed by fdatasync; latencies measured inside guest"})
    } else {
        Value::Null
    };
    result["range"] = json!({"enabled":range,"backend":guest.netdev,"attacker_index":if range {Some(count-1)} else {None},"target_count":if range {Some(count-1)} else {None},"connectivity_before":range_before_verified,"connectivity_after_target_kill":range_after_verified,"network_benchmark":range_network_benchmark});
    result["process_isolation"] = json!(process_isolation);
    result["process_isolation_status"] = json!(process_isolation_status);
    result["process_isolation_scope"] = json!(process_isolation_scope);
    result["process_isolation_pair_verified"] = json!(pair_process_isolation);
    result["guest_oom"] = json!({
        "requested":!skip_guest_oom,
        "status":if skip_guest_oom {"skipped"} else if guest_oom_isolation_verified {"verified"} else {"failed"},
        "total_worker_allocation_bytes":8 * 64 * 1024 * 1024u64,
        "response":guest_oom_response,
        "oom_kill_delta":guest_oom_kill_delta,
        "worker_oom_killed":(!skip_guest_oom).then_some(guest_oom_killed_worker),
        "all_guests_survived":(!skip_guest_oom).then_some(guests_survive_oom_pressure),
        "isolation_verified":(!skip_guest_oom).then_some(guest_oom_isolation_verified)
    });
    result["ssh_host_keys"] = json!({
        "present":ssh_host_keys_present,
        "unique":ssh_host_keys_unique,
        "identity_responses":all_ssh_identity_guests
    });
    let ssh_offered = ssh_offered_report(
        ssh_offered_requested,
        &ssh_offered_responses,
        &clone_identity_guests,
    );
    let ssh_offered_verified = ssh_offered["status"] == "VERIFIED";
    result["ssh_host_keys"]["offered"] = ssh_offered;
    result["dhcp_identity"] = dhcp_identity_report(
        &guest.metadata,
        dhcp_identity_requested,
        &dhcp_identity_responses,
        &all_ssh_identity_guests,
    );
    record_identity_validation(
        &mut result,
        identity_validation,
        identity_validation_verified,
    );
    let vmgenid_guest_reaction_verified = vmgenid_reactions_verified(&clone_identity_guests);
    result["vmgenid_guest_reaction"] = json!({
        "status":if vmgenid_guest_reaction_verified {"VERIFIED"} else {"UNKNOWN"},
        "measurement":"positive delta in the Linux kernel log message emitted by add_vmfork_randomness before host entropy injection",
        "clone_responses":clone_identity_guests.iter().filter_map(|reply| reply.split(" | ").nth(3)).collect::<Vec<_>>()
    });
    result["surviving_clones_verified"] = json!(surviving_clones_verified);
    result["a_guest_reboot_observed"] = json!(a_reboot_observed);
    result["a_reboot_process_exited"] = json!(a_reboot_process_status.is_some());
    result["a_reboot_qmp_status"] = json!(a_reboot_qmp_status);
    fs::write(
        out.join("result.json"),
        serde_json::to_vec_pretty(&result).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!("{}", out.join("result.json").display());
    if !(ram_isolation
        && disk_isolation
        && template_ram_unchanged
        && all_macs_unique
        && identity_unique
        && ssh_host_keys_unique
        && identity_validation_verified != Some(false)
        && (!run_dhcp_identity || dhcp_identity_unique)
        && (!ssh_offered_requested || ssh_offered_verified)
        && vmgenid_unique
        && extra_guest_isolation
        && full_disk_isolation
        && b_survives_guest_reboot
        && b_survives_a_kill
        && parking_verified
        && sibling_timer_isolation_verified
        && divergence_all_verified
        && process_isolation != Some(false)
        && guest_oom_check_passed
        && (!guest_crash_requested || guest_crash_isolation_verified)
        && surviving_clones_verified
        && a_reboot_observed
        && range_before_verified
        && range_after_verified
        && vcpu_register_state_verified != Some(false)
        && nmi_isolation_verified != Some(false)
        && maskable_interrupt_isolation_verified != Some(false)
        && tsc_aux_state_verified != Some(false)
        && rtc_alarm_verified != Some(false))
    {
        return Err("one or more isolation checks failed; see result.json".into());
    }
    Ok(())
}

fn prospective_output_dir(out: &Path) -> Result<PathBuf, String> {
    if out.exists() {
        return Err(format!(
            "output directory already exists: {}",
            out.display()
        ));
    }
    let absolute = if out.is_absolute() {
        out.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| format!("read current directory: {error}"))?
            .join(out)
    };
    let file_name = absolute
        .file_name()
        .ok_or_else(|| format!("output path has no final directory name: {}", out.display()))?;
    let parent = absolute
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("/"));
    let parent = fs::canonicalize(parent)
        .map_err(|error| format!("resolve output parent {}: {error}", parent.display()))?;
    Ok(parent.join(file_name))
}

fn validate_output_socket_paths(out: &Path, count: u32, guest_login: bool) -> Result<(), String> {
    if count == 0 {
        return Err("QEMU socket preflight requires at least one VM".into());
    }
    let mut names = vec!["template".to_string()];
    for index in 0..count {
        names.push(format!("baseline-{index:03}"));
        names.push(format!("clone-{index:03}"));
    }
    for name in names {
        let mut suffixes = vec!["qmp.sock", "serial.sock"];
        if guest_login {
            suffixes.push("login.sock");
        }
        for suffix in suffixes {
            let socket = out.join(format!("{name}.{suffix}"));
            crate::qmp::validate_unix_socket_path(&socket)
                .map_err(|error| format!("{error}; choose a shorter output directory"))?;
        }
    }
    Ok(())
}

fn prepare_identity(serial: &mut Serial, identity: &CloneIdentity) -> Result<String, String> {
    let vmgenid_reaction = serial.command("vmgenid-reaction-read", "VMGENID-REACTION ")?;
    serial.command(
        &format!("entropy-add {}", identity.entropy_hex()),
        "RNG-RESEEDED",
    )?;
    serial.command(
        &format!("identity-set {}", identity.machine_id),
        "IDENTITY-SET ",
    )?;
    let guest_identity = serial.command("identity-read", "IDENTITY ")?;
    let ssh_identity = serial.command("ssh-identity-read", "SSH-IDENTITY ")?;
    let dhcp_identity = serial.command("dhcp-identity-read", "DHCP-IDENTITY ")?;
    Ok(format!(
        "{guest_identity} | {ssh_identity} | {dhcp_identity} | {vmgenid_reaction}"
    ))
}

fn identity_matches(reply: &str, identity: &str) -> bool {
    let Some((guest_identity, ssh_identity)) = reply.split_once(" | ") else {
        return false;
    };
    guest_identity
        == format!(
            "IDENTITY {identity} densevm-{} RNG-RESEEDED",
            &identity[..12]
        )
        && ssh_identity.starts_with("SSH-IDENTITY ")
}

fn guest_identity_value(reply: &str) -> Option<&str> {
    reply
        .split_once(" | ")
        .map(|(guest_identity, _)| guest_identity)
}

fn ssh_identity_value(reply: &str) -> Option<&str> {
    reply.split(" | ").nth(1)?.strip_prefix("SSH-IDENTITY ")
}

fn dhcp_identity_value(reply: &str) -> Option<&str> {
    reply.split(" | ").nth(2)
}

fn ssh_identities_are_unique(replies: &[String]) -> bool {
    let Some(values) = replies
        .iter()
        .map(|reply| ssh_identity_value(reply))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    if values.iter().all(|value| *value == "ABSENT") {
        return true;
    }
    if values.contains(&"ABSENT") {
        return false;
    }
    let mut fingerprints = std::collections::HashSet::new();
    for value in values {
        let entries: Vec<_> = value.split(',').collect();
        if entries.is_empty()
            || entries.iter().any(|fingerprint| {
                !fingerprint.starts_with("SHA256:") || !fingerprints.insert(*fingerprint)
            })
        {
            return false;
        }
    }
    true
}

fn dhcp_identities_are_unique(replies: &[String]) -> bool {
    let mut identifiers = std::collections::HashSet::new();
    !replies.is_empty()
        && replies.iter().all(|reply| {
            let Some(identifier) = reply.strip_prefix("DHCP-IDENTITY VERIFIED ") else {
                return false;
            };
            identifier.len() == 34
                && identifier.bytes().all(|byte| byte.is_ascii_hexdigit())
                && identifiers.insert(identifier.to_ascii_lowercase())
        })
}

/// Whether the probe asks each clone's agent for `dhcp-identity-probe`: the guest
/// metadata declares the identity-validation profile, or `--dhcp-identity` was
/// given. The guest kind does not matter; an agent without support says so.
fn runs_dhcp_identity(metadata: &Value, requested: bool) -> bool {
    requested || metadata["identity_validation"] == true
}

/// One clone's reply. With `--dhcp-identity` the guest's DHCP client may be
/// untested, so a failure becomes a reply and still reaches result.json.
fn dhcp_identity_probe(serial: &mut Serial, requested: bool) -> Result<String, String> {
    if !requested {
        return serial.command("dhcp-identity-probe", "DHCP-IDENTITY VERIFIED ");
    }
    Ok(serial
        .command("dhcp-identity-probe", "DHCP-IDENTITY ")
        .unwrap_or_else(|error| format!("DHCP-IDENTITY FAILED {error}")))
}

/// Commands between `mac-read` and the process step, with clone N at position N.
/// Without `--range` and the DHCP identity step it sends nothing.
fn clone_network_step(
    serials: &mut [&mut Serial],
    range: bool,
    run_dhcp_identity: bool,
    requested: bool,
) -> Result<Vec<String>, String> {
    if range || run_dhcp_identity {
        for (index, serial) in serials.iter_mut().enumerate() {
            serial.command(&format!("network-set 10.77.0.{}", index + 10), "NETWORK ")?;
        }
    }
    if !run_dhcp_identity {
        return Ok(Vec::new());
    }
    serials
        .iter_mut()
        .map(|serial| dhcp_identity_probe(serial, requested))
        .collect()
}

/// Start `/bin/sleep 137` in clone 0, then count it in every clone. Each count
/// is requested once; a wrong count, such as 0 in clone 0, ends in a serial
/// timeout.
fn process_isolation_step(serials: &mut [&mut Serial]) -> Result<Vec<bool>, String> {
    serials
        .first_mut()
        .ok_or("no clone for the process step")?
        .command("process-start", "PROCESS-STARTED")?;
    serials
        .iter_mut()
        .enumerate()
        .map(|(index, serial)| {
            let wanted = format!("PROCESS-COUNT {}", u8::from(index == 0));
            expect_value(serial, "process-count", &wanted)
        })
        .collect()
}

/// The `dhcp_identity` object of result.json. `probe_replies` come from the DHCP
/// identity step; `identity_replies` are reported instead when it did not run.
fn dhcp_identity_report(
    metadata: &Value,
    requested: bool,
    probe_replies: &[String],
    identity_replies: &[String],
) -> Value {
    let debian = matches!(
        PreparedGuestKind::from_metadata(metadata),
        Ok(PreparedGuestKind::Debian)
    );
    let client_method = if debian {
        "lease from the DHCP client chosen by the guest agent (dhcpcd when the guest has no udhcpc) plus AF_PACKET observation of DHCP option 61"
    } else {
        "BusyBox udhcpc lease plus AF_PACKET observation of DHCP option 61"
    };
    let ran = runs_dhcp_identity(metadata, requested);
    let unsupported = !probe_replies.is_empty()
        && probe_replies
            .iter()
            .all(|reply| reply.starts_with("DHCP-IDENTITY UNKNOWN"));
    let (status, unique, method, reason) = if !ran {
        let reason = if debian {
            "the DHCP identity step was not requested; --dhcp-identity runs it. Unique MAC and static IP values do not prove DHCP client identity"
        } else {
            "the tested guest does not run a DHCP client; unique MAC and static IP values do not prove DHCP client identity"
        };
        ("UNKNOWN", None, "not measured", reason)
    } else if unsupported {
        (
            "UNKNOWN",
            None,
            "not measured",
            "the guest agent did not run a DHCP client; see guest_responses",
        )
    } else if dhcp_identities_are_unique(probe_replies) {
        (
            "VERIFIED",
            Some(true),
            client_method,
            "each clone sent its machine-id-derived option 61 and received a DHCP lease",
        )
    } else {
        (
            "FAILED",
            Some(false),
            client_method,
            "the clones did not all report a lease and a distinct option 61; see guest_responses",
        )
    };
    let guest_responses: Vec<&str> = if ran {
        probe_replies.iter().map(String::as_str).collect()
    } else {
        identity_replies
            .iter()
            .filter_map(|reply| dhcp_identity_value(reply))
            .collect()
    };
    json!({
        "requested_by_flag":requested,
        "status":status,
        "unique":unique,
        "method":method,
        "guest_responses":guest_responses,
        "reason":reason
    })
}

/// One clone's `ssh-offered-read` reply. A failure becomes a reply, as in the DHCP
/// step, so it still reaches result.json.
fn ssh_offered_probe(serial: &mut Serial) -> String {
    serial
        .command("ssh-offered-read", "SSH-OFFERED ")
        .unwrap_or_else(|error| format!("SSH-OFFERED FAILED {error}"))
}

/// Sorted fingerprints of a comma-separated list of `SHA256:` entries, or an
/// empty list for `ABSENT`. Any other entry makes the list invalid.
fn sorted_ssh_fingerprints(value: &str) -> Option<Vec<&str>> {
    if value == "ABSENT" {
        return Some(Vec::new());
    }
    let mut fingerprints: Vec<&str> = value.split(',').collect();
    if fingerprints.iter().any(|fingerprint| {
        fingerprint
            .strip_prefix("SHA256:")
            .is_none_or(|rest| rest.is_empty())
    }) {
        return None;
    }
    fingerprints.sort_unstable();
    Some(fingerprints)
}

/// The fingerprints one clone's agent offers, from an `SSH-OFFERED` reply.
fn ssh_offered_fingerprints(reply: &str) -> Option<Vec<&str>> {
    sorted_ssh_fingerprints(reply.strip_prefix("SSH-OFFERED ")?)
}

/// The fingerprints of one clone's key files, from its identity reply.
fn ssh_key_file_fingerprints(identity_reply: &str) -> Option<Vec<&str>> {
    sorted_ssh_fingerprints(ssh_identity_value(identity_reply)?)
}

/// The `ssh_host_keys.offered` object of result.json. `replies` are one
/// `SSH-OFFERED` reply per clone, in clone order; `clone_identity_guests` are the
/// same clones' identity replies, whose SSH field lists their key files.
///
/// VERIFIED: every clone offers exactly its own key-file set, and no fingerprint
/// repeats across clones. UNKNOWN: the step was not requested, or every clone
/// reports ABSENT. FAILED: anything else, including an error reply.
fn ssh_offered_report(
    requested: bool,
    replies: &[String],
    clone_identity_guests: &[String],
) -> Value {
    let guest_responses: Vec<&str> = replies.iter().map(String::as_str).collect();
    let all_absent =
        !replies.is_empty() && replies.iter().all(|reply| reply == "SSH-OFFERED ABSENT");
    if !requested || all_absent {
        return json!({
            "requested":requested,
            "status":"UNKNOWN",
            "unique":null,
            "matches_key_files":null,
            "guest_responses":guest_responses
        });
    }
    let offered: Option<Vec<Vec<&str>>> = replies
        .iter()
        .map(|reply| ssh_offered_fingerprints(reply))
        .collect();
    let key_files: Option<Vec<Vec<&str>>> = clone_identity_guests
        .iter()
        .map(|reply| ssh_key_file_fingerprints(reply))
        .collect();
    let measured = !replies.is_empty();
    let matches_key_files = measured
        && match (&offered, &key_files) {
            (Some(offered), Some(key_files)) => {
                offered.len() == key_files.len()
                    && offered
                        .iter()
                        .zip(key_files)
                        .all(|(offered, files)| offered == files)
            }
            _ => false,
        };
    let unique = measured
        && offered.as_ref().is_some_and(|clones| {
            let mut seen = std::collections::HashSet::new();
            clones
                .iter()
                .flatten()
                .all(|fingerprint| seen.insert(*fingerprint))
        });
    let verified = matches_key_files && unique;
    json!({
        "requested":requested,
        "status":if verified {"VERIFIED"} else {"FAILED"},
        "unique":unique,
        "matches_key_files":matches_key_files,
        "guest_responses":guest_responses
    })
}

/// Writes both top-level keys: whether the guest metadata declares the profile,
/// and the result of its check.
fn record_identity_validation(result: &mut Value, declared: bool, verified: Option<bool>) {
    result["identity_validation"] = json!(declared);
    result["identity_validation_verified"] = json!(verified);
}

/// Result of the identity-validation profile: `None` (JSON null) when the guest
/// metadata does not declare the profile, because the combined SSH and DHCP
/// check then did not run.
fn identity_validation_verified(
    profile_declared: bool,
    ssh_host_keys_verified: bool,
    dhcp_identity_unique: bool,
) -> Option<bool> {
    profile_declared.then_some(ssh_host_keys_verified && dhcp_identity_unique)
}

fn vmgenid_reactions_verified(replies: &[String]) -> bool {
    !replies.is_empty()
        && replies.iter().all(|reply| {
            reply
                .split(" | ")
                .nth(3)
                .and_then(|field| field.strip_prefix("VMGENID-REACTION VERIFIED event_delta="))
                .and_then(|delta| delta.parse::<u64>().ok())
                .is_some_and(|delta| delta > 0)
        })
}

pub fn run_baseline(
    out: &Path,
    count: u32,
    ram_mib: u64,
    tcg: bool,
    trace_translations: bool,
) -> Result<(), String> {
    if count == 0 || count > 32 {
        return Err("baseline count must be between 1 and 32".to_string());
    }
    validate_ram_mib(ram_mib)?;
    let socket_dir = prospective_output_dir(out)?;
    validate_output_socket_paths(&socket_dir, count, false)?;
    if trace_translations && !tcg {
        return Err("translation tracing requires the TCG accelerator".into());
    }
    if trace_translations && count > 2 {
        return Err("translation tracing is limited to at most two VMs to bound log size".into());
    }
    let expected_release = expected_synthetic_module_release()?;
    let selected_kernel = resolve_synthetic_kernel(&expected_release, None)?.0;
    let trace_codegen_complete =
        trace_translations && tcg && qemu_trace_event_supported("translate_block_complete")?;
    let host = crate::capabilities::host_report();
    let available_kib: u64 = fs::read_to_string("/proc/meminfo")
        .map_err(|e| e.to_string())?
        .lines()
        .find_map(|line| line.strip_prefix("MemAvailable:"))
        .and_then(|tail| tail.split_whitespace().next())
        .ok_or("MemAvailable missing from /proc/meminfo")?
        .parse()
        .map_err(|e| format!("invalid MemAvailable: {e}"))?;
    let required_kib = u64::from(count) * (ram_mib + QEMU_VM_OVERHEAD_MIB) * 1024;
    if available_kib < required_kib {
        return Err(format!(
            "need {required_kib} KiB available for {count} baseline VMs; found {available_kib} KiB"
        ));
    }
    require_probe_disk_space(&socket_dir, count, ram_mib)?;
    fs::create_dir(out).map_err(|e| format!("create new output directory: {e}"))?;
    let out = out.canonicalize().map_err(|e| e.to_string())?;
    let guest = prepare_guest(&out, None, Some(&selected_kernel))?;
    let kernel_provenance = kernel_provenance(&guest.kernel, false, true)?;
    let base = out.join("base.qcow2");
    checked(
        Command::new("qemu-img")
            .args(["create", "-f", "qcow2"])
            .arg(&base)
            .arg("64M"),
    )?;
    let start = Instant::now();
    let mut vms = Vec::new();
    let mut serials = Vec::new();
    let mut translation_logs = Vec::with_capacity(count as usize);
    for index in 0..count {
        let name = format!("baseline-{index:03}");
        let disk = out.join(format!("{name}.qcow2"));
        checked(
            Command::new("qemu-img")
                .args(["convert", "-f", "qcow2", "-O", "qcow2"])
                .arg(&base)
                .arg(&disk),
        )?;
        let mac = CloneIdentity::generate()?.mac;
        let translation_log = if trace_translations {
            Some(out.join(format!("{name}.tcg-trace.log")))
        } else {
            None
        };
        let vm = launch(LaunchConfig {
            out: &out,
            name: &name,
            disk: &disk,
            backend: RamBackend::Anonymous,
            guest: &guest,
            mac_at_boot: Some(&mac),
            incoming: false,
            vcpus: 1,
            ram_mib,
            tcg,
            translation_trace: translation_log
                .as_deref()
                .map(|path| (path, trace_codegen_complete)),
            rtc_clock: None,
        })?;
        let mut serial = vm.serial()?;
        serial.expect("READY", Duration::from_secs(60))?;
        serials.push(serial);
        translation_logs.push(translation_log);
        vms.push(vm);
    }
    let cgroup_memory_at_ready = cgroup_memory_snapshot();
    let elapsed = start.elapsed().as_millis();
    let pids: Vec<_> = vms.iter().map(Vm::pid).collect();
    let ready_trace_offsets = if trace_translations {
        Some(freeze_translation_traces(&vms, &translation_logs)?)
    } else {
        None
    };
    let (idle_cpu_sample_interval_ms, idle_cpu_ticks) = sample_cpu_ticks(&pids)?;
    let idle_trace_offsets = if trace_translations {
        Some(freeze_translation_traces(&vms, &translation_logs)?)
    } else {
        None
    };
    let mut serial_refs: Vec<_> = serials.iter_mut().collect();
    let (active_cpu_sample_interval_ms, active_cpu_ticks) =
        sample_active_cpu_ticks(&pids, &mut serial_refs)?;
    let mut final_trace_offsets = Vec::with_capacity(vms.len());
    if trace_translations {
        for (vm, log) in vms.iter().zip(&translation_logs) {
            let mut qmp = vm.qmp()?;
            stop_and_verify(&mut qmp)?;
            let offset = log
                .as_ref()
                .map(|path| {
                    fs::metadata(path)
                        .map(|metadata| metadata.len())
                        .map_err(|error| {
                            format!("measure final TCG trace {}: {error}", path.display())
                        })
                })
                .transpose()?
                .unwrap_or(0);
            final_trace_offsets.push(offset);
        }
    }
    let ticks_per_second = host["clock_ticks_per_second"].as_u64().unwrap_or(100);
    let mut guests = Vec::new();
    for index in 0..count {
        let vm = &vms[index as usize];
        let disk = out.join(format!("baseline-{index:03}.qcow2"));
        let translation = if let Some(path) = &translation_logs[index as usize] {
            let trace = fs::read_to_string(path)
                .map_err(|e| format!("read TCG trace {}: {e}", path.display()))?;
            let summary = crate::metrics::parse_tcg_translation_summary(&trace)?;
            let ready_offset = ready_trace_offsets
                .as_ref()
                .and_then(|offsets| offsets.get(index as usize))
                .copied()
                .ok_or("missing TCG trace offset at guest readiness")?;
            let idle_offset = idle_trace_offsets
                .as_ref()
                .and_then(|offsets| offsets.get(index as usize))
                .copied()
                .ok_or("missing TCG trace offset before active workload")?;
            let final_offset = final_trace_offsets
                .get(index as usize)
                .copied()
                .ok_or("missing final TCG trace offset")?;
            json!({
                "event": "translate_block",
                "events_through_final_freeze": summary.translation_block_events,
                "unique_guest_pc_count": summary.unique_guest_pc_count,
                "events_at_guest_pcs_seen_multiple_times": summary.events_at_guest_pcs_seen_multiple_times,
                "guest_pcs_seen_multiple_times": summary.guest_pcs_seen_multiple_times,
                "max_events_for_one_guest_pc": summary.max_events_for_one_guest_pc,
                "guest_pc_metric_interpretation": summary.interpretation,
                "generated_block_events": summary.generated_block_events,
                "generated_host_code_bytes_cumulative": summary.generated_host_code_bytes_cumulative,
                "translation_start_completion_event_count_delta": summary.translation_start_completion_event_count_delta,
                "generated_code_metric_interpretation": if summary.generated_block_events.is_some() { "cumulative generated TB bytes; not current code-cache residency" } else { "not available: QEMU does not expose translate_block_complete" },
                "generated_translation_wall_duration_us_cumulative": summary.generated_translation_wall_duration_us_cumulative,
                "generated_translation_wall_duration_us_max": summary.generated_translation_wall_duration_us_max,
                "translation_duration_metric_interpretation": if summary.generated_translation_wall_duration_us_cumulative.is_some() { "monotonic wall duration around setjmp_gen_code; includes scheduling delay and is not thread CPU time" } else { "not available: QEMU does not expose duration_us" },
                "phase_boundaries": {
                    "ready_freeze_log_byte": ready_offset,
                    "pre_active_freeze_log_byte": idle_offset,
                    "final_freeze_log_byte": final_offset,
                    "interpretation": "boundaries are trace-file offsets observed while QMP reports the guest paused; each boundary briefly pauses and resumes traced VMs"
                },
                "phases": {
                    "boot_through_ready_freeze": summarize_translation_phase(&trace, 0, ready_offset)?,
                    "post_ready_idle_until_pre_active_freeze": summarize_translation_phase(&trace, ready_offset, idle_offset)?,
                    "active_workload_until_final_freeze": summarize_translation_phase(&trace, idle_offset, final_offset)?
                },
                "log_path": path,
                "log_bytes": fs::metadata(path).map_err(|e| e.to_string())?.len(),
            })
        } else {
            json!({"status":"not-instrumented"})
        };
        guests.push(json!({"index":index,"pid":vm.pid(),"qemu_command":vm.command,"memory":measure(vm.pid())?,"idle_cpu_ticks":idle_cpu_ticks[index as usize],"active_cpu_ticks":active_cpu_ticks[index as usize],"active_cpu_percent_one_core":cpu_ticks_as_percent_of_one_core(active_cpu_ticks[index as usize], active_cpu_sample_interval_ms, ticks_per_second),"disk_allocated_bytes":allocated_bytes(&disk)?,"tcg_translation_trace":translation}));
    }
    let mut result = json!({"experiment":"baseline","accelerator":if tcg { "tcg" } else { "kvm" },"guest_cpu_model":if tcg { "max" } else { "host" },"host":host,"count":count,"guest_ram_mib":ram_mib,"host_mem_available_kib_at_start":available_kib,"time_to_ready_ms":elapsed,"cgroup_memory_at_ready":cgroup_memory_at_ready,"idle_cpu_sample_interval_ms":idle_cpu_sample_interval_ms,"active_cpu_sample_interval_ms":active_cpu_sample_interval_ms,"active_cpu_workload":{"guest_command":format!("cpu-burn {ACTIVE_CPU_BURN_MS}"),"ticks_per_second":ticks_per_second},"cpu_ticks_units":"raw /proc/<pid>/stat scheduler ticks","translation_metrics":if trace_translations && trace_codegen_complete { "translate_block events, guest-PC reuse, cumulative generated TB bytes, and monotonic wall duration around setjmp_gen_code; per-phase summaries split boot/readiness, idle, and active workload; generated bytes are not current cache residency, duration is not thread CPU time" } else if trace_translations { "translate_block events and guest-PC reuse split by boot/readiness, idle, and active workload; generated code size and translation duration unavailable" } else { "not instrumented in this baseline" },"translation_trace_perturbs_timing":trace_translations,"translation_trace_phase_boundary_perturbs_timing":if trace_translations { "each traced guest is briefly paused and resumed at READY and before the active workload; phase boundaries are QMP-frozen log offsets, not exact guest instruction boundaries" } else { "not applicable: translation tracing is disabled" },"vms":guests});
    result["kernel_provenance"] = kernel_provenance;
    fs::write(
        out.join("baseline.json"),
        serde_json::to_vec_pretty(&result).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    println!("{}", out.join("baseline.json").display());
    Ok(())
}
