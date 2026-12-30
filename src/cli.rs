use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaselineAccelerator {
    Kvm,
    Tcg,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RtcClock {
    Host,
    Monotonic,
    Virtual,
}

impl RtcClock {
    pub fn qemu_value(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Monotonic => "rt",
            Self::Virtual => "vm",
        }
    }
}

/// Page contents written by the probe's divergence step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DivergenceContent {
    /// Independent guest random bytes, which KSM cannot merge.
    #[default]
    Random,
    /// Bytes derived from the page index, matching across writing clones.
    Shared,
}

impl DivergenceContent {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Random => "random",
            Self::Shared => "shared",
        }
    }
}

impl std::str::FromStr for DivergenceContent {
    type Err = DivergenceOptionError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "random" => Ok(Self::Random),
            "shared" => Ok(Self::Shared),
            _ => Err(DivergenceOptionError::Content),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DivergenceOptionError {
    Content,
    SettleSecs,
}

impl std::fmt::Display for DivergenceOptionError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Content => formatter.write_str("--divergence-content must be random or shared"),
            Self::SettleSecs => write!(
                formatter,
                "--settle-secs must be an integer from 0 to {MAX_SETTLE_SECS}"
            ),
        }
    }
}

impl std::error::Error for DivergenceOptionError {}

pub const MAX_SETTLE_SECS: u32 = 300;

pub fn validate_settle_secs(seconds: u32) -> Result<u32, DivergenceOptionError> {
    if seconds > MAX_SETTLE_SECS {
        return Err(DivergenceOptionError::SettleSecs);
    }
    Ok(seconds)
}

fn parse_settle_secs(value: &str) -> Result<u32, DivergenceOptionError> {
    validate_settle_secs(
        value
            .parse()
            .map_err(|_| DivergenceOptionError::SettleSecs)?,
    )
}

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Doctor,
    Stats {
        result: PathBuf,
    },
    Probe {
        out: PathBuf,
        count: u32,
        ram_mib: u64,
        vcpus: u8,
        ksm: bool,
        divergence_pages: u32,
        park_idle: bool,
        sibling_timer_isolation: bool,
        divergence_all: bool,
        divergence_content: DivergenceContent,
        settle_secs: u32,
        guest_dir: Option<PathBuf>,
        kernel: Option<PathBuf>,
        range: bool,
        skip_guest_oom: bool,
        dhcp_identity: bool,
        ssh_offered_keys: bool,
        vcpu_register_state: bool,
        lapic_tpr_state: bool,
        nmi_isolation: bool,
        maskable_interrupt_isolation: bool,
        tsc_aux_state: bool,
        rtc_alarm: bool,
        rtc_pause_diagnostic: bool,
        rtc_clock: Option<RtcClock>,
    },
    BenchmarkBaseline {
        out: PathBuf,
        count: u32,
        ram_mib: u64,
        accelerator: BaselineAccelerator,
        trace_translations: bool,
    },
    InspectDisk {
        image: PathBuf,
    },
    InspectCloneDisk {
        id: String,
        state_dir: PathBuf,
    },
    InspectTemplate {
        manifest: PathBuf,
    },
    ValidateTemplate {
        manifest: PathBuf,
    },
    ValidateTemplateTree {
        root: PathBuf,
    },
    TemplateTree {
        root: PathBuf,
    },
    TemplateGcPlan {
        root: PathBuf,
        state_dir: PathBuf,
        keep_ids: Vec<String>,
    },
    TemplateGc {
        root: PathBuf,
        state_dir: PathBuf,
        generation_id: String,
        keep_ids: Vec<String>,
    },
    TemplateGcRecover {
        root: PathBuf,
        state_dir: PathBuf,
    },
    MemoryMap {
        pid: u32,
        path: PathBuf,
    },
    MemoryMapClone {
        id: String,
        state_dir: PathBuf,
    },
    KsmStatus,
    CloneList {
        state_dir: PathBuf,
    },
    CloneReconcile {
        state_dir: PathBuf,
    },
    CloneStop {
        id: String,
        state_dir: PathBuf,
    },
    CloneDelete {
        id: String,
        state_dir: PathBuf,
    },
    CloneStart {
        id: String,
        manifest: PathBuf,
        state_dir: PathBuf,
    },
}

fn value<I>(args: &mut I, flag: &str) -> Result<String, String>
where
    I: Iterator<Item = String>,
{
    args.next()
        .ok_or_else(|| format!("missing value for {flag}"))
}

