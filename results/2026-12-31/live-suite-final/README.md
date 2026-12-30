# Live KVM regression suite on the final code (2026-12-31)

## Command

    experiments/live-kvm/run-suite.sh --out results/2026-12-31/live-suite-final --tmp-root "$HOME/densevm-tmp"

Preceded by live preflight: `pgrep -x qemu-system-x86` printed nothing;
`/sys/kernel/mm/ksm/run` was 0; `MemAvailable` was 6,364,496 kB;
`cargo build --locked` finished without error.

## Commit

- Source under test: 37d084d (`results: verify Debian 13 DHCP and offered SSH host keys`), the HEAD at the start of the run.
- HEAD moved to 4d3c725 (`docs: record booted Debian 13 identity results`) at 00:03:18 local time during the run. That commit changes only `docs/debian-guest.md`, so no Rust source changed between 37d084d and the run.

## Exit code

- `run-suite.sh`: 0 (raw value in `run-suite.exit`; runner stdout and stderr in `run-suite.stdout` and `run-suite.stderr`).

## Host

- `uname -r`: 6.18.68-1-lts
- QEMU: 11.1.4 (`qemu-system-x86_64 --version`, the only version on PATH)

## Result

- `summary.json` status: passed; completed_tests: 11; 11 of 11 tests passed.
- Tests, in runner order: two_clones_resume_and_isolate_ram_and_disk, clones_report_independent_vcpu_register_snapshots, clones_keep_guest_lapic_tpr_writes_private, guest_tsc_aux_writes_are_private_for_every_vcpu, qmp_nmi_delivery_is_observed_only_by_the_target_clone, qmp_keyboard_interrupt_is_observed_only_by_the_target_clone, running_sibling_timerfd_continues_when_other_vm_is_paused, parked_clones_report_guest_timerfd_samples, probe_records_guest_rtc_alarm_delivery_with_virtual_clock, guest_kernel_crash_does_not_kill_sibling_clones, interruption_reaps_owned_qemu_processes.
- After the run: `pgrep -x qemu-system-x86` printed nothing; `/sys/kernel/mm/ksm/run` was 0.
- Per-test `.log` files are the raw `cargo test --nocapture` output. Per-test `.json` files are the copied `result.json` for each test that reports one; `interruption_reaps_owned_qemu_processes` reports none, as the runner expects.

## Image hashes

Not applicable. The live tests build their own 64 MiB `base.qcow2` and clone images under the temporary root. They do not use the Alpine or Debian guest images, so no `disk_sha256` or `agent_sha256` is recorded here.

## Limits

- This is one run on one host, with the desktop's other processes running. It is a regression result for the 11 ignored live tests, not a general claim about the runtime.
- The suite does not exercise the new `ssh-offered-read` agent command or the `--ssh-offered-keys` probe flag from T4 and T5a. Their evidence is in `results/2026-12-31/debian13-identity-profile/` (commit 37d084d), not here.
- The suite does not use the Debian 13 image, so this run says nothing about Debian identity behaviour.
- Tests run serially with real deadlines, as the repository's runner requires; a timeout would have shown as a failure, and none occurred.
