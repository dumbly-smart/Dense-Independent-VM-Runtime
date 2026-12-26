# Current-host opt-in KVM suite

On 2026-12-26, all 11 ignored live integration tests in `tests/probe.rs` were
run individually and then as a serial suite on QEMU 11.1.4 / Linux
6.18.68-1-lts with `/dev/kvm`; all passed. The validated
[`serial runner results`](../live-suite-runner/README.md) preserve per-test
JSON and logs while cleaning each passing test's large temporary guest files.

The runner command is:

```sh
experiments/live-kvm/run-suite.sh \
  --out /tmp/densevm-live-suite-results \
  --tmp-root /home/xtrmn8
```

| Live test | Saved evidence |
| --- | --- |
| `two_clones_resume_and_isolate_ram_and_disk` | [`shared RAM, disk, identity, OOM`](../live-kvm-current/README.md) |
| `clones_report_independent_vcpu_register_snapshots` | [`two-vCPU snapshots`](../vcpu-registers-current/README.md) |
| `clones_keep_guest_lapic_tpr_writes_private` | [`per-vCPU TPR writes`](../lapic-tpr-current/README.md) |
| `guest_tsc_aux_writes_are_private_for_every_vcpu` | [`IA32_TSC_AUX writes`](../tsc-aux-current/README.md) |
| `qmp_nmi_delivery_is_observed_only_by_the_target_clone` | [`NMI delivery`](../nmi-current/README.md) |
| `qmp_keyboard_interrupt_is_observed_only_by_the_target_clone` | [`keyboard interrupt delivery`](../keyboard-irq-current/README.md) |
| `running_sibling_timerfd_continues_when_other_vm_is_paused` | [`running sibling timers`](../sibling-timer-current/README.md) |
| `parked_clones_report_guest_timerfd_samples` | [`paused guest clocks`](../parked-timer-current/README.md) |
| `probe_records_guest_rtc_alarm_delivery_with_virtual_clock` | [`RTC alarm with clock=vm`](../rtc-alarm-current/README.md) |
| `guest_kernel_crash_does_not_kill_sibling_clones` | [`guest crash isolation`](../guest-crash-current/README.md) |
| `interruption_reaps_owned_qemu_processes` | [`interrupted probe cleanup`](../process-interrupt-current/README.md) |

This suite is a set of bounded experiments, not an exhaustive proof of all
QEMU devices or Linux VM semantics. Every evidence page describes what its
test does not cover. In particular, other MSRs and APIC registers, queued
maskable interrupts, other RTC clock modes, broad distro identity behavior,
host-crash recovery, whole-host memory accounting, and statistical
performance behavior remain unproven.
