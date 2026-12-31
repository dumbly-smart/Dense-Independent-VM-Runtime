# DenseVM project status

**Status date:** 2027-01-01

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
- Density repeat (two sequential samples per count, 128 MiB guests, KSM off):
  median aggregate QEMU-process PSS at 32 guests was 5,252,225.5 KiB for
  ordinary guests versus 1,161,081.5 KiB for clones before divergence.
  Process PSS excludes KVM/kernel memory. See
  [density repeat](results/2026-12-26/density-repeat-recovered/README.md).
- 16-guest cgroup repeat (two samples): median `memory.current` was
  2,734,350,336 bytes at ordinary-VM readiness and 762,462,208 bytes at clone
  readiness, scoped to fresh cgroup-v2 children on one host. See
  [16-clone cgroup repeat](results/2026-12-26/cgroup-density-16/README.md).
- 32-guest cgroup sample (single run): `memory.current` was 5,445,316,608 bytes
  for ordinary guests and 1,377,800,192 bytes for clones before divergence,
  with zero max/OOM events. See
  [32-clone cgroup sample](results/2026-12-26/cgroup-density-32/README.md).
- Controlled qcow2 COW probe: writing 100% of A's 64 MiB overlay grew A's
  allocation from 200,704 to 67,379,200 bytes while B stayed at 200,704 bytes,
  and the base hash was unchanged. See
  [disk COW probe](results/2026-12-26/disk-cow-controlled/README.md).
- Unique MAC, machine-id, hostname, vmgenid, entropy preparation, and tested
  Alpine OpenSSH/DHCP client identity flows are implemented and measured.
- A Debian 13 identity profile (three probes of `debian-3`, 2026-12-30) verified
  DHCP option 61 and the SSH host keys sshd offers over guest loopback, with six
  distinct fingerprints across two clones per run. See
  [`results/2026-12-30/debian13-identity-profile/`](results/2026-12-30/debian13-identity-profile/README.md).
  The Debian 13 exit-code repeat is in
  [`results/2026-12-30/debian13-exit-code-repeat/`](results/2026-12-30/debian13-exit-code-repeat/README.md).
- The final-code live KVM suite passed 11 of 11 tests, with no leftover QEMU and
  KSM `run` 0. See [`results/2026-12-31/live-suite-final/`](results/2026-12-31/live-suite-final/README.md).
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
  allocations outside the cgroup remain outside the reported totals. The
  host-memory sampler completed 12/12 probes on 2026-12-31, covering 8- and
  16-VM baseline and clone windows. Its idle-derived detection limit was
  57,606 kB; 8 of 24 measured deltas exceeded it. The run was on a desktop
  whose background load changed, and below-limit results are inconclusive.
  The 2027-01-01 swap-aware repeat also completed 12/12 probes; its
  186,302 kB detection limit was exceeded by four baseline windows and by no
  clone windows. It used up to 1,899,468 kB more swap than at run start and is
  not directly comparable to the RAM-only run. Neither run estimates
  VM-attributable cost or closes whole-host memory accounting. See the
  [RAM-only result](results/2026-12-31/host-memory-u/README.md) and
  [swap-aware repeat](results/2027-01-01/host-memory-swap-repeat-1/README.md).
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
- **Distribution coverage: partial, beyond Alpine and Debian 13.** Alpine 3.24.2
  (BusyBox) and Debian 13 identity profiles were tested. For Debian, the probe's
  DHCP check exercises only the agent's own dhcpcd run, so the identifier sent
  by `densevm-dhcp.service` is not observed. Other distributions' entropy,
  machine-id, DHCP, SSH, and service identity behavior remain unknown. See
  [`docs/debian-guest.md`](docs/debian-guest.md) for the Debian scope.
- **Power-loss durability: crash-simulated only.** The only evidence is the
  publisher's dm-flakey write-drop trials, which drop writes at the block layer
  under ext4. Twenty of 20 normal trials had zero violations, and 20 of 20 trials
  with fsync removed from a copy lost data. See
  [`results/2026-12-26/publisher-write-drop/`](results/2026-12-26/publisher-write-drop/README.md).
  Real power loss is untested. The durability test file
  (`experiments/durability/test_write_drop_trials.py`, commit `757a89a`) covers the
  checker, not the hardware.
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
- **Maximum density: unknown.** 32 clones at 128 MiB each ran on this host
  (process-PSS repeats and cgroup samples). Earlier 32-clone requests were
  refused by the memory preflight when less RAM was available. The template
  restore probe and report tooling now accept counts up to 40 subject to RAM
  preflight, though counts above 32 remain unmeasured; larger guests and the
  maximum were not measured. Do not extrapolate from configured guest RAM.
  A 33-clone attempt at 64 MiB passed preflight but its first VM timed out
  before `READY`; it produced no density measurements. See
  [`density-33-64`](results/2027-01-01/density-33-64/README.md).

## Completion criterion

The prototype's main COW and isolation mechanisms are implemented and
experimentally demonstrated. The research question is not “complete” as a
universal claim: general KSM benefit, whole-host memory overhead, broader
guest/device semantics, and maximum density require additional hosts,
permissions, or test profiles. Keep those gaps visible rather than treating
them as code defects or inventing measurements.

As of 2027-01-01, the planned Debian, CI, final-code live-suite, and host-memory
sampler tasks are committed. Both host-memory runs completed, including a
swap-aware repeat; they remain inconclusive for VM-attributable whole-host
cost. This is a close-out of the planned work, not a universal completion
claim: the limits above stay open.

For a complete beginner-to-technical explanation, read
[`explanation.md`](explanation.md). For the system map, read
[`architecture.md`](architecture.md).
