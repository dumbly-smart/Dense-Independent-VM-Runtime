# DenseVM project status

**Status date:** 2026-12-26

**Working branch:** `main`
**Detailed research diary:** [`docs/progress.md`](docs/progress.md)  
**Evidence index:** [`reports.md`](reports.md)  
**Semantic status:** [`docs/semantic-differences.md`](docs/semantic-differences.md)

## Goal

Determine how much RAM and storage a collection of independent QEMU/KVM guests
can share when they start from a common frozen Linux state, while retaining
private CPU/device state, guest-visible identity, RAM writes, disk writes, and
process lifetimes. The runtime is a research prototype; results are scoped to
the tested QEMU, kernel, guest, devices, and workload.

## Demonstrated

- Separate QEMU processes restore from a frozen RAM/device state and run as
  independent guests.
- A current-build four-clone KVM probe passed on QEMU 11.1.4 / Linux
  6.18.68-1-lts. Four ordinary baseline processes summed to 816,472 KiB PSS;
  four template clones used 181,847 KiB PSS before and 214,779 KiB after the
  default 32 MiB test-region divergence. RAM/disk isolation and unique
  identities passed. The guest OOM subexperiment was skipped, KSM was off, and
  process PSS excludes kernel/KVM allocations. See the
  [current-host sample](results/2026-12-24/current-host-four-clone-README.md).
- A fresh 2026-12-24 current-build two-clone integration run passed the core
  RAM/disk/identity/backing checks and guest OOM sibling-isolation assertion.
  Saved machine-readable output and checksums are in
  [`core proof`](results/2026-12-24/core-proof-current/run.json). This refreshes
  the correctness sample; it does not establish density or full-device-state
  equivalence.
- Unchanged file-backed template RAM is shared through private writable
  mappings; a guest write creates private pages. Sibling RAM and disk markers
  remain unchanged in recorded isolation checks.
- Each guest has a qcow2 overlay over an immutable base; disk writes stay in
  the guest overlay.
- Unique MAC, machine-id, hostname, vmgenid, entropy preparation, and tested
  Alpine OpenSSH/DHCP client identity flows are implemented and measured.
- Two-vCPU source/template/clone restore runs passed twice. The all-vCPU
  register capture was exercised on KVM: both clone processes reported indexes
  `[0, 1]` and separate GPR snapshots, with the guest workload's user GS base
  observed on its active CPU. This samples GPR/GS state only; other MSRs,
  detailed APIC state, pending interrupts, and precise interrupt timing remain
  unverified. See `docs/vcpu-register-state.md` and the 2026-10-30 recovery data.
- Persistent clone start/stop/reconcile/delete, schema-v4 relocated template
  lineage, and guarded staging recovery have evidence-backed implementations.
- Conventional KVM and TCG baselines, memory/disk/CPU/network workloads,
  bounded OOM/crash/reboot/process-kill checks, and range experiments have
  saved JSON and raw evidence.
- TCG traces now split boot/readiness, idle, and active-workload phases; patched
  and stock-QEMU behavior has been checked against raw log ranges.

## Partial, blocked, or deferred

