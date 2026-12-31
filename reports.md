# DenseVM reports and evidence index

This page is an index to saved experiments, not a replacement for their raw
JSON and logs. Claims below are bounded by the guest, QEMU, kernel, and sample
count recorded by each experiment. The detailed dated history is
[`docs/progress.md`](docs/progress.md); semantic scope is in
[`docs/semantic-differences.md`](docs/semantic-differences.md).

## How to read a result

- **Configured RAM** is what the guest sees. It is not host physical use.
- **RSS** counts every resident page in a process, including pages shared with
  another process. Summing RSS double-counts shared pages.
- **PSS** divides shared resident pages among mappings. Summed QEMU PSS is a
  useful user-space comparison, but it is not a complete host-memory total.
- **Template cache** is resident data from the backing RAM file. A cache upper
  bound plus process PSS is conservative and may double-count some pages.
- **Cgroup `memory.current`** includes memory charged to that cgroup, such as
  some kernel and file-cache pages. It can omit allocations and is sensitive
  to cache/reclaim behavior.
- **Private dirty pages** in the clone's exact template-RAM mapping are direct
  evidence of COW divergence. They are not all private memory in the process.
- **Virtual disk size** is the guest-visible capacity. Allocated bytes are
  the host storage consumed by a qcow2 file; base plus overlays and chain
  relationships must be reported separately.
- **Translation-block count** is not a count of unique TBs. Repeated guest PC
  values are only a PC-reuse indicator.
- **Translation duration** in the QEMU patch is monotonic elapsed wall time
  around successful `setjmp_gen_code` calls. It is not thread CPU time and can
  include host scheduling delay.

## Close-out evidence (2026-12-30 to 2027-01-01)

| Evidence | What it covers | Main limit |
| --- | --- | --- |
| [`results/2026-12-30/debian13-exit-code-repeat/`](results/2026-12-30/debian13-exit-code-repeat/README.md) | Six Debian 13 `debian-2` probes (three with `--dhcp-identity`, three controls) with exit codes recorded; all exited 0. Flag runs VERIFIED, controls UNKNOWN. Commit `6fc76ad`; README commit note corrected in `3099c4a`. | Image predates the offered-key check; 256 MiB, 1 vCPU, two clones; the DHCP check exercises only the agent's own dhcpcd run. |
| [`results/2026-12-30/debian13-identity-profile/`](results/2026-12-30/debian13-identity-profile/README.md) | Three probes of the `debian-3` image with DHCP identity and offered SSH host keys. All exited 0; both checks VERIFIED; six distinct offered fingerprints per run. | Restricted user networking; `ssh-keyscan` over guest loopback only; the metadata field `boot_tested` still reads false. |
| [`results/2026-12-26/publisher-write-drop/`](results/2026-12-26/publisher-write-drop/README.md) | Publisher crash simulation on ext4 under dm-flakey: 20 of 20 normal trials had zero violations; 20 of 20 no-fsync control trials lost data. Checker unit tests: [`experiments/durability/test_write_drop_trials.py`](experiments/durability/test_write_drop_trials.py) (commit `757a89a`). | Block-layer drop-writes simulation, not real power loss; publisher only. Its README's "no unit tests" statement is superseded by `757a89a`. |
| [`results/2026-12-31/live-suite-final/`](results/2026-12-31/live-suite-final/README.md) | The 11 ignored live KVM tests rerun on the final code (source `37d084d`): 11 of 11 passed, no QEMU left, KSM `run` 0. | One host; does not exercise `ssh-offered-read` or the Debian images. Its README gives the Debian identity path as `results/2026-12-31/...`; the correct path is `results/2026-12-30/debian13-identity-profile/`. |
| [`.github/workflows/tests.yml`](.github/workflows/tests.yml) (commits `8529c7c`, `cff9f95`) | CI runs the host-memory and durability Python suites, ShellCheck on `examples/debian` and `dhcp-eth0`, and the Debian builder test. | Records the workflow only; this index does not record a GitHub run. |
| [`results/2027-01-01/host-memory-swap-repeat-1/`](results/2027-01-01/host-memory-swap-repeat-1/README.md) | Swap-aware sampler repeat: 12/12 probes, 8 and 16 clones, 24 measured VM windows, 186,302 kB idle-derived detection limit; no clone-window delta exceeded it. | Swap-backed run on one changing desktop host; four baseline deltas exceeded the limit. Not directly comparable to RAM-only runs and not a causal or complete whole-host memory estimate. |

## Main experiment families