fn parse_ram_mib(value: &str) -> Result<u64, String> {
    let ram_mib = value
        .parse::<u64>()
        .map_err(|_| "--ram-mib must be a multiple of 64 from 64 through 8192".to_string())?;
    if !(64..=8192).contains(&ram_mib) || ram_mib % 64 != 0 {
        return Err("--ram-mib must be a multiple of 64 from 64 through 8192".into());
    }
    Ok(ram_mib)
}

fn parse_baseline_options<I>(
    args: &mut I,
    default_count: u32,
) -> Result<(PathBuf, u32, u64, BaselineAccelerator, bool), String>
where
    I: Iterator<Item = String>,
{
    let mut out = None;
    let mut count = default_count;
    let mut ram_mib = 256;
    let mut accelerator = BaselineAccelerator::Kvm;
    let mut trace_translations = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value(args, "--out")?)),
            "--count" => {
                count = value(args, "--count")?
                    .parse()
                    .map_err(|_| "--count must be a positive integer".to_string())?;
                if count == 0 {
                    return Err("--count must be a positive integer".to_string());
                }
            }
            "--ram-mib" => ram_mib = parse_ram_mib(&value(args, "--ram-mib")?)?,
            "--accel" => {
                accelerator = match value(args, "--accel")?.as_str() {
                    "kvm" => BaselineAccelerator::Kvm,
                    "tcg" => BaselineAccelerator::Tcg,
                    _ => return Err("--accel must be kvm or tcg".to_string()),
                };
            }
            "--trace-translations" => trace_translations = true,
            flag => return Err(format!("unknown option {flag}")),
        }
    }
    if trace_translations && accelerator != BaselineAccelerator::Tcg {
        return Err("--trace-translations requires --accel tcg".into());
    }
    Ok((
        out.ok_or("--out is required")?,
        count,
        ram_mib,
        accelerator,
        trace_translations,
    ))
}

fn parse_probe<I>(args: &mut I) -> Result<Command, String>
where
    I: Iterator<Item = String>,
{
    let mut out = None;
    let mut count = 2;
    let mut ram_mib = 256;
    let mut vcpus = 1;
    let mut ksm = false;
    let mut park_idle = false;
    let mut sibling_timer_isolation = false;
    let mut divergence_all = false;
    let mut divergence_content = DivergenceContent::default();
    let mut settle_secs = 0;
    let mut guest_dir = None;
    let mut kernel = None;
    let mut range = false;
    let mut skip_guest_oom = false;
    let mut dhcp_identity = false;
    let mut ssh_offered_keys = false;
    let mut vcpu_register_state = false;
    let mut lapic_tpr_state = false;
    let mut nmi_isolation = false;
    let mut maskable_interrupt_isolation = false;
    let mut tsc_aux_state = false;
    let mut rtc_alarm = false;
    let mut rtc_pause_diagnostic = false;
    let mut rtc_clock = None;
    let mut divergence_pages = 32 * 256;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--out" => out = Some(PathBuf::from(value(args, "--out")?)),
            "--count" => {
                count = value(args, "--count")?
                    .parse()
                    .map_err(|_| "--count must be a positive integer".to_string())?;
                if count == 0 {
                    return Err("--count must be a positive integer".to_string());
                }
            }
            "--ram-mib" => ram_mib = parse_ram_mib(&value(args, "--ram-mib")?)?,
            "--vcpus" => {
                vcpus = value(args, "--vcpus")?
                    .parse::<u8>()
                    .map_err(|_| "--vcpus must be between 1 and 4".to_string())?;
                if !(1..=4).contains(&vcpus) {
                    return Err("--vcpus must be between 1 and 4".into());
                }
            }
            "--ksm" => ksm = true,
            "--park-idle" => park_idle = true,
            "--sibling-timer-isolation" => sibling_timer_isolation = true,
            "--divergence-all" => divergence_all = true,
            "--divergence-content" => {
                divergence_content = value(args, "--divergence-content")?
                    .parse()
                    .map_err(|error: DivergenceOptionError| error.to_string())?;
            }
            "--settle-secs" => {
                settle_secs = parse_settle_secs(&value(args, "--settle-secs")?)
                    .map_err(|error| error.to_string())?;
            }
            "--guest" => guest_dir = Some(PathBuf::from(value(args, "--guest")?)),
            "--kernel" => kernel = Some(PathBuf::from(value(args, "--kernel")?)),
            "--range" => range = true,
            "--skip-guest-oom" => skip_guest_oom = true,
            "--dhcp-identity" => dhcp_identity = true,
            "--ssh-offered-keys" => ssh_offered_keys = true,
            "--vcpu-register-state" => vcpu_register_state = true,
            "--lapic-tpr-state" => {
                lapic_tpr_state = true;
                vcpu_register_state = true;
            }
            "--nmi-isolation" => nmi_isolation = true,
            "--maskable-interrupt-isolation" => maskable_interrupt_isolation = true,
            "--tsc-aux-state" => tsc_aux_state = true,
            "--rtc-alarm" => rtc_alarm = true,
            "--rtc-pause-diagnostic" => rtc_pause_diagnostic = true,
            "--rtc-clock" => {
                rtc_clock = Some(match value(args, "--rtc-clock")?.as_str() {
                    "host" => RtcClock::Host,
                    "rt" => RtcClock::Monotonic,
                    "vm" => RtcClock::Virtual,
                    _ => return Err("--rtc-clock must be host, rt, or vm".into()),
                });
            }
            "--divergence-mib" => {
                let divergence_mib = value(args, "--divergence-mib")?
                    .parse::<u32>()
                    .map_err(|_| "--divergence-mib must be an integer from 0 to 32".to_string())?;
                if divergence_mib > 32 {
                    return Err("--divergence-mib must be an integer from 0 to 32".to_string());
                }
                divergence_pages = divergence_mib * 256;
            }
            "--divergence-percent" => {
                let percent = value(args, "--divergence-percent")?
                    .parse::<u32>()
                    .map_err(|_| {
                        "--divergence-percent must be an integer from 0 to 100".to_string()
                    })?;
                if percent > 100 {
                    return Err("--divergence-percent must be an integer from 0 to 100".to_string());
                }
                divergence_pages = (32 * 1024 / 4 * percent + 50) / 100;
            }
            flag => return Err(format!("unknown option {flag}")),
        }
    }
    if rtc_clock.is_some() && !rtc_alarm && !rtc_pause_diagnostic {
        return Err("--rtc-clock requires --rtc-alarm or --rtc-pause-diagnostic".into());
    }
    if rtc_pause_diagnostic && !rtc_alarm && rtc_clock.is_none() {
        return Err("--rtc-pause-diagnostic requires --rtc-clock host|rt|vm".into());
    }
    if rtc_pause_diagnostic && rtc_alarm {
        return Err("--rtc-pause-diagnostic cannot be combined with --rtc-alarm".into());
    }
    Ok(Command::Probe {
        out: out.ok_or("--out is required")?,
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
        dhcp_identity,
        ssh_offered_keys,
        vcpu_register_state,
        lapic_tpr_state,
        nmi_isolation,
        maskable_interrupt_isolation,
        tsc_aux_state,
        rtc_alarm,
        rtc_pause_diagnostic,
        rtc_clock,
    })
}