- **Native-host KSM comparison: measured savings in one tested configuration;
  broader benefit remains unknown.** Host-off/on and host-pre-enabled paired runs, five
  pre-instrumentation repeated pairs, an 18-pair six-point 0/5/10/25/50/100%
  divergence sweep, and a five-pair post-instrumentation repeat
  completed on 2026-12-24. The paired PSS difference stayed around 5.4–5.8 MiB
  through the divergence sweep and median host `pages_sharing` stayed near
  16–17 pages. New per-process telemetry shows KSM merging in both clone QEMU
  processes in all five post-instrumentation KSM arms (median 774 merged pages
  and 2,412 KiB KSM in clone RAM mappings); control clones had none. This proves
  merging occurred in the measured clone processes, but does not attribute the
  broader 5,628 KiB process-PSS gap to KSM or establish net host savings. The
  instrumented six-point sweep now shows clone-process KSM merging at every
  divergence level, but no monotonic trend in merged pages, KSM KiB, process
  profit, or PSS reduction across three trials per point. Median merged pages
  ranged 746–821 and RAM-mapping KSM 2,268–2,600 KiB. The process-PSS gap is
  not a causal estimate of KSM savings. Host-global counters remain
  unattributed; host `run` restoration was verified. A separate eight-clone,
  three-pair repeat measured median 8,096 KiB lower clone RAM-mapping PSS in
  the KSM arm, 9,552 KiB of KSM pages in clone RAM mappings, and 3,158 summed
  clone `ksm_merging_pages`. This is process-level evidence, not complete
  host-memory accounting; conventional baseline QEMUs in the KSM arm were
  mergeable but showed negative process profit and no merged pages. See the
  [native results](results/2026-12-24/native-ksm/README.md),
  [post-instrumentation repeat](results/2026-12-24/native-ksm/post-instrumentation-5/README.md),
  [instrumented divergence sweep](results/2026-12-24/native-ksm/divergence-six-point-post-instrumentation/README.md),
  [eight-clone repeat](results/2026-12-25/native-ksm/eight-clone-repeat-3/README.md),
  [five-pair summary](results/2026-12-24/native-ksm/repeated-5/README.md), and
  [six-point sweep](results/2026-12-24/native-ksm/divergence-six-point/README.md).
  A later six-pair eight-clone run alternated first-arm order (three pairs per
  order), isolated each arm in its own delegated cgroup, verified all six
  cgroups were removed, and restored host KSM from `run=0` to `run=0`. Median
  clone RAM-mapping PSS reduction was 8,489.5 KiB and median summed clone KSM
  merging pages was 3,421.5. Whole-cgroup `memory.current` and `file` charge
  differences reversed direction with first-arm order, so those totals remain
  inconclusive for net savings. All saved checksums verify. See the
  [balanced-order result](results/2026-12-25/native-ksm/eight-clone-cgroup-balanced-order-6/README.md).
  The paired summaries now include cgroup samples from baseline QEMUs, clones
  before divergence, and clones after divergence. Median baseline-to-clone
  control-minus-KSM deltas were +10.7 MB `memory.current` and +15.4 MB `anon`,
  but the baseline charge itself also varied by arm order; these measurements
  remain descriptive rather than a net-savings estimate.
  A follow-up with twelve pairs balanced across both orders measured lower
  baseline-to-clone `anon` growth for the KSM arm in all twelve pairs (median
  control-minus-KSM +25,724,928 bytes; range +14,852,096 to +34,988,032). The
  corresponding `file` delta median was −12,288 bytes. This is cgroup-scoped
  evidence for lower anonymous-memory charge in this eight-clone synthetic
  workload, not complete host accounting or a result for other workloads.
  See the [12-pair result](results/2026-12-25/native-ksm/eight-clone-cgroup-balanced-order-12/README.md).
  A six-point cgroup divergence sweep now has six balanced-order pairs at
  every level from 0% through 100% (36 pairs total). Median control-minus-KSM
  baseline-to-clone `anon` growth was positive at each point but not monotonic;
  the 100% median was +23,552,000 B (range +6,950,912 to +36,212,736 B). An
  earlier 100% attempt stopped at the 2.5 GiB memory preflight after five valid
  pairs; a fresh six-pair run completed and is the source used in the final
  analysis. Host KSM was restored to `run=0`. These remain one-host synthetic
  cgroup measurements, not proof of complete whole-host savings. See the
  [completed sweep](results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6/README.md)
  and [fresh 100% raw results](results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-100-retry-6x6/README.md).
  The bounded nested-KVM pilot and sweep remain separate guest-only evidence:
  [pilot](results/2026-12-24/nested-ksm/README.md) and
  [nested sweep](results/2026-12-24/nested-ksm/divergence-sweep/README.md).
- **Whole-host memory cost: partial.** Process PSS and selected cgroup-v2
  accounting are measured. Some KVM allocations, kernel page tables, and
  allocations outside the cgroup remain outside the reported totals.
  The `experiments/cgroup/run-ksm-repeat.sh` wrapper places each KSM probe arm
  in its own child of an already delegated memory cgroup and preserves the
  `memory.current`/`memory.stat` snapshots. The first KSM/cgroup run reused one
  cgroup and was cache-confounded. A second run used six distinct arm scopes,
  but the KSM arm's clone-stage `memory.current` was 246,181,888 B lower and
  its `file` charge was 217,260,032 B lower. File-cache ownership remains
  unequal even with separate scopes; cgroup totals are inconclusive for net
  KSM savings. Process PSS was lower in the KSM arm in all three pairs but
  does not establish whole-host savings.
- `memory-map` now reports optional per-process KSM KiB and page estimates from
  the kernel's `/proc/<pid>/smaps` `KSM` field. Missing kernel support remains
  `null`; this mapping-level field is distinct from host-global KSM counters.
  It also reports `/proc/<pid>/ksm_stat` fields when exposed. Fresh probe
  snapshots now preserve those per-process fields, and KSM pair summaries
  report phase-by-phase totals for rmap items, merging pages, zero pages, and
  process profit, plus counts of mergeable processes and `merge_any` processes.
  Conventional baseline VM processes are sampled too, with a `baseline_ksm`
  aggregate in `densevm stats`. The
  initial 2026-12-24 CLI smoke and KSM-disabled two-clone probe reported zero
  merged pages, validating collection only. The later five-pair native-host
  repeat with host KSM enabled observed merged pages in both clone QEMU
  processes in all five KSM arms; median clone RAM-mapping KSM was 2,412 KiB.
  That positive process-level evidence does not establish net whole-host
  savings. See the [`QEMU KSM-stat smoke`](results/2026-12-24/ksm-qemu-probe-smoke.json)
  and [post-instrumentation repeat](results/2026-12-24/native-ksm/post-instrumentation-5/README.md).