| Evidence | What it covers | Main limit |
| --- | --- | --- |
| [`results/probe-2026-09-22-qemu-11.1.1.json`](results/probe-2026-09-22-qemu-11.1.1.json) | Initial QEMU 11.1.1 synthetic two-clone RAM/disk COW proof. | Historical host/QEMU; process PSS and tiny guest do not represent full host cost. |
| [`results/2026-10-24/`](results/2026-10-24/) | Host capabilities, identity, timers, disk I/O, network, OOM, crash, register/APIC, cgroup, and multi-guest range experiments. | Mostly synthetic guest; individual probes have bounded scope and small sample counts. |
| [`results/2026-12-26/live-kvm-current/`](results/2026-12-26/live-kvm-current/) | Current-source two-clone KVM rerun on QEMU 11.1.4 / Linux 6.18.68: RAM and disk isolation, OOM isolation, unique clone identity, backing verification, clone resume latency, and PSS/COW mapping measurements. | One 256 MiB synthetic-guest run; no cgroup accounting, SSH identity, or DHCP identity evidence. |
| [`results/2026-12-26/vcpu-registers-current/`](results/2026-12-26/vcpu-registers-current/) | Current-source QMP snapshots for two vCPUs in each of two restored clones, including GPRs and CR0/CR2/CR3/CR4/EFER. | One running-workload snapshot; no all-register mutation or pending-interrupt proof. |
| [`results/2026-12-26/lapic-tpr-current/`](results/2026-12-26/lapic-tpr-current/) | Current-source x2APIC TPR write isolation on CPU 0 and CPU 1 in both clones; values restored after observation. | TPR only; other APIC registers and pending interrupts remain unverified. |
| [`results/2026-12-26/nmi-current/`](results/2026-12-26/nmi-current/) | Current-source QMP NMI injection increments only the target clone's guest counter. | One synthetic-guest trial; queued maskable interrupts and exact timing remain unverified. |
| [`results/2026-12-26/keyboard-irq-current/`](results/2026-12-26/keyboard-irq-current/) | QEMU 11.1.4 QMP keyboard send advanced only target A's i8042 count (9→10); paused send produced no observed LAPIC IRR/ISR entry or later guest count change. | One synthetic guest; the event's fate and other device/queued-interrupt paths remain unknown. |
| [`results/2026-12-26/tsc-aux-current/`](results/2026-12-26/tsc-aux-current/) | Current-source IA32_TSC_AUX write isolation on both vCPUs in two clones; originals restored. | One MSR only; other MSRs and APIC/pending-interrupt state remain unverified. |
| [`results/2026-12-26/sibling-timer-current/`](results/2026-12-26/sibling-timer-current/) | Six current-source trials: a running sibling kept answering and accumulating 10 ms timerfd expirations while the other clone was paused. | One synthetic guest and host; exact APIC timing and other timer types remain unverified. |
| [`results/2026-12-26/parked-timer-current/`](results/2026-12-26/parked-timer-current/) | Current-source paused-clone timerfd, uptime, realtime, RTC, and local timer-counter samples around pause/resume. | One synthetic-guest sample; QMP boundaries and guest-time differences prevent exact interrupt timing claims. |
| [`results/2026-12-26/guest-crash-current/`](results/2026-12-26/guest-crash-current/) | Current-source three-clone run: one guest kernel crash was observed within that VM while its QEMU process and siblings survived. | One synthetic-guest trial; this does not cover all host or device failure modes. |
| [`results/2026-12-26/rtc-alarm-current/`](results/2026-12-26/rtc-alarm-current/) | Current-source QEMU `clock=vm` RTC alarms delivered in running guests and after a seven-second pause/resume. | One synthetic-guest sample; this does not establish exact timing or other clock modes. |
| [`results/2026-12-26/process-interrupt-current/`](results/2026-12-26/process-interrupt-current/) | Current-source SIGTERM interruption test reaped its owned QEMU children and left no matching process. | Exercises the supervised SIGTERM path only; SIGKILL and host-crash recovery differ. |
| [`results/2026-12-26/current-kvm-suite/`](results/2026-12-26/current-kvm-suite/) | Index of all 11 opt-in live KVM integration tests individually passing on the current QEMU/kernel host. | Bounded one-host experiments, not exhaustive VM-semantics or performance proof. |
| [`results/2026-12-26/live-suite-runner/`](results/2026-12-26/live-suite-runner/) | End-to-end validation of the serial runner: 11/11 live KVM tests passed, each JSON/log retained, and per-test VM scratch data cleaned. | One current-host run; results do not generalize beyond each probe's stated scope. |
| [`results/2026-12-26/final-live-suite/`](results/2026-12-26/final-live-suite/) | Rerun of the 11 live KVM tests on the current build (QEMU 11.1.4, Linux 6.18.68-1-lts): 11/11 passed, KSM run 0, checksums recorded. | One host, synthetic guest; bounded checks, not exhaustive VM semantics. |
| [`results/2026-12-26/eight-clone-current/`](results/2026-12-26/eight-clone-current/) | Current QEMU 11.1.4 eight-clone COW samples at 0/5/10/25/50/100% of the 32 MiB test region, including two-repeat medians/ranges and CSV/SVG PSS/private-dirty plots. | Twelve repeated synthetic runs plus six initial single samples; two-point ranges are not confidence intervals, and process memory excludes full KVM/kernel costs. Not a general density claim. |
| [`results/2026-12-26/density-repeat-recovered/`](results/2026-12-26/density-repeat-recovered/README.md) | Two current-host baseline-versus-template-clone repeats at 2/4/8/16/32 guests with 128 MiB per guest; median process-PSS ratio rose from 3.07× to 4.52×. | QEMU-process PSS only, one host, n=2; clone resume excludes template preparation, and disk overlay usage includes the probe's deliberate 64 MiB isolation write. Not whole-host or storage-savings evidence. |
| [`results/2026-12-26/cgroup-density-16/`](results/2026-12-26/cgroup-density-16/README.md) | Two fresh-scope cgroup-v2 samples for a 16-VM 128 MiB baseline and clone comparison, with `memory.current`, PSS, page tables, kernel stack, slab classes, per-CPU, vmalloc, socket and event fields. | Cgroup-scoped one-host measurements; sequential cache-charge conditions differ, fields overlap, `memory.peak` is cgroup-lifetime cumulative, and this is not complete host-memory accounting. |
| [`results/2026-12-26/cgroup-density-32/`](results/2026-12-26/cgroup-density-32/README.md) | One fresh-scope cgroup-v2 baseline-versus-clone sample at 32 guests with 128 MiB each; cgroup `memory.current` was 5.45 GB at baseline readiness and 1.38 GB at clone readiness. | One sample, no cgroup limit, and only 864 MiB above the safe preflight at start; scoped charges do not establish host capacity. |
| [`results/2026-12-26/cgroup-density-32-repeat/`](results/2026-12-26/cgroup-density-32-repeat/README.md) | Second 32-guest cgroup sample. Clone readiness `memory.current` was 1.36–1.38 GB against 5.45 GB for ordinary baseline VMs in both runs. | Two sequential runs, one host, cgroup-scoped only; not whole-host memory or maximum density. |
| [`results/2026-12-26/disk-cow-controlled/`](results/2026-12-26/disk-cow-controlled/README.md) | Current QEMU 11.1.4 qemu-io tests of contiguous writes and sparse 4 KiB writes across qcow2 clusters. Sparse full cluster coverage wrote 4 MiB but allocated 67,379,200 bytes in A; B remained at 200,704 bytes and the base hash was unchanged. | Direct block-layer tests, not guest workloads or storage benchmarks for full runtime workloads. |
| [`results/divergence/2026-10-24/`](results/divergence/2026-10-24/) | Eight-clone controlled 0–100% test-buffer divergence curve. | 32 MiB test buffer is only one eighth of configured guest RAM; PSS excludes KVM/kernel memory. |
| [`results/scale/2026-10-24/`](results/scale/2026-10-24/) | Conventional versus template-clone PSS at 2, 4, 8, and 16 clones. | Process PSS only; 32 clones were declined by the safe-memory preflight. |
| [`results/template-tree/2026-10-25/`](results/template-tree/2026-10-25/) and [`2026-10-26/`](results/template-tree/2026-10-26/) | Multi-generation RAM/disk materialization, relocation, validation, planning, and explicit leaf collection. | `gc-plan` is non-destructive and holds the publication lock while hashing. `template gc --apply` deletes verified files for one unreferenced leaf and records a roll-forward journal; `gc-recover --apply` resumes process-interrupted deletions. Power-loss durability and external references remain unverified. |
| [`results/template-tree/2026-12-26/disk-preflight-blocked.json`](results/template-tree/2026-12-26/disk-preflight-blocked.json) | Current disk-budget refusal for a 1 GiB template-tree experiment; the corrected gate stopped before QEMU launch. | No template-tree migration or publication was measured; available `/tmp` space was below the two-RAM-artifact budget. |
| [`results/runtime-clone/2026-10-26/`](results/runtime-clone/2026-10-26/) | Persistent clone lifecycle, 8-clone divergence/cgroup measurements, Alpine range, and 21-VM security range. | KVM/kernel costs are not fully included in process PSS; some range data used tmpfs. |
| [`results/tcg/2026-10-26/`](results/tcg/2026-10-26/) | Repeated conventional KVM/TCG baseline, TCG trace, patched code-size/duration, and stock fallback. | TCG and KVM use different CPU models; small sequential samples. |
| [`results/tcg/2026-10-27/`](results/tcg/2026-10-27/) | Three patched phase traces, three untraced controls, and stock-QEMU phase fallback. | Tracing and QMP phase stops perturb execution; only three sequential samples per patched mode. |
| [`results/vcpu-multi2/`](results/vcpu-multi2/) and [`run2`](results/vcpu-multi2-run2/) | Two-vCPU template migration, restore, and clone isolation, repeated twice. | These historical snapshots show CPU#0 only; later live capture of both CPU indexes is recorded under `results/kvm-recovery-2026-10-30/`. |
| [`results/vcpu-qmp-smoke-2026-10-29/`](results/vcpu-qmp-smoke-2026-10-29/), [`results/vcpu-topology-2026-10-29/`](results/vcpu-topology-2026-10-29/), [`results/kvm-entry-2026-10-29/`](results/kvm-entry-2026-10-29/), and [`results/kvm-cpu-model-smoke-2026-10-29/`](results/kvm-cpu-model-smoke-2026-10-29/) | TCG smoke for two-vCPU QMP/HMP interfaces; KVM attempts at one and two vCPUs and under `host`/`qemu64` CPU models. | Those 2026-10-29 attempts failed before guest readiness; the later recovery result is listed separately. |
| [`results/kvm-recovery-2026-10-30/`](results/kvm-recovery-2026-10-30/) | Successful two-clone KVM restore with RAM/disk divergence, unique identity, reboot, and sibling survival; one- and two-vCPU register capture; per-CPU TPR isolation on CPUs 0 and 1; cgroup-v2 baseline and 32 MiB divergence measurements. | Small synthetic-guest samples; cgroup includes cache charges but is not a complete host-memory inventory. APIC state beyond TPR and pending interrupts remain unverified. |
| [`results/2026-10-24/ksm-comparison-blocked/`](results/2026-10-24/ksm-comparison-blocked/) | Historical read-only KSM capability/preflight output. | Permission state at that time only; native-host experiments later completed on 2026-12-24. |
| [`results/2026-12-24/nested-ksm/`](results/2026-12-24/nested-ksm/) | Nested KVM paired KSM pilot and six-point 0–100% RAM divergence sweep, with raw pair outputs, checksums, verification, and rejected attempts. | All data is inside a disposable guest; host KSM stayed disabled. No native-host savings or production-scale density is established. |
| [`results/2026-12-24/sibling-timer-isolation/`](results/2026-12-24/sibling-timer-isolation/README.md) | Two-clone KVM experiment: pause each VM in turn and sample sibling QMP state, serial responsiveness, and 10 ms timerfd counts over three trials per direction. | One synthetic guest, one host, one QEMU/kernel pair; timerfd progress does not establish exact interrupt delivery or all timer/device behavior. The first mismatched-kernel boot failure is retained. |
| [`results/2026-12-24/kernel-selection-smoke/`](results/2026-12-24/kernel-selection-smoke/README.md) | Successful two-clone probe using the default synthetic kernel selector; recorded image release/hash and all verification flags. | Only result/provenance JSON retained; temporary RAM and disk artifacts are not in the repository. |
| [`results/2026-12-24/rtc-pause-diagnostic/`](results/2026-12-24/rtc-pause-diagnostic/README.md) | Corrected state sampling and three RTC pause trials per clock mode; host/rt paused alarms crossed deadlines without observed delivery, vm alarms delivered after resume. | One host and synthetic guest; exact QEMU/KVM interrupt loss point for host/rt remains unknown. |
| [`results/2026-12-26/rtc-pause-current/`](results/2026-12-26/rtc-pause-current/README.md) | Nine current-build RTC pause diagnostics on QEMU 11.1.4/Linux 6.18.68-1-lts: host and rt missed all paused alarms after their deadlines; vm delivered all; every running sibling control delivered and answered PONG. | One host and synthetic guest; exact QEMU/device/interrupt loss point remains unknown. |
| [`results/2026-12-26/sibling-timer-percpu-current/`](results/2026-12-26/sibling-timer-percpu-current/README.md) | Six current-build sibling-pause trials now report per-CPU guest `LOC` deltas alongside timerfd expirations; CPU 0 advanced in all six while the sibling remained QMP-running and responsive. | One-vCPU synthetic guests on one host; does not inspect APIC IRR/ISR timing or the paused guest's timer delivery. |
| [`results/2026-12-26/sibling-timer-percpu-2vcpu/`](results/2026-12-26/sibling-timer-percpu-2vcpu/README.md) | Six current-build trials with two vCPUs per guest recorded CPU 0/1 `LOC` counter deltas while the other clone was paused; timerfd and PONG checks passed. | One host and synthetic guest; guest counters do not establish exact APIC timing or pending state. |
| [`results/2026-12-24/lapic-pending-isr/`](results/2026-12-24/lapic-pending-isr/README.md) | Current-build one- and two-vCPU paused QMP keyboard-send probes record LAPIC ISR/IRR per vCPU; running PS/2 interrupt reaches only target clone A. | No pending IRR observed and ISR was empty; queued-maskable-interrupt behavior remains UNKNOWN. |
| [`results/2026-12-24/lapic-tpr-two-vcpu-current/`](results/2026-12-24/lapic-tpr-two-vcpu-current/README.md) | Fresh QEMU 11.1.4 two-vCPU clone-private TPR writes and per-vCPU LAPIC snapshots; original values restored. | TPR only; other LAPIC registers and pending interrupt state remain unverified. |
| [`results/2026-12-24/vcpu-register-state-two-vcpu/`](results/2026-12-24/vcpu-register-state-two-vcpu/README.md) | Fresh current-build two-vCPU GPR and CR0/CR2/CR3/CR4/EFER snapshots in both clones; workload GS base sampled. | Snapshot evidence only; independent writes to these registers and remaining MSRs are unverified. |
| [`results/2026-12-24/tsc-aux-two-vcpu/`](results/2026-12-24/tsc-aux-two-vcpu/README.md) | Current-build two-vCPU IA32_TSC_AUX writes stayed clone-private and restored on both CPUs. | One MSR and one synthetic guest configuration; other MSRs remain unverified. |
| [`results/2026-12-24/nmi-isolation-current/`](results/2026-12-24/nmi-isolation-current/README.md) | Fresh QMP NMI delivery to clone A incremented only A's guest counter. | NMI path only; queued maskable interrupts and exact timing remain unverified. |
| [`results/2026-12-24/core-proof-current/`](results/2026-12-24/core-proof-current/run.json) | Current-build two-clone KVM integration test covering RAM COW, disk overlays, template immutability, guest identity, backing verification, and OOM sibling isolation. | One host/build run; not a density benchmark or broad semantic proof. |
| [`results/2026-12-24/current-host-four-clone-README.md`](results/2026-12-24/current-host-four-clone-README.md) | Fresh four-clone current-host sample with baseline/clone PSS, 32 MiB divergence, KSM status, disk allocation, and isolation checks. | Guest OOM subexperiment skipped; PSS excludes kernel/KVM memory; one host sample. |
| [`results/2026-12-24/native-ksm/`](results/2026-12-24/native-ksm/README.md) | Host-off/on and pre-enabled-host paired KSM comparisons with verified restoration. | Initial two-clone samples; global KSM counters are not attributable solely to DenseVM. Follow-up repetition and divergence evidence are linked below. |
| [`results/2026-12-24/native-ksm/repeated-5/`](results/2026-12-24/native-ksm/repeated-5/README.md) | Five sequential two-clone host-off/on KSM pairs; compact raw JSON, per-trial paired PSS differences, medians/ranges, restoration checks, and checksums. | One host/configuration and zero divergence only; global KSM counters remain unattributed. |
| [`results/2026-12-24/native-ksm/divergence-six-point/`](results/2026-12-24/native-ksm/divergence-six-point/README.md) | Eighteen native KSM pairs across 0/5/10/25/50/100% divergence, three per point, with compact results and verified restoration. | This earlier sweep predates per-process KSM telemetry; see the instrumented sweep below for process-level results. |
| [`results/2026-12-24/native-ksm/divergence-six-point-post-instrumentation/`](results/2026-12-24/native-ksm/divergence-six-point-post-instrumentation/README.md) | Eighteen native KSM pairs across six divergence levels with per-process telemetry; clone processes merged pages at every level. | Three pairs per point, one host/workload; no monotonic divergence trend and process PSS does not establish net host savings. |
| [`results/2026-12-24/native-ksm/post-instrumentation-5/`](results/2026-12-24/native-ksm/post-instrumentation-5/README.md) | Five repeated pairs with `/proc/PID/ksm_stat` and smaps KSM telemetry; both clone processes merged pages in every KSM arm, with a median 774 merged pages and 2,412 KiB KSM in clone RAM mappings. | One host/configuration and zero requested divergence; process PSS gap is not causal, host-global counters remain unattributed, and net host savings are not established. |
| [`results/2026-12-25/native-ksm/eight-clone-repeat-3/`](results/2026-12-25/native-ksm/eight-clone-repeat-3/README.md) | Three matched eight-clone pairs; KSM arm measured median 3,158 summed merged pages and 9,552 KiB KSM in clone RAM mappings, with 8,096 KiB lower clone RAM-mapping PSS than control. | One host and zero requested divergence; PSS and host-global counters do not prove net whole-host savings; conventional baseline processes incurred KSM metadata cost. |
| [`results/2026-12-25/native-ksm/eight-clone-cgroup-repeat-3/`](results/2026-12-25/native-ksm/eight-clone-cgroup-repeat-3/README.md) | Same eight-clone comparison with cgroup-v2 `memory.current` and `memory.stat` snapshots at baseline and clone phases. | Shared cgroup file-cache charges carried across sequential arms; cgroup totals are inconclusive for paired KSM savings. |
| [`results/2026-12-25/native-ksm/eight-clone-cgroup-isolated-arms-3/`](results/2026-12-25/native-ksm/eight-clone-cgroup-isolated-arms-3/README.md) | Three eight-clone pairs with a separate temporary cgroup per control/KSM arm; all six scopes removed and KSM restored. | Clone-stage `memory.current` was 246 MB lower in the KSM arm, but `file` charge was 217 MB lower; cache conditions still make total cgroup differences inconclusive. |
| [`results/2026-12-25/native-ksm/eight-clone-cgroup-balanced-order-6/`](results/2026-12-25/native-ksm/eight-clone-cgroup-balanced-order-6/README.md) | Six eight-clone pairs with separate arm cgroups and balanced 3/3 order; host KSM restoration and checksums verified. Median clone RAM-mapping PSS reduction was 8,489.5 KiB; clone KSM merging-page median was 3,421.5. | Cgroup `memory.current` and `file` charge differences reversed with arm order; whole-cgroup savings remain inconclusive. |
| [`results/2026-12-25/native-ksm/eight-clone-cgroup-balanced-order-12/`](results/2026-12-25/native-ksm/eight-clone-cgroup-balanced-order-12/README.md) | Twelve eight-clone pairs, six per arm order; host KSM restoration, zero cgroup OOM events, and checksums verified. KSM-arm clone mappings contained median 10,256 KiB of KSM pages. Control-minus-KSM baseline-to-clone cgroup `anon` growth was positive in every pair, median 25,724,928 bytes. | One host and synthetic workload; cgroup scope does not prove complete whole-host savings or generalize to other workloads. |
| [`results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6/`](results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6/README.md) | Six balanced-order pairs completed at every level from 0% through 100% (36 pairs total). Median control-minus-KSM cgroup `anon` growth was positive at all six points, with no monotonic trend. | One host and synthetic workload; cgroup and QEMU-process PSS do not establish complete whole-host savings. Earlier incomplete 100% attempt retained separately. KSM restoration and checksums verified. Final retry: [`100% results`](results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-100-retry-6x6/README.md). |