pub fn parse_args<I, S>(args: I) -> Result<Command, String>
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut args = args.into_iter().map(Into::into);
    let _program = args.next().ok_or("program name is required")?;
    match args.next().as_deref() {
        Some("doctor") if args.next().is_none() => Ok(Command::Doctor),
        Some("stats") => {
            let result = PathBuf::from(args.next().ok_or("result JSON path is required")?);
            if args.next().is_some() { return Err("usage: densevm stats RESULT_JSON".into()); }
            Ok(Command::Stats { result })
        },
        Some("probe") => {
            parse_probe(&mut args)
        }
        Some("benchmark") if args.next().as_deref() == Some("baseline") => {
            let (out, count, ram_mib, accelerator, trace_translations) =
                parse_baseline_options(&mut args, 1)?;
            Ok(Command::BenchmarkBaseline {
                out,
                count,
                ram_mib,
                accelerator,
                trace_translations,
            })
        }
        Some("inspect") => {
            let first = args.next().ok_or("image path or inspect target is required")?;
            if first == "clone" {
                let id = args.next().ok_or("clone ID is required")?;
                if args.next().as_deref() != Some("disk") {
                    return Err("usage: densevm inspect clone ID disk --state-dir DIR".into());
                }
                let mut state_dir = None;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--state-dir" => state_dir = Some(PathBuf::from(value(&mut args, "--state-dir")?)),
                        flag => return Err(format!("unknown option {flag}")),
                    }
                }
                Ok(Command::InspectCloneDisk {
                    id,
                    state_dir: state_dir.ok_or("--state-dir is required")?,
                })
            } else if first == "template" {
                let manifest = PathBuf::from(args.next().ok_or("template manifest path is required")?);
                if args.next().is_some() {
                    return Err("usage: densevm inspect template MANIFEST".to_string());
                }
                Ok(Command::InspectTemplate { manifest })
            } else {
                let image = PathBuf::from(first);
                if args.next().as_deref() != Some("disk") || args.next().is_some() {
                    return Err("usage: densevm inspect IMAGE disk".to_string());
                }
                Ok(Command::InspectDisk { image })
            }
        }
        Some("validate") => match args.next().as_deref() {
            Some("template") => {
                let manifest =
                    PathBuf::from(args.next().ok_or("template manifest path is required")?);
                if args.next().is_some() {
                    return Err("usage: densevm validate template MANIFEST".to_string());
                }
                Ok(Command::ValidateTemplate { manifest })
            }
            Some("template-tree") => {
                let root =
                    PathBuf::from(args.next().ok_or("template catalog root is required")?);
                if args.next().is_some() {
                    return Err("usage: densevm validate template-tree ROOT".to_string());
                }
                Ok(Command::ValidateTemplateTree { root })
            }
            _ => Err(
                "usage: densevm validate template MANIFEST | densevm validate template-tree ROOT"
                    .to_string(),
            ),
        },
        Some("template") => match args.next().as_deref() {
            Some("gc-recover") => {
                let root = PathBuf::from(args.next().ok_or("template catalog root is required")?);
                let mut state_dir = None;
                let mut apply = false;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--state-dir" => state_dir = Some(PathBuf::from(value(&mut args, "--state-dir")?)),
                        "--apply" => apply = true,
                        flag => return Err(format!("unknown option {flag}")),
                    }
                }
                if !apply {
                    return Err("template gc-recover requires explicit --apply".into());
                }
                Ok(Command::TemplateGcRecover {
                    root,
                    state_dir: state_dir.ok_or("--state-dir is required")?,
                })
            }
            Some("gc") => {
                let root = PathBuf::from(args.next().ok_or("template catalog root is required")?);
                let mut state_dir = None;
                let mut generation_id = None;
                let mut keep_ids = Vec::new();
                let mut apply = false;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--state-dir" => state_dir = Some(PathBuf::from(value(&mut args, "--state-dir")?)),
                        "--generation" => generation_id = Some(value(&mut args, "--generation")?),
                        "--keep" => keep_ids.push(value(&mut args, "--keep")?),
                        "--apply" => apply = true,
                        flag => return Err(format!("unknown option {flag}")),
                    }
                }
                if !apply {
                    return Err("template gc requires explicit --apply".into());
                }
                Ok(Command::TemplateGc {
                    root,
                    state_dir: state_dir.ok_or("--state-dir is required")?,
                    generation_id: generation_id.ok_or("--generation is required")?,
                    keep_ids,
                })
            }
            Some("tree") => {
                let root = PathBuf::from(args.next().ok_or("template catalog root is required")?);
                if args.next().is_some() {
                    return Err("usage: densevm template tree ROOT".to_string());
                }
                Ok(Command::TemplateTree { root })
            }
            Some("gc-plan") => {
                let root = PathBuf::from(args.next().ok_or("template catalog root is required")?);
                let mut state_dir = None;
                let mut keep_ids = Vec::new();
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--state-dir" => state_dir = Some(PathBuf::from(value(&mut args, "--state-dir")?)),
                        "--keep" => keep_ids.push(value(&mut args, "--keep")?),
                        flag => return Err(format!("unknown option {flag}")),
                    }
                }
                Ok(Command::TemplateGcPlan {
                    root,
                    state_dir: state_dir.ok_or("--state-dir is required")?,
                    keep_ids,
                })
            }
            _ => Err("usage: densevm template tree ROOT | densevm template gc-plan ROOT --state-dir DIR [--keep GENERATION_ID] | densevm template gc ROOT --state-dir DIR --generation ID [--keep ID] --apply | densevm template gc-recover ROOT --state-dir DIR --apply".into()),
        },
        Some("memory-map") => {
            let target = args.next().ok_or("PID or clone is required")?;
            if target == "clone" {
                let id = args.next().ok_or("clone ID is required")?;
                let mut state_dir = None;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--state-dir" => {
                            state_dir = Some(PathBuf::from(value(&mut args, "--state-dir")?));
                        }
                        flag => return Err(format!("unknown option {flag}")),
                    }
                }
                Ok(Command::MemoryMapClone {
                    id,
                    state_dir: state_dir.ok_or("--state-dir is required")?,
                })
            } else {
                let pid = target.parse().map_err(|_| "PID must be an integer")?;
                let path = PathBuf::from(args.next().ok_or("RAM path is required")?);
                if args.next().is_some() {
                    return Err("usage: densevm memory-map PID RAM_FILE".to_string());
                }
                Ok(Command::MemoryMap { pid, path })
            }
        }
        Some("ksm") if args.next().as_deref() == Some("status") && args.next().is_none() => Ok(Command::KsmStatus),
        Some("clone") => {
            let action = args.next().ok_or("clone action is required")?;
            if action == "start" {
                let id = args.next().ok_or("clone ID is required")?;
                let mut manifest = None;
                let mut state_dir = None;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--template" => manifest = Some(PathBuf::from(value(&mut args, "--template")?)),
                        "--state-dir" => state_dir = Some(PathBuf::from(value(&mut args, "--state-dir")?)),
                        flag => return Err(format!("unknown option {flag}")),
                    }
                }
                return Ok(Command::CloneStart {
                    id,
                    manifest: manifest.ok_or("--template is required")?,
                    state_dir: state_dir.ok_or("--state-dir is required")?,
                });
            }
            if action == "stop" {
                let id = args.next().ok_or("clone ID is required")?;
                let mut state_dir = None;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--state-dir" => state_dir = Some(PathBuf::from(value(&mut args, "--state-dir")?)),
                        flag => return Err(format!("unknown option {flag}")),
                    }
                }
                return Ok(Command::CloneStop {
                    id,
                    state_dir: state_dir.ok_or("--state-dir is required")?,
                });
            }
            if action == "delete" {
                let id = args.next().ok_or("clone ID is required")?;
                let mut state_dir = None;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--state-dir" => state_dir = Some(PathBuf::from(value(&mut args, "--state-dir")?)),
                        flag => return Err(format!("unknown option {flag}")),
                    }
                }
                return Ok(Command::CloneDelete {
                    id,
                    state_dir: state_dir.ok_or("--state-dir is required")?,
                });
            }
            if action == "reconcile" {
                let mut state_dir = None;
                while let Some(arg) = args.next() {
                    match arg.as_str() {
                        "--state-dir" => state_dir = Some(PathBuf::from(value(&mut args, "--state-dir")?)),
                        flag => return Err(format!("unknown option {flag}")),
                    }
                }
                return Ok(Command::CloneReconcile {
                    state_dir: state_dir.ok_or("--state-dir is required")?,
                });
            }
            if action != "list" {
                return Err("usage: densevm clone list --state-dir DIR | densevm clone reconcile --state-dir DIR | densevm clone start ID --template MANIFEST --state-dir DIR | densevm clone stop ID --state-dir DIR | densevm clone delete ID --state-dir DIR".into());
            }
            let mut state_dir = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--state-dir" => state_dir = Some(PathBuf::from(value(&mut args, "--state-dir")?)),
                    flag => return Err(format!("unknown option {flag}")),
                }
            }
            Ok(Command::CloneList {
                state_dir: state_dir.ok_or("--state-dir is required")?,
            })
        }
        _ => Err("usage: densevm probe --out DIR [--count N] [--ram-mib 64..8192] [--vcpus 1..4] | densevm benchmark baseline --out DIR --count N [--ram-mib 64..8192] [--accel kvm|tcg] [--trace-translations] | densevm inspect IMAGE disk | densevm inspect template MANIFEST | densevm validate template MANIFEST | densevm template tree ROOT | densevm clone list --state-dir DIR | densevm clone reconcile --state-dir DIR | densevm clone start ID --template MANIFEST --state-dir DIR | densevm clone stop ID --state-dir DIR | densevm clone delete ID --state-dir DIR | densevm memory-map PID RAM_FILE | densevm ksm status".to_string()),
    }
}

#[cfg(test)]
mod template_gc_cli_tests {
    use super::{Command, parse_args};
    use std::path::PathBuf;

    #[test]
    fn template_gc_recovery_requires_apply_and_state_dir() {
        assert!(
            parse_args(["densevm", "template", "gc-recover", "/catalog"].map(str::to_string))
                .is_err()
        );
        assert!(
            parse_args(
                ["densevm", "template", "gc-recover", "/catalog", "--apply"].map(str::to_string)
            )
            .is_err()
        );
        assert_eq!(
            parse_args(
                [
                    "densevm",
                    "template",
                    "gc-recover",
                    "/catalog",
                    "--state-dir",
                    "/state",
                    "--apply"
                ]
                .map(str::to_string)
            )
            .unwrap(),
            Command::TemplateGcRecover {
                root: PathBuf::from("/catalog"),
                state_dir: PathBuf::from("/state")
            }
        );
    }
}