- **CPU/device semantics: partial.** Previous KVM samples captured vCPU0 GPR/GS
  and selected LAPIC TPR state. The probe now parses all `info registers -a`
  GPR blocks separately by vCPU, and a two-clone KVM restore succeeded on
  2026-10-30. One- and two-vCPU register capture passed; both vCPU indexes had
  differing GPR snapshots and the guest-specific user GS bases were observed
  on CPU 0 and CPU 1 respectively. MSR writes beyond IA32_TSC_AUX, detailed APIC registers,
  pending maskable interrupts and precise interrupt timing remain unverified.
  QMP NMI delivery isolation passed on a two-clone, one-vCPU Linux run: A’s NMI
  counter increased by one and B’s did not. This does not cover maskable pending
  interrupts or APIC IRR/ISR state; see
  `results/2026-11-01/nmi-isolation-two-clones.md`.
  A current-build rerun on 2026-12-24 passed: A's NMI counter moved 0→1 and
  B remained 0. The scope is still NMI delivery only. See the
  [`current NMI result`](results/2026-12-24/nmi-isolation-current/README.md).
- A QMP `send-key` experiment measured one maskable interrupt path: the i8042
  count increased only in clone A (9 to 10; B stayed at 9). This tests the
  synthetic guest PS/2 keyboard and serial input paths. While paused, LAPIC and
  IOAPIC IRR stayed empty and QEMU IRQ counters did not change; A returned PONG
  after resume. No pending interrupt was observed, so queue isolation remains
  unknown; other device paths remain untested. The current-build test was
  rerun after adding QEMU LAPIC ISR parsing, first on one vCPU and then on two.
  IRR and ISR were empty on CPU 0 and CPU 1 in both clones before/after the
  paused send; the running send incremented only A. This records another state
  field but still does not demonstrate queued-interrupt isolation. Evidence:
  [`LAPIC IRR/ISR observation`](results/2026-12-24/lapic-pending-isr/README.md)
  and `results/2026-11-01/maskable-interrupt-isolation-two-clones.md`.
- A fresh QEMU 11.1.2 / Linux 7.2.11-arch1-1 run of the ignored LAPIC TPR
  isolation test passed on 2026-10-30. Clone A changed TPR from `0x10` to
  `0x11` while B stayed at `0x10`; B then changed to `0x12` while A read
  `0x10`; both restored to `0x10`. RAM/disk isolation and B's survival after
  A's process kill also passed. This is a third TPR sample, not evidence for
  other APIC registers or interrupt-delivery semantics. Raw result:
  [`lapic-tpr-isolation.json`](results/kvm-recovery-2026-10-30/lapic-tpr-isolation.json).
- The TPR test now runs with two vCPUs per guest and asserts the reported
  topology. It writes guest CPU 0's x2APIC TPR: the same isolation sequence
  passed. The test first failed at the
  new assertion with the old one-vCPU launch, then passed after adding
  `--vcpus 2`. Raw result:
  [`lapic-tpr-isolation-2vcpu.json`](results/kvm-recovery-2026-10-30/lapic-tpr-isolation-2vcpu.json).
- A fresh 2026-12-24 two-vCPU TPR isolation run passed on QEMU 11.1.4 / Linux
  6.18.68-1-lts: CPU 0 and CPU 1 were tested separately, writes remained
  clone-private, and both clones restored both original TPR values. Full
  per-vCPU snapshots are saved in
  [`current TPR run`](results/2026-12-24/lapic-tpr-two-vcpu-current/README.md).
- The QMP register-snapshot integration test now explicitly requests two
  vCPUs; the current-build run passed and captured 32 GPR values and five
  control-register fields on both CPUs in both clones. This is snapshot
  evidence, not independent control-register write proof. See the
  [`two-vCPU register run`](results/2026-12-24/vcpu-register-state-two-vcpu/README.md).
- Current-build two-vCPU `IA32_TSC_AUX` writes also passed: CPU 0 and CPU 1
  values were private between clones and all originals restored. This covers
  one MSR only; remaining MSRs stay unverified. See the
  [`TSC_AUX run`](results/2026-12-24/tsc-aux-two-vcpu/README.md).
- The LAPIC probe now targets a selected guest CPU through `/dev/cpu/N/msr`
  and QMP `human-monitor-command`'s local `cpu-index` argument. On QEMU 11.1.2,
  the two-clone isolation sequence passed independently on vCPU 0 and vCPU 1;
  each clone's original TPR was restored. The first attempt showed that HMP's
  `cpu 1` selection does not persist across QMP command calls, so snapshots
  verify that QEMU reports the requested CPU index. xAPIC MMIO fallback remains
  limited to vCPU 0. Other APIC state and pending interrupts remain untested.
  Raw result: [`lapic-tpr-per-vcpu.json`](results/kvm-recovery-2026-10-30/lapic-tpr-per-vcpu.json).