## Selected measured outcomes

### Shared-memory density

The 21-VM Alpine range comparison used 20 targets plus an attacker. Before
intentional RAM divergence, aggregate clone QEMU process PSS was 997,844 KiB;
the equivalent conventional process baseline was 4,222,425 KiB. After a clone
dirtied its 32 MiB test area, aggregate clone PSS was 1,030,264 KiB. This is a
large measured process-PSS reduction for that run, not a claim that all 21
guests' configured RAM fit in 1 GiB. Kernel/KVM memory is excluded, and the
evidence is one run. See
[`alpine-twenty-target-range-run1`](results/runtime-clone/2026-10-26/alpine-twenty-target-range-run1/).

The repeated persistent eight-clone sweep showed template-mapping
`Private_Dirty` growing by approximately 0.3, 13.4, 26.2, 64.7, 128.9, and
257.2 MiB as every clone dirtied 0%, 5%, 10%, 25%, 50%, and 100% of its 32 MiB
test region. At the fully dirtied endpoint, QEMU process PSS increased by
about 259.4 MiB. The 100% value means 100% of the test region, not all guest
RAM. See the two persistent divergence sweep directories listed above.

### TCG phase traces

Three patched QEMU 11.1.2 phase runs recorded:

| Phase | Translation starts | Completed blocks | Generated bytes (cumulative) | Successful generation wall time |
| --- | ---: | ---: | ---: | ---: |
| Boot/readiness | 107,795–108,304 | 107,775–108,284 | 33,724,574–33,900,046 | 1,225,067–1,343,860 µs |
| Post-ready idle | 189–517 | 189–517 | 65,660–153,949 | 3,824–5,863 µs |
| Active CPU workload | 711–763 | 711–763 | 226,886–244,054 | 8,920–18,365 µs |

