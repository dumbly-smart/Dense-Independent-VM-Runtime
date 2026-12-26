# DenseVM project summary

Status date: 2026-12-26. This is a research prototype. Every result below is
from one Linux host (kernel 6.18.68-1-lts) with QEMU 11.1.4, synthetic
Alpine-based guests, and bounded workloads.

## What it is

DenseVM is a Rust CLI that freezes one booted Linux guest and restores
independent QEMU/KVM clones. Clones share unchanged RAM through a file-backed
copy-on-write template, and each clone gets a private disk through a qcow2
overlay over an immutable base.

## What was built

- QMP migration restore from a frozen template.
- Identity gating: a restored clone stays network-disconnected until it
  receives fresh entropy and machine identity, then a unique-MAC virtio NIC is
  attached and verified.
- Persistent clone lifecycle: start, stop, reconcile, and delete.
- Template generations with an explicit leaf-only collector
  (`template gc --apply`) and a recovery command for interrupted deletion
  (`gc-recover --apply`). `gc-plan` only reports.
- Measurement tooling: QEMU-process PSS, cgroup v2 accounting, host KSM
  counters, and opt-in live KVM tests.

## Measured results

- **32 guests at 128 MiB, KSM off:** median aggregate QEMU-process PSS was
  5,252,225.5 KiB for ordinary guests and 1,161,081.5 KiB for clones before
  divergence. Two sequential repeats; excludes KVM and kernel memory. Source:
  [density repeat](../results/2026-12-26/density-repeat-recovered/README.md).
- **16 guests, cgroup v2 scopes:** median `memory.current` was 2,734,350,336
  bytes at ordinary-VM readiness and 762,462,208 bytes at clone readiness. Two
  repeats; scoped to one host, not whole-host accounting. Source:
  [16-clone cgroup repeat](../results/2026-12-26/cgroup-density-16/README.md).
- **KSM, eight-clone cgroup sweep:** 36 matched pairs across six divergence
  points. The median control-minus-KSM charged anonymous memory was positive
  at all six points, with no monotonic trend in the medians. Net host-wide
  memory savings are not established. Source:
  [six-point report](../results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6/README.md).

## Verification

- 2026-12-26, commit f77827e baseline: `cargo fmt --all -- --check` and
  `cargo clippy --all-targets -- -D warnings` exited 0. `cargo test` passed
  191 tests with 12 ignored (opt-in live and host-dependent tests).
- The eight Python experiment suites ran 94 unittest tests, all passing. The
  KSM control helper tests and ShellCheck over the shell scripts passed.
- Live KVM suite, 2026-12-26: 11 of 11 tests passed on QEMU 11.1.4 /
  Linux 6.18.68-1-lts; see
  [final live suite](../results/2026-12-26/final-live-suite/README.md).

## Limits

Not established by this project:

- whole-host memory cost, including every KVM and kernel allocation;
- a general KSM benefit outside the tested native-host configuration;
- other MSRs, APIC behavior, queued interrupts, and exact interrupt timing;
- distributions other than the tested Alpine profile;
- maximum density: the largest measured count is 32 clones at 128 MiB, and
  the probe and report tooling cap counts at 32;
- power-loss durability of template and clone state;
- sharing of TCG code between processes (deferred).

Read [reports.md](../reports.md) for the full evidence index and
[progress.md](progress.md) for the current status.