- The recovery run now has a delegated cgroup-v2 measurement alongside PSS:
  conventional `memory.current` was 416,010,240 bytes versus 356,093,952 bytes
  for clones before divergence. Baseline/clone `sec_pagetables` charges were
  405,504/409,600 bytes. This includes cache charges and remains partial
  accounting. See [`cgroup sample`](results/kvm-recovery-2026-10-30/cg/).
- In the matched 100%-of-probe-region divergence run, clone A's template
  mapping `Private_Dirty` rose 32,864 KiB and PSS rose 32,813 KiB; B's
  corresponding changes were 16 KiB and 181 KiB. Cgroup `memory.current`
  increased 28,975,104 bytes, with `sec_pagetables` up 45,056 bytes. This is
  32 MiB of one guest's RAM, not 100% of the guest allocation. See
  [`divergence cgroup sample`](results/kvm-recovery-2026-10-30/cg100/).
- **Timers while parked: partial.** QMP pause nearly eliminates host CPU use,
  but guest time and alarms differ. Parking is not semantically equivalent to
  continuous execution. A 2026-12-24 two-clone KVM probe paused each clone in
  turn three times for about 1.2 seconds; the running sibling returned PONG
  and accumulated 120–121 expirations per interval on a 10 ms guest timerfd.
  This checks sibling progress only for the tested guest timer path; exact
  interrupt timing and other clock/device behavior remain unverified. A
  follow-up RTC diagnostic found A's guest clock passed its deadline in
  corrected `host`/`rt` trials, but alarm event/flag fields stayed unknown and
  the worker remained armed with no alarm pending; B delivered as
  the running control. A corrected `vm`-clock trial then showed A's alarm
  worker deliver once with `RTC_IRQF | RTC_AF` after resume; B delivered and
  returned PONG while A was paused. This is one corrected vm-mode run, still
  limited to one host and synthetic guest. A balanced follow-up completed
  three trials per clock mode: host/rt paused alarms crossed deadlines without
  observed delivery in 3/3 each; vm paused alarms delivered in 3/3; all nine
  running controls delivered and returned PONG. See the [RTC comparison](results/2026-12-24/rtc-pause-diagnostic/README.md),
  [corrected vm trial](results/2026-12-24/rtc-pause-diagnostic/vm-corrected/README.md),
  and [`sibling timer isolation`](results/2026-12-24/sibling-timer-isolation/run-001.json).
- **Distribution coverage: partial.** Alpine/BusyBox profiles were tested;
  other distributions' entropy, machine-id, DHCP, SSH, and service identity
  behavior remain unknown.
- **Hierarchical templates: experimental.** Materialization, validation, and
  relocation proofs exist, and `densevm validate template-tree ROOT` now
  verifies all discovered generation artifacts and reports duplicate IDs.
  `densevm template gc-plan ROOT --state-dir DIR [--keep ID]` provides a
  non-destructive reachability plan; it blocks on unverified or ambiguous catalogs
  and protects active clone generations and their ancestors. Candidate entries
  include their verified directory and manifest paths; active clone records
  include lifecycle state. A blocked plan prints its report and exits nonzero.
  Explicit leaf collection removes verified manifest-listed files only after
  rechecking reachability under publisher/clone-start locks. It preserves
  unknown files and writes a hash-checked roll-forward journal; `template
  gc-recover --apply` resumes process-interrupted deletions. Power-loss
  durability and a managed catalog with general recovery remain
  deferred; the experiment publisher now fsyncs artifacts and directories
  around its atomic rename. A regression test now exercises the planner against
  a hash-verified schema-v3 generation and
  persisted clone records in all four lifecycle states. Starting/running
  generations are protected; stopped/failed records do not pin unknown
  generations. The active references are confirmed in the planner report.
- **TCG code sharing: deferred.** Translation is measured, but sharing mutable
  QEMU translation blocks across processes is not justified by the current
  safety analysis. This does not affect the KVM COW design.
- **32-VM capacity: not demonstrated.** Safe preflight rejected that count on
  the measured host. Do not extrapolate from configured guest RAM.

## Latest focused increment

`densevm probe --vcpus 1..4` now applies one vCPU topology consistently to
conventional baseline VMs, the frozen source, and incoming clones. The memory
preflight includes extra vCPU overhead. Two two-vCPU runs passed restore,
RAM/disk isolation, unique identities, and sibling survival. See
[`results/vcpu-multi2/`](results/vcpu-multi2/) and
[`results/vcpu-multi2-run2/`](results/vcpu-multi2-run2/).

The probe now also queries `query-cpus-fast` after every clone restore, requires
the expected contiguous vCPU index set, and writes those indexes to each
clone's result. Unit tests pass, and a two-vCPU TCG smoke test confirmed the
installed QEMU 11.1.2 reply shape. The attempted post-change KVM run failed in
the first baseline with `KVM: entry failed, hardware error 0x0`, before
template creation. Separate one-vCPU runs failed with the same error under
both `-cpu host` and `-cpu qemu64`; the underlying host cause is unknown. The
at that time, the new check still needed a successful live KVM run.
See the [`results/vcpu-topology-2026-10-29/`](results/vcpu-topology-2026-10-29/),
[`results/kvm-entry-2026-10-29/`](results/kvm-entry-2026-10-29/), and
[`results/vcpu-qmp-smoke-2026-10-29/`](results/vcpu-qmp-smoke-2026-10-29/)
artifacts, plus the [`results/kvm-cpu-model-smoke-2026-10-29/`](results/kvm-cpu-model-smoke-2026-10-29/) CPU-model comparison.