Independent recounts matched each phase's byte range and the complete log.
The phase boundaries are QMP pause points, not instruction-exact boundaries.
The stock-QEMU phase sample retained ordinary event counts but reported
patched code-size and duration metrics as unavailable. The patched, untraced
controls averaged 8,761 ms readiness and 299,099 KiB PSS; the traced samples
averaged 8,518 ms readiness and 302,994 KiB PSS. The overlapping ranges and
sequential n=3 samples do not establish overhead or a startup benefit.

### Two-vCPU restore

Two repeated `--vcpus 2` KVM runs used `-smp 2` for every baseline VM, source
template, and restored clone. Both passed RAM isolation, disk isolation,
backing verification, unique MAC/machine identity/vmgenid, vCPU0 register
sampling, and sibling survival after QEMU A was killed. They establish that
this two-vCPU migration configuration restored and ran. The saved HMP output
contains `CPU#0` only, so it does not independently inspect vCPU1 registers.
The probe now validates live vCPU indexes with `query-cpus-fast` and records
them per clone. Optional register capture uses HMP `info registers -a`, checks
the reported CPU-index set, and stores registers under per-vCPU keys. These
changes have unit and TCG interface smoke coverage. The 2026-10-29 KVM attempts
(one- and two-vCPU conventional baselines and a generic-CPU-model one-vCPU
guest) stopped before guest readiness with `KVM: entry failed, hardware error
0x0`; the underlying host cause remained unknown. Later runs passed and
captured both vCPUs; see
[`results/2026-12-24/vcpu-register-state-two-vcpu/README.md`](results/2026-12-24/vcpu-register-state-two-vcpu/README.md).

