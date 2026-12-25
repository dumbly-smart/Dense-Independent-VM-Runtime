# DenseVM

DenseVM is a systems research prototype for QEMU/KVM VM templating. Its first
experiment freezes one Linux guest, resumes two independent QEMU processes
from that state, maps the same RAM file privately, and uses distinct qcow2
disk overlays. It measures isolation and host memory with QMP, `/proc/smaps`,
and `fincore`.

The default guest is a small static Rust `/init` running the host's Linux
kernel. A supported [Alpine ext4 guest](examples/alpine/README.md) also boots
normal distribution userspace and a serial login prompt. See [design](docs/design.md),
[measured findings](docs/first-probe.md), and
[semantic differences](docs/semantic-differences.md).

New to the project? Start with the from-scratch [explanation](explanation.md),
then read the [architecture](architecture.md) and [current progress](progress.md).
Use [reports.md](reports.md) to find raw experiment evidence and
[agents.md](agents.md) for contribution workflow.

## Reproduce the two-clone experiment

On the inspected Arch Linux host (QEMU 11.1.2, kernel 7.2.11), install or make
available `qemu-system-x86_64`, `qemu-img`, `rustc`, `cargo`, `cpio`,
`modinfo`, `fincore`, and `sha256sum`. The host kernel and its matching
`virtio_net`, `net_failover`, and `failover` modules must be present, as must
`/dev/kvm` and at least one matching Linux x86 kernel image. The probe uses 256 MiB guest RAM,
roughly 160 MiB of allocated template RAM file storage, and a 64 MiB virtual
disk. KSM stays in its existing state; the reference run had it disabled.
The synthetic probe embeds modules from the running host kernel. Before it
creates output or launches QEMU, it checks module vermagic and the Linux x86
boot-protocol release in candidate images. It tries
`/usr/lib/modules/<release>/vmlinuz`, `/boot/vmlinuz-<release>`, then
`/boot/vmlinuz-linux`. To select another matching image, pass `--kernel PATH`;
the explicit path is validated as the only candidate. The chosen image
description and SHA-256 are written to `result.json`.

```sh
cargo test
cargo run -- doctor
cargo run -- stats /tmp/densevm-my-run/result.json
cargo test --test probe -- --ignored --nocapture
# Or run outside the test harness, specifying a NEW directory:
cargo run -- probe --out /tmp/densevm-my-run
# Limit the intentional RAM divergence used by the isolation probe:
cargo run -- probe --out /tmp/densevm-my-8m-run --divergence-mib 8
# Measure explicit QMP stop/resume of idle clones:
cargo run -- probe --out /tmp/densevm-park-run --park-idle
# Verify that a running sibling keeps responding and ticking while its peer is paused:
cargo run -- probe --out /tmp/densevm-sibling-timer --skip-guest-oom --sibling-timer-isolation --kernel /path/to/matching-vmlinuz
# Compare the same probe with KSM temporarily enabled; prior KSM settings are restored:
cargo run -- probe --out /tmp/densevm-my-ksm-run --ksm
# Run a paired COW-only vs KSM experiment with preflight and summary:
experiments/ksm/run.sh --out /tmp/densevm-ksm-pair --count 2
# Run a conventional baseline at a requested count:
cargo run -- benchmark baseline --count 8 --out /tmp/densevm-baseline-8
# Run the conventional baseline under QEMU TCG rather than KVM:
cargo run -- benchmark baseline --count 2 --accel tcg --out /tmp/densevm-tcg-2
# Count TCG translation events (trace output perturbs timings; limit two VMs):
cargo run -- benchmark baseline --count 1 --accel tcg --trace-translations --out /tmp/densevm-tcg-traced-1
# Inspect saved disk and aggregate/page-estimated live RAM metadata:
cargo run -- inspect /tmp/densevm-my-run/clone-a.qcow2 disk
cargo run -- inspect clone vm01 disk --state-dir /var/lib/densevm
cargo run -- memory-map QEMU_PID /tmp/densevm-my-run/memory.img
cargo run -- memory-map clone vm01 --state-dir /var/lib/densevm
cargo run -- ksm status
# Inspect lineage metadata without hashing large RAM files:
cargo run -- template tree /path/to/templates
# Verify every generation and its manifest-referenced parent/child artifacts:
cargo run -- validate template-tree /path/to/templates
# Print a conservative, non-destructive template garbage-collection plan:
cargo run -- template gc-plan /path/to/templates --state-dir /var/lib/densevm --keep sha256:GENERATION_ID
# Remove one unreferenced leaf only after reviewing the plan above:
cargo run -- template gc /path/to/templates --state-dir /var/lib/densevm --generation sha256:LEAF_ID --keep sha256:GENERATION_ID --apply
# Finish a previously journaled deletion after an interrupted process:
cargo run -- template gc-recover /path/to/templates --state-dir /var/lib/densevm --apply
```