On 2026-10-30, the existing two-clone KVM isolation probe and the dedicated
LAPIC TPR mutation/isolation probe succeeded on the same reported QEMU/Linux
versions. They verified clone resume, RAM/disk isolation, identity separation,
reboot and process-kill survival; separate live register captures also passed
for one and two vCPUs. This shows guest entry and these targeted state probes
work on this host; it does not explain the earlier hardware error or establish
complete CPU/device semantics. Raw measurements:
[`results/kvm-recovery-2026-10-30/`](results/kvm-recovery-2026-10-30/).

The optional register-state check uses HMP `info registers -a`, checks for
exactly the configured CPU index set, and stores GPRs under keys such as
`CPU#0:RAX` and `CPU#1:RAX`. Live KVM evidence for both vCPU indexes is now
recorded above; the QMP/TCG smoke remains interface validation only.

Synthetic probe and baseline startup now resolve the module release from
`modinfo` and reject any Linux x86 bzImage whose embedded boot-protocol
release does not match. This runs before KSM changes, output creation, or
QEMU launch; `--kernel PATH` supplies one explicit candidate. A mismatched
`7.3.8-arch1-1` image with `6.18.68-1-lts` modules failed before guest ready,
then the default selector chose the matching LTS image and a two-clone probe
passed. The selected image description and hash are in the result. Evidence:
[`kernel selection smoke`](results/2026-12-24/kernel-selection-smoke/README.md)
and [retained mismatch](results/2026-12-24/sibling-timer-isolation/attempt-001/failure.json).

Probe, baseline, and persistent clone-start commands now use one shared check
for QMP and serial socket path lengths (plus optional login sockets in the
probe) before enabling KSM or creating guest/disk artifacts. An overlong probe
output path returned the measured 161-byte path, the Linux limit of 107 bytes,
and created no output directory.

## Completion criterion

The prototype's main COW and isolation mechanisms are implemented and
experimentally demonstrated. The research question is not “complete” as a
universal claim: KSM, whole-host memory overhead, broader guest/device
semantics, and long-run scale require additional hosts, permissions, or test
profiles. Keep those gaps visible rather than treating them as code defects or
inventing measurements.

For a complete beginner-to-technical explanation, read
[`explanation.md`](explanation.md). For the system map, read
[`architecture.md`](architecture.md).

- 2026-10-30 RTC alarm repeat: the running controls again delivered alarms, and both paused trials again missed. The output now records the same late RTC time and no pending alarm; the QEMU command uses the documented default host clock because it supplies no `-rtc` option. Root cause remains unknown, and `clock=vm` / `clock=rt` are unmeasured. See `results/kvm-recovery-2026-10-30/rtc-alarm-pause-repeat.json`.
- RTC clock comparison: the probe now accepts documented QEMU `host`, `rt`, or `vm` clock selection only for `--rtc-alarm` runs, applies it consistently to the conventional baseline/template/restored clones, and records it in JSON. On the tested QEMU 11.1.2 / Linux 7.2.11 host, running control alarms fired for all three settings; alarms during QMP stop missed with host/rt and fired after resume with vm. One sample per mode only; see `docs/rtc-clock-experiment.md` and `results/kvm-recovery-2026-10-30/rtc-clock-comparison.json`.
- Memory-map estimates: the existing `/proc/PID/smaps` command now derives rounded page counts using `getconf PAGESIZE`. A controlled two-process MAP_PRIVATE smoke reports the expected 1,920 shared and 128 private-dirty pages out of an 8 MiB resident mapping. The output explicitly distinguishes smaps classifications from exact guest-physical page ownership. See `docs/memory-map.md` and `results/memory-map-smoke.json`.
- COW page estimates now appear in QEMU probe snapshots as well as `densevm memory-map`. In a fresh two-clone 32 MiB-region divergence run, A gained an estimated 8,208 private-dirty pages and B gained 52. The existing `densevm stats` summary still accepts the expanded record. See `docs/memory-map.md` and the two `page-estimates-cow*` results.
- `densevm memory-map clone ID --state-dir DIR` now resolves persistent clone metadata to a live QEMU PID and RAM file, with process fingerprint checks around the sample. A live QEMU lookup smoke used a synthesized registry record and paused QEMU; it verifies command-path resolution only. See `docs/memory-map.md` and `results/memory-map-live-qemu-smoke.json`.
- RTC clock-mode experiment now has two sequential samples per mode with identical results on this host; host and `rt` missed after pause, `vm` delivered after resume. Cross-version and guest-profile behavior remains unmeasured. Raw repeats are saved beside the first three mode records in `results/kvm-recovery-2026-10-30/`.