## Reproducing measurements

Start with host preflight:

```sh
cargo run -- doctor
```

Conventional KVM baseline:

```sh
cargo run -- benchmark baseline --out /path/to/kvm-2 --count 2 --accel kvm
```

TCG baseline with normal stock events:

```sh
cargo run -- benchmark baseline --out /path/to/tcg-trace \
  --count 1 --accel tcg --trace-translations
```

For generated code bytes and durations, build the versioned QEMU patches using
[`patches/qemu/README.md`](patches/qemu/README.md), then put the custom QEMU
binary first in `PATH`. Preserve a fresh output directory for every run.

Two-clone template proof or bounded multi-vCPU probe:

```sh
cargo run -- probe --out /path/to/two-clone --count 2 --skip-guest-oom
cargo run -- probe --out /path/to/two-vcpu --count 2 --vcpus 2 --skip-guest-oom
```

Do not run high VM counts without checking host `MemAvailable`, process/cgroup
limits, and free disk. DenseVM preflight may refuse unsafe counts. A refusal is
not a failed optimization result; it is a host-capacity limit.


## RTC alarm clock-mode comparison

A two-clone QMP stop/resume experiment compared QEMU RTC `host`, `rt`, and
`vm` clocks. Running controls fired in every mode. Both alarms armed before a
seven-second stop missed in `host` and `rt`, while both `vm` alarms fired after
resume. Two sequential samples per mode repeated this result on QEMU 11.1.2 / Linux
7.2.11-arch1-1 and one synthetic guest; host/rt event loss is not attributed to a specific QEMU
or guest layer. See [`docs/rtc-clock-experiment.md`](docs/rtc-clock-experiment.md)
and the machine-readable [comparison](results/kvm-recovery-2026-10-30/rtc-clock-comparison.json).

