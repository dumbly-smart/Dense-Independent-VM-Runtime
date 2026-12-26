use serde_json::Value;
use std::process::Command;
use std::time::SystemTime;

#[test]
#[ignore = "requires local KVM and the inspected Linux/QEMU host"]
fn two_clones_resume_and_isolate_ram_and_disk() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out = std::env::temp_dir().join(format!("densevm-probe-{}-{stamp}", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args(["probe", "--out", out.to_str().unwrap()])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "probe failed; artifacts at {}",
        out.display()
    );
    let result: Value =
        serde_json::from_slice(&std::fs::read(out.join("result.json")).unwrap()).unwrap();
    assert_eq!(result["ram_isolation"], true);
    assert_eq!(result["disk_isolation"], true);
    assert_eq!(result["template_ram_unchanged"], true);
    assert_eq!(result["backing_verified"], true);
    assert_eq!(result["vmgenid_unique"], true);
    assert_eq!(result["identity_unique"], true);
    assert_eq!(result["ssh_host_keys"]["unique"], true);
    assert_eq!(result["guest_oom"]["isolation_verified"], true);
    assert!(
        result["template"]["qemu_command"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == "-object")
    );
    assert!(
        result["clones"]["a"]["qemu_command"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == "-incoming")
    );
    assert!(
        result["template"]["memory_file_resident_bytes"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(result["clones"]["a"]["memory"]["pss_kib"].as_u64().unwrap() > 0);
    assert!(result["clones"]["b"]["memory"]["pss_kib"].as_u64().unwrap() > 0);
    for vm in result["baseline"]["vms"].as_array().unwrap() {
        let ksm_stat = &vm["ksm_stat"];
        assert!(matches!(
            ksm_stat["status"].as_str(),
            Some("available" | "unavailable")
        ));
        if ksm_stat["status"] == "available" {
            assert!(ksm_stat["fields"]["ksm_merging_pages"].is_number());
        }
    }
    for phase in ["before_divergence", "after_divergence"] {
        for clone in result["snapshots"][phase]["clones"].as_array().unwrap() {
            let ksm_stat = &clone["ksm_stat"];
            assert!(matches!(
                ksm_stat["status"].as_str(),
                Some("available" | "unavailable")
            ));
            if ksm_stat["status"] == "available" {
                assert!(ksm_stat["fields"]["ksm_merging_pages"].is_number());
                assert!(ksm_stat["fields"]["ksm_process_profit"].is_number());
            }
        }
    }
    let a = &result["clones"]["a"];
    let b = &result["clones"]["b"];
    let a_shared = a["ram_mapping"]["shared_clean_kib"].as_u64().unwrap()
        + a["ram_mapping"]["shared_dirty_kib"].as_u64().unwrap();
    assert!(
        a_shared > 16 * 1024,
        "initial RAM mapping did not show shared pages"
    );
    let a_private_before = a["ram_mapping"]["private_dirty_kib"].as_u64().unwrap();
    let a_private_after = a["after_ram_write_ram_mapping"]["private_dirty_kib"]
        .as_u64()
        .unwrap();
    let b_private_before = b["ram_mapping"]["private_dirty_kib"].as_u64().unwrap();
    let b_private_after = b["after_a_ram_write_ram_mapping"]["private_dirty_kib"]
        .as_u64()
        .unwrap();
    assert!(a_private_after >= a_private_before + 24 * 1024);
    assert!(b_private_after < b_private_before + 4096);
}

#[test]
#[ignore = "requires local KVM and QEMU; runs the timerfd pause/resume experiment"]
fn parked_clones_report_guest_timerfd_samples() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out = std::env::temp_dir().join(format!("densevm-timerfd-{}-{stamp}", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args([
            "probe",
            "--skip-guest-oom",
            "--park-idle",
            "--divergence-percent",
            "0",
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "probe failed; artifacts at {}",
        out.display()
    );
    let result: Value =
        serde_json::from_slice(&std::fs::read(out.join("result.json")).unwrap()).unwrap();
    assert_eq!(result["parking_verified"], true);
    let samples = result["parking"]["guest_timerfd_expiration_samples"]
        .as_array()
        .unwrap();
    assert_eq!(samples.len(), 2);
    for sample in samples {
        assert!(sample["expirations_before_pause"].as_u64().is_some());
        assert!(sample["expirations_after_resume"].as_u64().is_some());
        assert!(sample["observed_delta"].as_u64().is_some());
    }
    let clocks = result["parking"]["guest_clock_samples"].as_array().unwrap();
    assert_eq!(clocks.len(), 2);
    for sample in clocks {
        assert!(sample.get("local_timer_interrupts_before").is_some());
        assert!(sample.get("local_timer_interrupts_after").is_some());
        assert!(sample.get("rtc_epoch_before_seconds").is_some());
        assert!(sample.get("rtc_epoch_after_seconds").is_some());
    }
    assert!(result["ram_isolation"].as_bool().unwrap());
    assert!(result["disk_isolation"].as_bool().unwrap());
}

#[test]
#[ignore = "requires local KVM and QEMU; runs six bounded sibling timerfd pause trials"]
fn running_sibling_timerfd_continues_when_other_vm_is_paused() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out = std::env::temp_dir().join(format!(
        "densevm-sibling-timer-{}-{stamp}",
        std::process::id()
    ));
    let status = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args([
            "probe",
            "--skip-guest-oom",
            "--sibling-timer-isolation",
            "--divergence-percent",
            "0",
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "probe failed; artifacts at {}",
        out.display()
    );
    let result: Value =
        serde_json::from_slice(&std::fs::read(out.join("result.json")).unwrap()).unwrap();
    assert_eq!(result["sibling_timer_isolation_verified"], true);
    let trials = result["sibling_timer_isolation"]["trials"]
        .as_array()
        .unwrap();
    assert_eq!(trials.len(), 6);
    for (clone, expected) in [("a", 3), ("b", 3)] {
        assert_eq!(
            trials
                .iter()
                .filter(|trial| trial["paused_clone"] == clone)
                .count(),
            expected
        );
    }
    for trial in trials {
        assert_eq!(trial["verified"], true);
        assert!(trial["sibling_timerfd_expirations_delta"].as_u64().unwrap() > 0);
        assert!(trial["sibling_local_timer_interrupts_per_cpu_before"].is_array());
        assert!(trial["sibling_local_timer_interrupts_per_cpu_after"].is_array());
        assert!(trial["sibling_local_timer_interrupts_per_cpu_delta"].is_array());
        assert!(
            trial["sibling_local_timer_interrupts_per_cpu_delta"]
                .as_array()
                .unwrap()
                .iter()
                .any(|delta| delta.as_u64().unwrap_or(0) > 0)
        );
        assert_eq!(trial["sibling_ping_response"], "PONG");
        assert_eq!(trial["paused_clone_qmp_status_during_sample"], "paused");
        assert_eq!(trial["sibling_qmp_status_during_sample"], "running");
        assert_eq!(trial["paused_clone_qmp_status_after_resume"], "running");
        let interval = trial["host_monotonic_interval_ns"].as_u64().unwrap();
        assert!((1_000_000_000..=2_000_000_000).contains(&interval));
    }
}

#[test]
#[ignore = "requires local KVM and QEMU; captures guest general-purpose registers with QMP"]
fn clones_report_independent_vcpu_register_snapshots() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out = std::env::temp_dir().join(format!("densevm-vcpu-{}-{stamp}", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args([
            "probe",
            "--skip-guest-oom",
            "--vcpu-register-state",
            "--vcpus",
            "2",
            "--divergence-percent",
            "0",
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "probe failed; artifacts at {}",
        out.display()
    );
    let result: Value =
        serde_json::from_slice(&std::fs::read(out.join("result.json")).unwrap()).unwrap();
    assert_eq!(result["vcpu_register_state_verified"], true);
    assert_eq!(result["process_isolation"], Value::Null);
    assert_eq!(result["process_isolation_status"], "not-requested");
    assert_eq!(result["vcpu_register_state"]["status"], "verified");
    let a = &result["vcpu_register_state"]["a"];
    let b = &result["vcpu_register_state"]["b"];
    assert_eq!(a["gs_base_expected"], a["gs_base_observed"]);
    assert_eq!(b["gs_base_expected"], b["gs_base_observed"]);
    assert!(
        a["lapic_output"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    assert!(
        b["lapic_output"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
    assert_ne!(a["gs_base_observed"], b["gs_base_observed"]);
    assert!(
        result["vcpu_register_state"]["a"]["registers"]
            .as_object()
            .unwrap()
            .len()
            >= 14
    );
    assert!(
        result["vcpu_register_state"]["b"]["registers"]
            .as_object()
            .unwrap()
            .len()
            >= 14
    );
    for clone in ["a", "b"] {
        for cpu in 0..result["guest_vcpus"].as_u64().unwrap() {
            for register in ["CR0", "CR2", "CR3", "CR4", "EFER"] {
                assert!(
                    result["vcpu_register_state"][clone]["control_registers"]
                        [format!("CPU#{cpu}:{register}")]
                    .is_number()
                );
            }
        }
    }
    assert!(
        !result["vcpu_register_state"]["differing_general_purpose_registers"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
#[ignore = "requires local KVM, two guest vCPUs, and x2APIC MSR access for each vCPU"]
fn clones_keep_guest_lapic_tpr_writes_private() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out =
        std::env::temp_dir().join(format!("densevm-lapic-tpr-{}-{stamp}", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args([
            "probe",
            "--skip-guest-oom",
            "--vcpus",
            "2",
            "--lapic-tpr-state",
            "--divergence-percent",
            "0",
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "probe failed; artifacts at {}",
        out.display()
    );
    let result: Value =
        serde_json::from_slice(&std::fs::read(out.join("result.json")).unwrap()).unwrap();
    assert_eq!(result["guest_vcpus"], 2);
    assert_eq!(result["vcpu_register_state_verified"], true);
    for clone in ["a", "b"] {
        for cpu in 0..2 {
            for register in ["CR0", "CR2", "CR3", "CR4", "EFER"] {
                assert!(
                    result["vcpu_register_state"][clone]["control_registers"]
                        [format!("CPU#{cpu}:{register}")]
                    .is_number()
                );
            }
        }
    }
    assert_eq!(
        result["vcpu_register_state"]["lapic_tpr_state"]["status"],
        "verified"
    );
    let tpr = &result["vcpu_register_state"]["lapic_tpr_state"];
    let per_vcpu = tpr["per_vcpu"].as_array().unwrap();
    assert_eq!(per_vcpu.len(), 2);
    for (index, state) in per_vcpu.iter().enumerate() {
        assert_eq!(state["cpu_index"], index);
        assert_eq!(state["status"], "verified");
        assert_eq!(
            state["observed"]["a_after_a_write"],
            state["a"]["target_tpr"]
        );
        assert_eq!(
            state["observed"]["b_after_a_write"],
            state["b"]["original_tpr"]
        );
        assert!(
            state["observed"]["a_after_b_write"] == state["a"]["target_tpr"]
                || state["observed"]["a_after_b_write"] == state["a"]["original_tpr"]
        );
        assert_ne!(
            state["observed"]["a_after_b_write"],
            state["b"]["target_tpr"]
        );
        assert_eq!(
            state["observed"]["b_after_b_write"],
            state["b"]["target_tpr"]
        );
        assert_eq!(state["observed"]["a_restored"], state["a"]["original_tpr"]);
        assert_eq!(state["observed"]["b_restored"], state["b"]["original_tpr"]);
    }
}

#[test]
#[ignore = "requires local KVM and QEMU; verifies QMP NMI delivery stays within one clone"]
fn qmp_nmi_delivery_is_observed_only_by_the_target_clone() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out = std::env::temp_dir().join(format!("densevm-nmi-{}-{stamp}", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args([
            "probe",
            "--skip-guest-oom",
            "--nmi-isolation",
            "--divergence-percent",
            "0",
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "probe failed; artifacts at {}",
        out.display()
    );
    let result: Value =
        serde_json::from_slice(&std::fs::read(out.join("result.json")).unwrap()).unwrap();
    assert_eq!(result["nmi_isolation_verified"], true);
    assert_eq!(result["nmi_isolation"]["a"]["delta"], 1);
    assert_eq!(result["nmi_isolation"]["b"]["delta"], 0);
}

#[test]
#[ignore = "requires local KVM and QEMU with a guest i8042 device"]
fn qmp_keyboard_interrupt_is_observed_only_by_the_target_clone() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out = std::env::temp_dir().join(format!("densevm-irq-{}-{stamp}", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args([
            "probe",
            "--skip-guest-oom",
            "--maskable-interrupt-isolation",
            "--vcpus",
            "2",
            "--divergence-percent",
            "0",
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "probe failed; artifacts at {}",
        out.display()
    );
    let result: Value =
        serde_json::from_slice(&std::fs::read(out.join("result.json")).unwrap()).unwrap();
    assert_eq!(result["maskable_interrupt_isolation_verified"], true);
    assert!(
        result["maskable_interrupt_isolation"]["a"]["running_send_delta"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(
        result["maskable_interrupt_isolation"]["b"]["running_send_delta"],
        0
    );
    assert_eq!(
        result["maskable_interrupt_isolation"]["paused_serial_input"]["guest_reply"],
        "PONG"
    );
    assert!(matches!(
        result["maskable_interrupt_isolation"]["paused_serial_input"]["pending_lapic_irr"]
            ["status"]
            .as_str(),
        Some("verified" | "unknown")
    ));
    assert!(
        result["maskable_interrupt_isolation"]["lapic_isr_in_service"]["a_before"].is_boolean()
            || result["maskable_interrupt_isolation"]["lapic_isr_in_service"]["a_before"].is_null()
    );
    assert!(
        result["maskable_interrupt_isolation"]["lapic_isr_in_service"]["b_after_paused_send"]
            .is_boolean()
            || result["maskable_interrupt_isolation"]["lapic_isr_in_service"]["b_after_paused_send"]
                .is_null()
    );
    assert_eq!(
        result["maskable_interrupt_isolation"]["lapic_per_vcpu"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(
        result["maskable_interrupt_isolation"]["lapic_per_vcpu"][1]["cpu_index"],
        1
    );
}

#[test]
#[ignore = "requires local KVM, two guest vCPUs, and guest MSR-device access"]
fn guest_tsc_aux_writes_are_private_for_every_vcpu() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out = std::env::temp_dir().join(format!("densevm-tsc-aux-{}-{stamp}", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args([
            "probe",
            "--skip-guest-oom",
            "--vcpus",
            "2",
            "--tsc-aux-state",
            "--divergence-percent",
            "0",
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "probe failed; artifacts at {}",
        out.display()
    );
    let result: Value =
        serde_json::from_slice(&std::fs::read(out.join("result.json")).unwrap()).unwrap();
    assert_eq!(result["tsc_aux_state_verified"], true);
    let per_vcpu = result["tsc_aux_state"]["per_vcpu"].as_array().unwrap();
    assert_eq!(per_vcpu.len(), 2);
    for (cpu_index, sample) in per_vcpu.iter().enumerate() {
        assert_eq!(sample["cpu_index"], cpu_index as u64);
        assert_eq!(sample["status"], "verified");
        assert_ne!(sample["a"]["target"], sample["b"]["target"]);
        assert_eq!(sample["a"]["original"], sample["a"]["restored"]);
        assert_eq!(sample["b"]["original"], sample["b"]["restored"]);
    }
}

#[test]
#[ignore = "requires local KVM and QEMU; compares running and QMP-paused RTC alarm delivery"]
fn probe_records_guest_rtc_alarm_delivery_with_virtual_clock() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out =
        std::env::temp_dir().join(format!("densevm-rtc-alarm-{}-{stamp}", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args([
            "probe",
            "--skip-guest-oom",
            "--rtc-alarm",
            "--rtc-clock",
            "vm",
            "--divergence-percent",
            "0",
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    let result: Value =
        serde_json::from_slice(&std::fs::read(out.join("result.json")).unwrap()).unwrap();
    assert_eq!(result["rtc_alarm"]["rtc_alarm_flag"], "RTC_AF (0x20)");
    assert_eq!(result["rtc_alarm"]["qemu_rtc_clock"], "vm");
    for command in [
        &result["template"]["qemu_command"],
        &result["clones"]["a"]["qemu_command"],
        &result["clones"]["b"]["qemu_command"],
    ] {
        let command = command.as_array().unwrap();
        let rtc = command.iter().position(|value| value == "-rtc").unwrap();
        assert_eq!(command[rtc + 1], "clock=vm");
    }
    for clone in ["a", "b"] {
        assert!(
            result["rtc_alarm"]["control_running"][clone]["response"]
                .as_str()
                .is_some()
        );
        assert!(
            result["rtc_alarm"]["paused"][clone]["response"]
                .as_str()
                .is_some()
        );
        assert_eq!(
            result["rtc_alarm"]["control_running"][clone]["alarm_flag_observed"],
            true
        );
        assert_eq!(
            result["rtc_alarm"]["paused"][clone]["alarm_flag_observed"],
            true
        );
    }
    assert!(status.success());
    assert_eq!(result["rtc_alarm_verified"], true);
}

#[test]
#[ignore = "requires local KVM and three-clone memory budget"]
fn guest_kernel_crash_does_not_kill_sibling_clones() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out = std::env::temp_dir().join(format!("densevm-crash-{}-{stamp}", std::process::id()));
    let status = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args([
            "probe",
            "--count",
            "3",
            "--divergence-percent",
            "0",
            "--out",
            out.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(
        status.success(),
        "probe failed; artifacts at {}",
        out.display()
    );
    let result: Value =
        serde_json::from_slice(&std::fs::read(out.join("result.json")).unwrap()).unwrap();
    assert_eq!(result["guest_crash"]["crash_observed"], true);
    assert_eq!(result["guest_crash"]["crashed_clone_qemu_alive"], true);
    assert_eq!(result["guest_crash"]["other_clones_survived"], true);
    assert_eq!(result["guest_crash"]["isolation_verified"], true);
}

#[test]
#[ignore = "requires local KVM and QEMU; sends SIGTERM only to its own supervisor"]
fn interruption_reaps_owned_qemu_processes() {
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let out =
        std::env::temp_dir().join(format!("densevm-interrupt-{}-{stamp}", std::process::id()));
    let mut child = Command::new(env!("CARGO_BIN_EXE_densevm"))
        .args(["probe", "--out", out.to_str().unwrap()])
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while !out.join("baseline-000.qmp.sock").exists() {
        assert!(
            child.try_wait().unwrap().is_none(),
            "probe exited before child was launched"
        );
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("QEMU did not start");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(
        Command::new("kill")
            .args(["-TERM", &child.id().to_string()])
            .status()
            .unwrap()
            .success()
    );
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(!status.success());
            break;
        }
        if std::time::Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("interrupted probe failed to exit");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        if let Ok(bytes) = std::fs::read(entry.path().join("cmdline")) {
            let command = String::from_utf8_lossy(&bytes);
            let program = command.split('\0').next().unwrap_or("");
            assert!(
                !(program.ends_with("qemu-system-x86_64")
                    && command.contains(out.to_str().unwrap())),
                "leaked QEMU: {command}"
            );
        }
    }
}