- Persistent clone memory-map command now has a live test using two actual DenseVM-managed clones from one template generation. Each resolved to its own QEMU PID and the same RAM file; `/proc/smaps` classified 3,515 pages as shared in each process. Private/private-dirty estimates were 1,501/1,395 pages in A and 260/260 in B. Both clones were stopped cleanly. This confirms persistent registry integration and reported sharing classifications, not exact page identity or host-wide physical savings. See `docs/memory-map.md` and `results/kvm-recovery-2026-10-30/memory-map-persistent-comparison.json`.

- The persistent template-tree runner now captures RAM-map reports by clone ID and verifies the reported identity/generation against each started clone. A live two-clone rerun reported 3,598 smaps-shared pages per process from the common RAM file; both processes were distinct and stopped cleanly. The runner's Python tests and all Rust tests pass. Reproduction commands and limitations: `docs/memory-map.md`; raw result: `results/kvm-recovery-2026-10-30/persistent-tree-memory-map-by-id.json`.

- `template gc-plan` now shares the template-tree publication/recovery flock and fails immediately if another cooperating operation is active. Unit coverage and a live Python-lock/Rust-planner check passed. It may create a mode-0600 lock file in the catalog root; external writers are not coordinated. This is read/report synchronization, not deletion.

- Added explicit leaf-only template generation collection. `densevm template gc ... --apply` recomputes the verified reachability plan, coordinates with clone starts, and removes only the candidate's RAM/state/disk files and manifest. Logs, unknown entries, parent backing files, and the generation directory are preserved. It requires one invocation per leaf. No automatic collection was run against project data; power-loss durability and external QEMU references remain unresolved.

- A disposable CLI GC run assembled a one-leaf catalog from hard-linked copies of real generated artifacts. The explicit command removed only four links in the scratch catalog; source artifacts and parent-disk hash remained unchanged, and logs/result files survived. Raw output: `results/kvm-recovery-2026-10-30/template-gc-cli-smoke.json`.

- Persistent clone disk inspection now resolves overlay paths by clone ID and refuses paths outside the clone directory. A two-clone stopped sample returned separate 200,704-byte overlays, each with 64 MiB virtual capacity and the common parent chain. This does not measure storage divergence; see `docs/disk-inspection.md` and `results/kvm-recovery-2026-10-30/persistent-clone-disk-inspect.json`.

- Persistent clone NIC identity gating now keeps the restored clone network-disconnected until the guest receives fresh entropy and machine identity. It then adds a unique-MAC virtio NIC with QMP and verifies both QMP and guest reports. A live two-clone run passed on QEMU 11.1.2; arbitrary DHCP clients and external network backends remain unverified. See `docs/clone-network-identity.md` and `results/kvm-recovery-2026-10-30/persistent-nic-identity-gating.json`.

- The persistent-tree experiment now stops one clone while siblings remain live, verifies the stopped PID is gone, and reads sibling RAM/disk markers after the stop. A live two-clone run passed; both clones were later stopped with no leftover QEMU PIDs. See `docs/clone-lifecycle.md` and `results/kvm-recovery-2026-10-30/persistent-sibling-stop.json`.

- Repeated the persistent identity/isolation run with eight clones (2 GiB total configured guest RAM). All MACs and machine IDs were unique. Clone 1 dirtied 100% of its 32 MiB test region; aggregate process PSS rose from 305,209 to 338,986 KiB. Stopping clone 1 left all seven siblings responsive; cleanup left no QEMU processes. This is process PSS, excludes KVM/kernel memory, and has no matched baseline. See `results/kvm-recovery-2026-10-30/persistent-eight-sibling-stop.json`.

- Ran all-clone divergence points at 0/5/10/25/50/100% of the 32 MiB test region using the persistent identity-gated startup. Aggregate QEMU PSS increased by 0.8/15.6/28.6/66.9/130.7/259.5 MiB; template RAM mapping `Private_Dirty` increased by 0.1/12.7/25.9/64.4/128.6/256.8 MiB. At every point, all seven siblings answered after clone 1 stopped. These are single sequential samples and exclude kernel/KVM memory. See `docs/divergence.md` and `results/kvm-recovery-2026-10-30/persistent-divergence-sweep/`.

- Corrected cgroup sweep: the initial cgroup pass had created its template outside the measured scope, so it did not include template cache charges. Rebuilt seed, template, and clones together inside the 3 GiB scope. Cgroup `memory.current` grew 1.6–261.9 MiB from clone start to post-divergence, with about 583 MiB of shared template file cache included. At full 32 MiB-per-clone divergence, cgroup usage was 1,167.7 MiB versus 1,583.6 MiB for a separate conventional eight-VM baseline. These are single, sequential one-host samples with different cache conditions. See `docs/cgroup-memory-accounting.md`, `results/kvm-recovery-2026-10-30/persistent-cgroup-divergence-sweep-fullscope/`, and `baseline-cgroup-eight.json`.