## RAM mapping page estimates

`densevm memory-map PID RAM_FILE` adds estimated resident, shared, private,
private-dirty, and (when exposed by the kernel) KSM-merged page counts derived
from matching `/proc/PID/smaps` KiB totals and the host page size. Missing KSM
accounting stays unknown (`null`) rather than becoming zero. A two-process 8 MiB MAP_PRIVATE smoke
measured 1,920 shared and 128 private-dirty pages after one process changed
128 pages. This validates the reporting command, not guest COW. The
[method and caveats](docs/memory-map.md) explain why this is an aggregate
classification rather than a guest-physical page map.

After adding process-specific KSM accounting, the CLI was exercised against a
live process with an 8 MiB MAP_PRIVATE file mapping and one dirty byte. It
reported the mapping's KSM field as zero and `/proc/PID/ksm_stat` as available,
with zero merging pages and zero process-profit estimate. This is parser/CLI
coverage only; no KSM page merge was observed. [Saved JSON](results/2026-12-24/ksm-smaps-cli-smoke.json).

The post-change two-clone KVM isolation probe also completed with KSM disabled.
Baseline and clone QEMU processes exposed `ksm_stat` and reported zero merging
pages, zero KSM zero pages, and zero KSM KiB before and after guest RAM
divergence. `densevm stats` preserved the values in baseline and clone
aggregates. This verifies probe and report collection from QEMU, not positive
KSM merging. [Saved summary](results/2026-12-24/ksm-qemu-probe-smoke.json).