The command prints the path to `result.json`. It leaves the RAM, migration,
disk, and QEMU log artifacts in that new directory for inspection. QEMU
processes are stopped when the experiment exits, including on error. The
output directory is never reused or deleted automatically.

The probe first boots the requested number of ordinary QEMU/KVM guests from
equivalent independent qcow2 images and measures them after each reports ready.
It then boots the template, freezes it with QMP, migrates nonshared state to
`machine-state`, and starts the same number of clones. Clone NICs are
hotplugged after guest entropy and identity setup, so migrated device state
cannot restore the template MAC or transmit under the template identity. The guest commands verify RAM and
disk isolation, guest-visible MACs, and continued operation of B after A's
QEMU process is killed. Results include whole-process RSS/PSS/private/shared
metrics, the exact RAM-file mapping, disk allocation, and template file cache
residency.

This prototype currently targets mechanisms verified on QEMU 11.1.2.
`x-ignore-shared` is experimental. Do not treat this probe as evidence that
arbitrary distributions, devices, or QEMU versions can be cloned safely.

Persistent `densevm clone start` uses the same identity ordering. Its template
must be frozen without a NIC device and include one hotpluggable PCIe root port
plus a restricted QEMU user-network backend. DenseVM rejects templates with a
migrated NIC rather than risk restoring its MAC; after migration, it prepares
guest identity, adds a new virtio NIC through QMP, and checks its guest-visible
MAC. See [`docs/clone-network-identity.md`](docs/clone-network-identity.md).

The 15-item acceptance record is in [docs/milestone1.md](docs/milestone1.md).

The baseline command supports counts from 1 through 32 and writes
`baseline.json`. The template restore probe supports 2 through 32 clones;
the first two receive detailed RAM, disk, reboot, and process-kill isolation
checks. With at least three clones, the first additional clone also receives a
guest-kernel crash-isolation check; all additional clones contribute identity,
memory-map, and liveness checks.
The probe defaults to one vCPU per guest; `--vcpus 1..4` applies the selected
count to baseline guests, the template, and all restored clones. Two-vCPU
restore samples are saved under `results/vcpu-multi2/` and
`results/vcpu-multi2-run2/`. QMP register snapshots in those samples cover
CPU#0 only. The optional register probe now requests all CPU blocks with
`info registers -a`; structured output includes per-vCPU GPRs and CR0/CR2/CR3/
CR4/EFER. A two-vCPU post-change KVM probe captured both CPU indexes on
2026-10-30. These control-register values are snapshots, not write-isolation
tests.
The two-clone KVM RAM/disk isolation probe also succeeded; see
[`results/kvm-recovery-2026-10-30/`](results/kvm-recovery-2026-10-30/).
`--divergence-mib` controls how much of A's 32 MiB test region is dirtied;
`--divergence-percent` supports exact page-count sweeps from 0% to 100%.
The `memory-map` command reports `/proc/smaps` sharing/private totals, an
optional kernel KSM count, `/proc/PID/ksm_stat` process status when available,
and page-count estimates for the matching RAM mapping; see
[`docs/memory-map.md`](docs/memory-map.md) for their limits.

## Current research status