- Added optional cgroup `memory.peak` and `memory.events` telemetry to conventional baseline and persistent-clone stage samples. The persistent summary preserves stage counters and computes an event delta only when both endpoint samples contain the same complete counter set. A live two-VM 3 GiB-scope baseline reported 427,380,736-byte `memory.current`/`memory.peak` and zero memory-limit/OOM events. See `docs/cgroup-memory-accounting.md` and `results/kvm-recovery-2026-10-30/cgroup-pressure-telemetry-baseline-2/`.

- Exercised the persistent stage sampler in a live eight-clone all-diverged run under a 2 GiB cap. Current usage rose from 948,772,864 to 1,224,478,720 bytes; the cgroup peak reached 1,226,051,584 bytes after clone 1 stopped. All memory event deltas were zero, and the seven survivors returned their own RAM/disk markers. See `docs/cgroup-memory-accounting.md` and `results/kvm-recovery-2026-10-30/persistent-cgroup-pressure-eight/`.

- Added structured per-vCPU CR0/CR2/CR3/CR4/EFER snapshots to the opt-in QMP register probe. A live two-vCPU clone test captured all five registers for CPU 0 and CPU 1 in both clones and passed existing GPR/GS and TPR-isolation checks. This records state but does not prove independent control-register writes. See `docs/vcpu-register-state.md` and `results/kvm-recovery-2026-10-30/vcpu-control-register-state-2vcpu.json`.
- A two-vCPU `IA32_TSC_AUX` probe passed for both clones and both vCPUs: each
  side wrote a distinct value, observed the sibling keep its prior value, then
  restored the original 0/1 values. Other MSR writes remain unknown. Evidence:
  `results/2026-11-01/tsc-aux-state-isolation-two-clones.md`.

- After a `/tmp` attempt hit the tmpfs per-user quota despite passing `df`
  preflight, the post-refactor two-clone 128 MiB probe passed three sequential
  runs on ext4. All three passed identity, DHCP, RAM/disk isolation,
  template-integrity, and sibling-survival checks. Median clone PSS was
  137,058 KiB before and 169,813 KiB after an A-only write. Full repeated
  measurements are in `results/2026-12-26/configurable-ram/README.md`; the
  failed `/tmp` run confirms `df` alone cannot prevent quota failures. Its
  evidence and retained scratch artifact list are in
  `results/2026-12-26/configurable-ram/post-launch-config-quota-failure.json`.

- The Rust disk preflight now parses the caller's mount table and refuses
  output on known quota-enabled filesystems because remaining per-user quota
  cannot be measured. Mount selection, escaped mount paths, and the refusal
  decision have unit coverage. A live probe on `/tmp` returned the quota error
  before creating output or launching QEMU; see
  `results/2026-12-26/configurable-ram/quota-preflight-refusal.json`. Quota-free
  filesystems can still fill later or be affected by concurrent writers.

- Repeated the current-build eight-clone RAM COW divergence sweep twice at
  each A-only write level (0/5/10/25/50/100% of a 32 MiB test region), with
  KSM off and guest OOM skipped. All twelve runs passed the guest RAM/disk,
  template-integrity, identity, and sibling-survival checks. Median clone PSS
  deltas were 148, 1,792, 3,416.5, 8,364, 16,564, and 32,971.5 KiB; median
  clone A `Private_Dirty` deltas were 88, 1,754, 3,366, 8,300, 16,510, and
  32,916 KiB. The plotted min–max ranges are only two sequential observations,
  not confidence intervals, and PSS excludes KVM/kernel memory. Raw compact
  summaries and reproduction commands are in
  `results/2026-12-26/eight-clone-current/README.md`.

- Repeated the conventional-baseline versus template-clone comparison twice
  at 2, 4, 8, 16, and 32 guests with 128 MiB per guest, KSM off, and zero requested
  RAM divergence. Median aggregate QEMU process PSS ranged from 344,267.5 KiB
  for two conventional guests versus 112,223 KiB for clones to 2,634,259 KiB
  versus 602,619.5 KiB at sixteen guests, and 5,252,225.5 versus 1,161,081.5
  KiB at thirty-two. The before-divergence process-PSS ratio rose from 3.07×
  to 4.52×. Clone resume excludes template preparation;
  KVM/kernel memory is not included. The disk isolation workload deliberately
  writes a full 64 MiB region, so overlay allocation is not an idle-storage
  comparison. See `results/2026-12-26/density-repeat-recovered/README.md` and
  the generated `density-summary.csv`.

- Repeated the 16-clone 128 MiB baseline-versus-template probe twice inside
  fresh delegated cgroup-v2 scopes. Median `memory.current` was 2,734,350,336
  bytes at ordinary-VM readiness and 762,462,208 bytes at clone readiness;
  clone `anon`, `file`, `kernel`, and `sec_pagetables` medians were
  584,945,664, 147,755,008, 28,049,408, and 3,440,640 bytes. Both scopes
  recorded zero OOM/max events. `memory.peak` is a cgroup-lifetime high-water
  mark, and cache charge differs between phases. This remains one-host,
  cgroup-scoped evidence, not complete host-memory accounting. Raw results:
  `results/2026-12-26/cgroup-density-16/README.md`.