The same page estimates are now attached to main probe RAM-mapping snapshots.
In a 100%-of-test-region two-clone KVM divergence run, the writer gained an
estimated 8,208 private-dirty pages and the untouched sibling gained 52.
[Raw data](results/kvm-recovery-2026-10-30/page-estimates-cow.json) and
[summary](results/kvm-recovery-2026-10-30/page-estimates-cow-summary.json).

For persistent clones, the same command can take a clone ID and state directory:
`densevm memory-map clone ID --state-dir DIR`. It reads the clone registry
without mutating it, verifies the recorded QEMU process fingerprint, and finds
the RAM path in that process's command line. A synthesized-record QEMU smoke
validated this lookup path only; it did not run a guest. See
[the method](docs/memory-map.md) and
[the smoke output](results/memory-map-live-qemu-smoke.json).

## Persistent clone memory-map lookup

A live run started two persistent clones from the same template-tree generation and sampled each using `densevm memory-map clone ID --state-dir DIR`. The command resolved separate QEMU PIDs and the common RAM backing file. Both process mappings reported 3,515 shared pages; estimated private/private-dirty pages were 1,501/1,395 for A and 260/260 for B. The clones stopped cleanly. These are `/proc/smaps` categories, not a page-by-page guest memory map or a complete host footprint. The source template was temporary, so only the measurements are retained. See [method and caveats](docs/memory-map.md) and [comparison JSON](results/kvm-recovery-2026-10-30/memory-map-persistent-comparison.json).

## Persistent template-tree RAM mapping by clone ID

The persistent-tree experiment runner now records `densevm memory-map clone ID` for each clone before divergence. It checks that each report matches the started clone ID and generation. A live two-clone run from the same generation reported 3,598 shared pages in each mapping, used separate QEMU PIDs, and stopped both clones cleanly. These are `/proc/smaps` classifications and do not identify guest-physical page numbers. The result file includes commands, measurements, and cleanup state: [JSON](results/kvm-recovery-2026-10-30/persistent-tree-memory-map-by-id.json). Reproduction steps are in [the method page](docs/memory-map.md).

## Template-tree planning lock

The non-destructive candidate planner now shares the publication/recovery advisory lock while validating and hashing the tree, and returns an immediate error if that lock is already held. Unit coverage and a Python `fcntl.flock` interoperability check passed. The planner may create `.densevm-template-tree.lock` (mode 0600) in a catalog root and cannot serialize external writers that ignore the lock. It still does not delete artifacts. See [`docs/template-tree.md`](docs/template-tree.md).

## Explicit template leaf collection

`densevm template gc ROOT --state-dir DIR --generation ID --apply` now removes one integrity-verified, unreferenced leaf generation per invocation. It rechecks reachability under the publication lock and takes an exclusive per-generation lock; `clone start` takes a shared lock while restoring. Before unlinking it persists a journal with exact artifact names and hashes. `densevm template gc-recover ROOT --state-dir DIR --apply` validates and rolls forward any interrupted deletion; pending journals block new plans. The collector still preserves logs, unknown files, parent backing artifacts, and the containing directory. Unit tests cover partial artifact removal and interruption after manifest removal. External QEMU references and power-loss durability remain unverified. See [`docs/template-tree.md`](docs/template-tree.md).

The CLI smoke was also run against disposable hard-linked copies of a real generated template. It removed the child manifest/RAM/state/disk links only, retained the log/result files, and left source artifacts and the parent disk hash unchanged: [raw smoke result](results/kvm-recovery-2026-10-30/template-gc-cli-smoke.json).

## Persistent clone disk inspection

`densevm inspect clone ID disk --state-dir DIR` resolves the registry overlay, checks it remains the clone's regular private `disk.qcow2`, and reports `qemu-img info --backing-chain`. In a two-clone stopped sample, both overlays measured 200,704 bytes actual size and 64 MiB virtual size, with the same template-derived chain. Repeated backing files should not be counted once per clone. This inspects metadata and does not demonstrate disk-write isolation. See [method and limits](docs/disk-inspection.md) and [raw JSON](results/kvm-recovery-2026-10-30/persistent-clone-disk-inspect.json).

## Persistent clone network identity gating

Persistent clones now restore paused without a NIC, prepare entropy and machine identity, then add a fresh virtio NIC through QMP. Startup verifies the unique MAC through QMP and inside the guest. The live two-clone QEMU 11.1.2 run completed in 2,307.88 ms, recorded distinct MACs and machine IDs, and stopped both QEMU processes cleanly. This verifies only the tested synthetic guest and user-network backend; arbitrary DHCP clients and other network configurations remain unknown. See [method and limits](docs/clone-network-identity.md) and [raw JSON](results/kvm-recovery-2026-10-30/persistent-nic-identity-gating.json).

## Persistent clone sibling survival

The persistent-tree runner now stops clone 1 after the marker-isolation checks, verifies the stop reply and QEMU PID exit, then reads RAM and disk markers from each sibling. In the QEMU 11.1.2 two-clone run, clone 2 remained responsive with its original markers; both processes were later stopped and no PIDs remained. This is evidence for the tested synthetic guest profile, not arbitrary hardware or network configurations. See [lifecycle details](docs/clone-lifecycle.md) and [raw JSON](results/kvm-recovery-2026-10-30/persistent-sibling-stop.json).