| Status | Evidence |
| --- | --- |
| Demonstrated | Separate QEMU/KVM guests resume from one frozen state, share unchanged RAM pages, COW private RAM writes, and use private qcow2 overlays. Live 2/4/8/16 synthetic-clone scale measurements and a six-point 8-clone divergence sweep are saved under `results/`. |
| Current-host sample | A fresh four-clone QEMU 11.1.4 / Linux 6.18.68-1-lts probe measured 816,472 KiB baseline process PSS versus 181,847 KiB clone PSS before and 214,779 KiB after 32 MiB test-region divergence. KSM was off; guest OOM was skipped; process PSS excludes kernel/KVM allocations. See the [`four-clone result`](results/2026-12-24/current-host-four-clone-README.md). |
| Isolation tested | Guest RAM and disk writes, unique MAC/machine-id/hostname/vmgenid, guest OOM, guest kernel panic, guest reboot, QEMU process termination, and a six-guest Alpine range. A four-clone Alpine run starts a process in one guest and verifies zero matching processes in all three siblings. |
| Partial | The opt-in Alpine profile verifies unique OpenSSH host-key fingerprints, DHCP option 61 identity, and the tested kernel's VMGenID reaction. The 2026-10-30 KVM probe captures GPRs and CR0/CR2/CR3/CR4/EFER for CPU indexes 0 and 1 and matches guest-specific user GS bases on a userspace CPU. Control-register values are snapshots; independent writes remain untested. Several guest-write runs changed A's TPR while B stayed at its own value, then changed B's TPR while A stayed independent; both original values were restored. The latest two-vCPU run verified the sequence separately on CPU 0 and CPU 1. This demonstrates TPR subpriority isolation only. Other APIC registers, pending interrupts, and other MSRs remain unverified. Two parked-guest samples record wall clock, uptime, timerfd expirations, aggregate local-timer interrupts, and RTC epoch but cannot locate timer events within the pause. In repeated RTC-alarm probes, running controls fired, while alarms set before a seven-second QMP pause missed in the host and monotonic RTC clock modes. A controlled two-run-per-mode comparison on QEMU 11.1.2 / Linux 7.2.11 found that both `clock=vm` alarms fired after resume in both runs, while both host and `rt` alarms missed in both runs. Timeout diagnostics for host/rt show the alarm enabled (`alarm_IRQ: yes`) but no event pending (`alrm_pending: no`) after RTC time passed the alarm. Details and raw records are in [`docs/rtc-clock-experiment.md`](docs/rtc-clock-experiment.md). Cgroup-v2 samples include charged kernel/KVM memory, but they do not cover every host allocation. Other distributions' identity behavior remains unverified. QMP parking nearly stops guest clock progress. |
| Native KSM measured | Host-off/on and host-pre-enabled pairs, repeated runs, and repeated eight-clone comparisons completed. A 12-pair balanced-order run measured median 8,320.5 KiB lower clone RAM-mapping PSS; control-minus-KSM cgroup `anon` growth was positive in all pairs (median 25,724,928 bytes). In the six-point cgroup divergence sweep, six balanced-order pairs completed at every level from 0% through 100%. Median cgroup `anon` differences were positive but not monotonic with divergence; the 100% median was 23,552,000 bytes (range 6,950,912–36,212,736). KSM was restored to `run=0`. Complete whole-host savings remain unproven. See the [12-pair cgroup run](results/2026-12-25/native-ksm/eight-clone-cgroup-balanced-order-12/README.md), [divergence analysis](results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6/README.md), and [50/100 retry raw results](results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-50-100-6x6/README.md). |
| Experimental | Repeated migration proofs materialize v2/v3/v4 child RAM/disk templates; v4 stores relative lineage and qcow2 backing references. A moved three-generation synthetic tree passed Python/Rust validation, qcow2 chain inspection, and a fresh QEMU restore/COW run. `densevm validate template-tree ROOT` hashes every discovered generation's referenced artifacts and reports duplicate IDs. `densevm template gc-plan` reports verified candidates without deleting them; explicit `template gc ... --apply` removes only manifest-listed files from one unreferenced leaf and preserves other entries. A synced journal and `template gc-recover ... --apply` roll forward process-interrupted deletion. DenseVM publication and clone-start paths coordinate through advisory locks. External QEMU references, power-loss durability, partial moves, and legacy v1-v3 relocation remain open. See [`docs/template-tree.md`](docs/template-tree.md). |
| Deferred | Automatic policy-driven or background template collection and TCG translated-code sharing. Explicit leaf collection is implemented; KVM guests still execute their own instructions. |

The paired KSM harness and its output format are documented in
[`docs/ksm-experiment.md`](docs/ksm-experiment.md). Native host runs, repeated
pairs, and the divergence sweeps are complete for the tested configuration;
the results do not establish general net whole-host savings. Two cgroup-scoped
KSM runs were inconclusive: the corrected separate-arm run still had a
217 MB file-cache charge difference at clone snapshots.
See [`docs/cgroup-memory-accounting.md`](docs/cgroup-memory-accounting.md).
The nested pilot and sweep are separately documented under
[`results/2026-12-24/nested-ksm/`](results/2026-12-24/nested-ksm/); they do not
close the native-host measurement.

The optional cgroup-v2 memory accounting wrapper and its measured limits are
documented in [`docs/cgroup-memory-accounting.md`](docs/cgroup-memory-accounting.md).

The current read-only capability snapshot is [`results/2026-10-24/host-capabilities.json`](results/2026-10-24/host-capabilities.json). The test suite runs with `cargo test --all-targets`; opt-in KVM integration tests can be run with `cargo test --test probe -- --ignored --nocapture` on a host with adequate memory and QEMU/KVM.