- A 32-clone 128 MiB cgroup-v2 probe passed once after the host showed
  7,044,144 KiB available against a 6,160,384 KiB runner threshold. Cgroup
  `memory.current` was 5,445,316,608 bytes for the ordinary baseline and
  1,377,800,192 bytes for clones; process PSS was 5,249,493 and 1,161,167 KiB.
  `memory.events` max/OOM counters stayed zero. The headroom margin was about
  864 MiB, so this result remains a single sample. Scoped charges are not a
  host-capacity claim. See `results/2026-12-26/cgroup-density-32/README.md`.

- Added and ran an independent qcow2 block-layer COW experiment using QEMU
  11.1.4 `qemu-img`/`qemu-io`. Across 0/1/5/10/25/50/100% writes to A's
  64 MiB overlay, A's allocation grew from 200,704 to 67,379,200 bytes; B
  stayed at 200,704 bytes. Readback confirmed A's private prefix, A's
  unchanged backing suffix, B's original data, and an unchanged base SHA-256.
  This isolates overlay allocation from the VM probe's full-disk validation
  write, but is not guest-device evidence. Details and raw JSON:
  `results/2026-12-26/disk-cow-controlled/README.md`.

- Extended the qcow2 probe with sparse 4 KiB writes distributed across selected
  64 KiB clusters. At 100% cluster coverage, 4 MiB of sectors were written
  while A allocated 67,379,200 bytes; B remained at 200,704 bytes and the base
  hash stayed unchanged. This exposes cluster-level allocation amplification
  for this layout, not a universal write-to-storage ratio. The probe unit tests,
  a fresh 1 MiB QEMU smoke run, and the pushed GitHub workflow passed. Results
  and reproduction: `results/2026-12-26/disk-cow-controlled/README.md`.

- Repeated the RTC pause diagnostic on QEMU 11.1.4/Linux 6.18.68-1-lts: three
  trials each for `host`, `rt`, and `vm` clocks. All host/rt paused clones
  crossed their guest alarm deadline without observed alarm delivery; all vm
  paused clones delivered after resume. The running sibling delivered and
  answered PONG in every trial; RAM/disk isolation and template integrity also
  passed in all nine. The exact host/rt event-loss point remains unknown. The
  repeat harness now accepts a quota-free `--scratch-root` and retains failure
  JSON/artifacts for diagnosis. See `docs/rtc-clock-experiment.md` and
  `results/2026-12-26/rtc-pause-current/README.md`.

- Extended the sibling-timer probe's guest `LOCAL-TIMER-INTERRUPTS` response
  with per-CPU `LOC` counts while preserving the aggregate count. In six
  current-build trials, the running sibling's CPU 0 `LOC` counter increased by
  259–266 over the approximately 1.2-second pause interval, alongside 120–121
  timerfd expirations. RAM/disk isolation, QMP states, and PONG responsiveness
  passed. This records guest-visible local-timer counters; exact APIC pending
  state and paused-guest interrupt delivery remain unmeasured. Evidence:
  `results/2026-12-26/sibling-timer-percpu-current/README.md`.

- Repeated the QMP keyboard/i8042 isolation probe on QEMU 11.1.4. A running
  `send-key` changed only A's guest counter (9→10); B stayed at 9. A send while
  both guests were paused showed no LAPIC IRR/ISR entry and neither guest
  counter changed after resume. The paused event may be dropped or held outside
  sampled state, so queued-interrupt behavior remains UNKNOWN. Raw evidence:
  `results/2026-12-26/keyboard-irq-current/README.md`.

- Ran the sibling timer isolation sweep with two vCPUs per clone. Across all
  six directional trials, the running sibling accumulated 120–121 timerfd
  expirations and 261–276 aggregate `LOC` interrupts; both per-CPU counters
  were retained, and the sibling answered `PONG`. The per-CPU split differed
  by clone in this sample, so it is recorded without a scheduling explanation.
  Exact APIC timing and paused-guest pending state remain unknown. Evidence:
  `results/2026-12-26/sibling-timer-percpu-2vcpu/README.md`.

- Expanded the cgroup probe CSV to expose additional `memory.stat` kernel
  subfields (`kernel_stack`, `pagetables`, `percpu`, slab subdivisions,
  `sock`, and `vmalloc`) and regenerated the 16-clone repeated summary from
  its two raw runs. Missing fields remain blank and overlapping counters are
  documented as non-additive. The raw JSON already preserves all fields
  supplied by the kernel; complete host-kernel accounting remains outside the
  cgroup scope. The cgroup unit suite passes; details:
  `results/2026-12-26/cgroup-density-16/README.md`.