An eight-clone run used 2 GiB configured guest RAM and assigned distinct MACs and machine IDs to every clone. Clone 1 dirtied all of its 32 MiB probe region; total QEMU PSS increased from 305,209 to 338,986 KiB, while A increased by 32,718 KiB. After stopping A, all seven remaining clones returned their own RAM and disk markers. Eight-clone startup took 9,236.98 ms. PSS omits host KVM/kernel allocations and no matched conventional baseline was collected in this run. See the [raw run](results/kvm-recovery-2026-10-30/persistent-eight-sibling-stop.json).

## Persistent identity-gated divergence sweep

Six fresh eight-clone runs dirtied 0%, 5%, 10%, 25%, 50%, or 100% of each clone's 32 MiB probe region. Aggregate QEMU process PSS increases were 0.8, 15.6, 28.6, 66.9, 130.7, and 259.5 MiB; template RAM mapping `Private_Dirty` increases were 0.1, 12.7, 25.9, 64.4, 128.6, and 256.8 MiB. At every point the runner stopped clone 1 and verified the other seven guests' RAM/disk markers. These are one-host, single sequential samples without a matched conventional baseline and exclude kernel/KVM memory. See [analysis and reproduction](docs/divergence.md) and [raw results plus SVG](results/kvm-recovery-2026-10-30/persistent-divergence-sweep/).

The first cgroup sweep reused a template created outside its scope, so its cgroup values omitted the shared template page-cache charge; its PSS/smaps values remain valid. A corrected repeat built seed, template, and clones in one cgroup. That full-scope run measured 1,167.7 MiB cgroup `memory.current` and 568.9 MiB QEMU PSS at 100% of each clone's 32 MiB test region; the shared template cache was about 583 MiB. A separate conventional eight-VM baseline measured 1,583.6 MiB cgroup `memory.current` and 1,580.8 MiB QEMU PSS at readiness. Both scopes used the 3 GiB cap. This single sequential comparison has different file-cache conditions and is not a general density bound. See [cgroup measurement notes](docs/cgroup-memory-accounting.md), [corrected sweep](results/kvm-recovery-2026-10-30/persistent-cgroup-divergence-sweep-fullscope/), [initial limited sweep](results/kvm-recovery-2026-10-30/persistent-cgroup-divergence-sweep/), and [baseline JSON](results/kvm-recovery-2026-10-30/baseline-cgroup-eight.json).

The vCPU-state probe now records CR0, CR2, CR3, CR4, and EFER for each CPU index in addition to GPRs and the workload's user GS base. A live two-clone/two-vCPU test captured all five fields for CPU 0 and CPU 1 in both guests and passed the separate per-vCPU TPR mutation check. The control-register snapshots are not independent-write tests. See [method and caveats](docs/vcpu-register-state.md) and [raw result](results/kvm-recovery-2026-10-30/vcpu-control-register-state-2vcpu.json).

## Configurable guest RAM and Alpine identity validation

The 2026-12-26 Alpine runs exercised two clones at 128 MiB, 1,024 MiB, and
2,048 MiB per guest, plus 4 clones at 1,024 MiB, 8 at 128 MiB and 512 MiB,
and 16 at 128 MiB. Each completed run checked distinct MACs, machine IDs,
SSH host keys, DHCP client identifiers, VMGenID-triggered guest RNG reseeding, RAM/disk
isolation, and sibling survival after stopping clone A. At the 16-clone point,
aggregate QEMU-process PSS was 758,676 KiB before and 791,408 KiB after A's
32 MiB write, against 2,637,575 KiB for the conventional baseline. Three
additional same-host sequential repeats at 16 clones passed under the revised
preflight; median clone PSS was 740,861 KiB before and 773,512 KiB after the
write. A separate repeat of the two-clone 1,024 MiB case also passed under the
revised preflight. PSS excludes KVM and other kernel memory; these samples do
not establish a whole-host density claim. The remaining configurations have
one sample each. Original runs used the earlier preflight formula, recorded in
each raw JSON; post-change runs include a measured per-VM overhead allowance. Full methods, all
sample values, fixture hashes, commands, and limits are in the
[configurable-RAM report](results/2026-12-26/configurable-ram/README.md).
The same report records an earlier 32-clone request refused before QEMU launch
by the memory preflight; it is not a capacity result. Later runs measured 32
clones; see [density repeat](results/2026-12-26/density-repeat-recovered/README.md). A post-refactor
two-clone validation first hit `/tmp`'s per-user quota after `df` reported
enough free bytes. The Rust disk preflight now detects known quota-enabled
mounts and refuses before creating its output directory because remaining
per-user quota is unavailable. Three ext4 reruns passed identity, RAM/disk
isolation, and sibling-survival checks. Median clone PSS was 137,058 KiB
before and 169,813 KiB after a 32 MiB A-only write. See the
[quota-limited failure record](results/2026-12-26/configurable-ram/post-launch-config-quota-failure.json)
and [quota preflight refusal](results/2026-12-26/configurable-ram/quota-preflight-refusal.json),
then [repeated post-refactor results](results/2026-12-26/configurable-ram/README.md#post-refactor-validation).
The Python template-tree experiment now performs the same mount-option check
before its free-space estimate, output creation, or QEMU launch. It refuses
known user, group, or project quota mounts because it cannot measure the
caller-specific remaining quota; nested mounts and escaped mount paths are
covered by its unit tests. This is a preflight guard, not a guarantee against
later concurrent quota consumption. See
[`docs/template-tree.md`](docs/template-tree.md).
