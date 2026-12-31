# Remaining research execution record

Plan: `docs/superpowers/plans/2026-10-22-densevm-remaining-research.md`.

## 2026-10-22

- Working branch: `research/remaining-runtime`; existing untracked plan retained.
- Graph discovery: graft inspected current APIs and probe callers. Codebase-memory MCP has no project indexed for this checkout, so exact source reads supplement graft.
- Initial baseline suite: 8 tests passed, 1 hardware integration test ignored.
- Fresh unmodified probe on QEMU 11.1.2 / Linux 7.2.11 passed RAM/disk isolation, identity checks, and explicit parking. Artifacts: `/tmp/densevm-20261022-initial`.
- Part 1: `doctor` reports kernel/page/tick settings, KVM accessibility, QMP migration capabilities, memory backend properties, machine compatibility, and KSM availability. Probe metadata includes the report and verifies KVM is actually enabled. Unsupported template mechanisms fail before guest setup.
- Ruling: implement in this checkout on a research branch, preserving the supplied workspace and using small commits. No extra worktree is required by the user's request.
- Ruling: a missing guest image is an integration prerequisite, not permission to claim ordinary-distribution validation from the synthetic guest.
- Part 2: replaced deterministic clone identities with host-kernel random IDs/MACs and a private entropy payload. Guest credits and force-reseeds its CRNG before NIC hotplug. New host tests passed; a three-clone live run including parking and all-clone RAM/disk isolation passed. General userspace identity/key rotation remains an integration task.
- Part 3: added all-clone random divergence, matching all-live-clone memory snapshots, and `stats` with strict missing-data checks. An eight-clone 25%-of-32-MiB-buffer divergence run, parking, and all-clone RAM/disk/identity checks passed. The 32 MiB buffer is one eighth of configured guest RAM; full-guest divergence remains a distinct experiment.
- Part 4: KSM restore tests and a live SIGTERM test passed. The live test confirmed the supervisor reaped its QEMU child. Positive KSM experiments are blocked by host sysfs permissions; an attempted opt-in run failed with permission denied and `run` remained 0.
- Part 5: all six eight-clone divergence points completed successfully; raw JSON, a summary, and a matplotlib graph are saved. Process PSS grew from 316 MiB to 575 MiB while every clone independently dirtied its 32 MiB buffer; conventional process PSS was roughly 1.5 GiB. Full template cache residency is reported separately.
- Part 6: a checksum-verified Alpine 3.24.2 ext4 guest now boots BusyBox init, syslogd, crond, and getty, with an observed login prompt. Two restored clones passed RAM, filesystem, random-identity, process-kill, and parking checks. A fragmented-serial regression test caught and fixed a host prompt-reader bug. SSH and DHCP are absent in this profile.
- Correction: direct `debugfs` inspection found that the first rootless Alpine build preserved host UID 1000 for root-owned files. Preparation now uses fakeroot and verifies root ownership inside ext4. The original run is retained with this limitation disclosed; corrected-fixture results are saved separately.
- Part 7: added a six-guest Alpine range (one client plus five targets) on a loopback multicast Ethernet segment with static unique guest IPs. The fresh 2026-10-24 run verified all-target UDP connectivity before and after killing T1's QEMU, per-clone RAM and disk isolation, process separation, unique identities, reboot shutdown of T1 while its sibling remained responsive, and parking/resume. It measured 1,214,875 KiB summed baseline PSS versus 272,865 KiB clone PSS before the experiment's 32 MiB-per-clone divergence writes and 469,747 KiB after. These are process PSS values, not complete host physical-memory totals. See `results/2026-10-24/README.md` and the raw JSON there. A real restore failure exposed serialized slirp state; source and clone network backends now match.
- Measurement correction: current clone creation timing includes overlay creation and identity preparation. Baselines also receive identity preparation. Guest KSM eligibility is now explicitly disabled unless `--ksm` is requested, independent of the host's global scanner setting.
- Part 8a: added a bounded in-guest CPU-burn workload and matched one-second `/proc/<pid>/stat` sampling for conventional baseline and templated clones. The two-VM live run measured 101–102% of one host core per busy QEMU process versus 2–3 idle ticks, and retained RAM/disk/process-kill isolation. Raw data: `results/2026-10-24/active-cpu-2.json`. This demonstrates CPU time is still consumed independently by each guest; it does not claim instruction deduplication.
- Part 8b: the range now sends a bounded 64 × 1 KiB UDP request burst and records replies, loss, duration, request rate, payload goodput, and responder identity. One six-guest run received all packets in 1,241 µs (51,571 requests/s; 422.5 Mbps payload) over the local QEMU multicast network. This is a short guest-to-guest diagnostic, not host NIC line rate. Raw data: `results/2026-10-24/security-range-6-network.json`.
- Part 8c: added a prepared-ext4 guest workload that times 16 × 4 KiB file writes, syncing each write, and reports numeric mean/p50/p95 microseconds. One matched two-VM baseline/clone run passed RAM/disk isolation; latency varied widely, so no performance win is inferred. Raw data: `results/2026-10-24/disk-io-2.json`.
- Combined run: all three workloads completed in one six-guest Alpine range while RAM/disk/identity/process/reboot/parking/connectivity checks passed. Baseline PSS was 1,230,793 KiB; clone PSS was 276,596 KiB before 32 MiB-per-clone divergence and 473,537 KiB after. The short UDP sample had no observed loss; disk latency varied across guests. Full raw measurements: `results/2026-10-24/security-range-6-combined.json`.
- Part 4 scale evidence: an eight-guest Alpine range completed with 0% explicit test-region divergence. Configured RAM was 2 GiB; baseline process PSS was 1,623,396 KiB and clone process PSS was 348,210 KiB before test writes. All eight guests passed isolation, identity, parking, reboot, and network checks. This is process PSS, not complete host RAM, and zero divergence refers only to the 32 MiB test region. Raw data: `results/2026-10-24/security-range-8-zero.json`.
- Part 4 divergence endpoint: a separate eight-guest run dirtied the full 32 MiB test region in every clone. Clone process PSS rose from 352,801 to 615,175 KiB; RAM mapping PSS rose by 262,377 KiB, matching eight private 32 MiB deltas. All-clone isolation checks passed. This is 100% of the test region, not all guest RAM. Raw data: `results/2026-10-24/security-range-8-full-divergence.json`.
- Part 6 parking evidence: six clones accumulated zero process CPU ticks during a one-second QMP-paused interval, resumed via QMP in 6 ms total, and all guests responded after resume. Repeated two-clone samples record timerfd, aggregate local timer interrupts, and RTC epoch around pause/resume; post-resume reads do not isolate events delivered during the pause. Four RTC alarm runs verified running alarms and observed all eight paused alarms miss; timeout diagnostics show the alarm remained enabled but no event was pending after guest RTC time passed it. Raw data: `results/2026-10-24/parking-6.json`, `parking-clock-devices-2-run1.json` / `parking-clock-devices-2-run2.json`, and the four `rtc-alarm-pause-2*.json` records.
- Part 4 disk lifecycle: extracted qcow2 chain validation and added tests rejecting stale backing paths, unexpected overlay names, and malformed chains. A live two-clone KVM probe still created and verified real qcow2 overlays successfully.
- Part 6 failure handling: pause and resume now return an immediate QMP-state error when the requested state transition did not occur. Scripted-QMP tests cover failed stop and failed resume states, and a child-process test confirms dropping a VM reaps only its own child. The full suite passed and a live two-clone synthetic KVM parking probe passed. Timerfd and local-timer counts plus the RTC epoch are recorded before pause and after resume; exact delivery timing during the pause and RTC alarm behavior remain unknown.
- Part 6 guest OOM isolation: a bounded synthetic guest probe maps and faults 8 × 64 MiB anonymous regions in worker processes inside each 256 MiB guest. The guest kernel OOM killer terminated six workers (`/proc/vmstat` `oom_kill` delta 6); both clone guests stayed responsive and the probe passed. Workers use `MAP_NORESERVE` so the test exercises page faults rather than failing at strict commit reservation. This checks guest-kernel memory pressure and sibling survival, not host OOM behavior. Raw result: `results/2026-10-24/guest-oom-2.json`.
- Part 4 controlled divergence curve: the six-point 8-clone sweep (0/5/10/25/50/100% of a 32 MiB test buffer) passed at every point. Clone process PSS after writes rose from 466,398 KiB to 725,189 KiB; baseline process PSS was 1,614,233–1,632,528 KiB. The 100% point privatized approximately eight 32 MiB regions. The test buffer is one eighth of configured guest RAM, and PSS omits KVM and host page-table overhead. Raw records, aggregate JSON, SVG, and interpretation: `results/divergence/2026-10-24/`.
- Part 4 matched synthetic scale: 2, 4, 8, and 16 clones were run with 0% intentional test-buffer divergence. Clone PSS was 246,991 / 330,214 / 466,398 / 751,111 KiB versus conventional baseline PSS of 415,661 / 824,455 / 1,622,634 / 3,240,424 KiB. All clone isolation checks passed. A 32-clone request was refused before QEMU launch because available RAM was below the preflight budget. This reports process PSS only; KVM and host page-table overhead remains unknown. Data: `results/scale/2026-10-24/`.
- Conventional baseline count 1 completed in 763 ms with 216,824 KiB process PSS and 229,252 KiB RSS. A templated count-1 run is inapplicable because this prototype's restore experiment requires at least two independent clones. Raw data: `results/scale/2026-10-24/conventional-baseline-1.json`.
- Part 8 guest crash isolation: a three-clone synthetic run triggered SysRq panic in one guest. The serial console showed the kernel panic, that clone's QEMU process/QMP remained accessible, and the other clones remained responsive. Raw record: `results/isolation/2026-10-24/kernel-crash-3.json`. Ordinary distro panic/crash-dump behavior remains untested.
- Part 6 guest clock/timer behavior: across two repeated two-clone QMP pause/resume samples, guest realtime advanced 7–8 ms, `/proc/uptime` advanced 0–10 ms, and the RTC epoch advanced one second around an approximately one-second host pause. A 10 ms `CLOCK_MONOTONIC` timerfd accumulated two expirations; guest aggregate `LOC` counters advanced 18–21 between pre-pause and post-resume reads. These post-resume reads include later guest/serial activity and cannot establish when events occurred during the pause. Separate RTC alarm trials fired in running control guests but all missed after QMP pause/resume on the tested host. Raw records: `results/2026-10-24/parking-clock-devices-2-run1.json`, `parking-clock-devices-2-run2.json`, `rtc-alarm-pause-2.json`, and `rtc-alarm-pause-2-run2.json`.
- Identity safety: the optional Alpine identity-validation fixture generated inherited OpenSSH keys before template freeze. Two clones rotated them after guest CRNG reseeding; three public-key fingerprints per clone were present and unique. Each clone's BusyBox `udhcpc` sent a distinct machine-id-derived option 61, verified from the actual guest packet capture, and received a DHCP lease. The targeted run explicitly skipped only the separate guest OOM workload. Raw evidence and fixture metadata: `results/2026-10-24/identity-validation-2.json` and `identity-validation-guest-metadata.json`. This covers the tested Alpine client; other distro DHCP clients remain UNKNOWN.
- Capability reporting: added negative coverage for inaccessible `/dev/kvm`, missing `x-ignore-shared`, and unavailable KSM counters. The current read-only `densevm doctor` report is saved at `results/2026-10-24/host-capabilities.json` and records QEMU/qemu-img 11.1.2, Linux 7.2.11, 4 KiB pages, accessible KVM, supported template capabilities, and KSM `run=0`.
- Integration verification: both opt-in live Cargo tests passed on the current host: two-clone RAM/disk/OOM isolation and three-clone guest-kernel crash isolation. The two-clone test now asserts OOM and SSH-identity reporting; the three-clone test confirms panic observation, crashed QEMU/QMP survival, and sibling liveness.
- Identity gate coverage: `tests/guest_protocol.rs` compiles the guest control code and verifies identity/network setup is rejected before entropy preparation and allowed after reseeding. The live six-guest range still confirms the host attaches NICs only after each clone's identity preparation succeeds.
- Final two-clone verification: `results/2026-10-24/final-two-clone-2.json` records a successful live rerun after the identity gate change, with RAM/disk isolation, unique MAC and vmgenid values, guest OOM isolation, and sibling survival after killing clone A. Latest post-change Cargo two-clone and guest-kernel-crash runs are saved in `results/2026-10-24/final-two-clone-cargo-2.json` and `final-kernel-crash-cargo-3.json`; the owned-QEMU interruption cleanup test also passed. An earlier run writing under tmpfs `/tmp` hit a guest disk-write EIO while `/tmp` was 81% used; `qemu-img check` passed and the cause was not established. The successful reruns wrote to disk-backed `/home`, so this is recorded as a transient failure, not a diagnosed fix.
- VMGenID reaction: in the opt-in Alpine identity profile, both restored guests emitted the Linux kernel `crng reseeded due to virtual machine fork` event, with an event-count increase of one per clone over the template baseline. The check runs before DenseVM's explicit per-clone entropy injection, so this is evidence of the guest's VMGenID-triggered kernel reaction for the tested kernel. It does not establish userspace PRNG or application-secret behavior.
- Kernel memory accounting: a cgroup-v2 wrapper placed only the DenseVM probe process tree in a delegated memory-accounted cgroup. Two two-VM runs captured `memory.current` and `memory.stat` alongside PSS for the conventional baseline and clone phase. Clone `kernel` charges were about 7.8 MB and `sec_pagetables` was 400 KiB; Linux documents that this field includes KVM MMU allocations on x86. Cgroup coverage is incomplete and page-cache residency varied between runs. Raw results and interpretation: `results/2026-10-24/cgroup-memory-probe-2-run1.json`, `cgroup-memory-probe-2-run2.json`, and `cgroup-memory-summary.json`.
- vCPU register sampling: two live two-clone KVM runs assigned distinct user GS bases and seeded CPU workloads, paused each through QMP, and saved full `info registers` output. QEMU reported both requested GS-base values exactly. The first run showed four differing GPRs; the extended run showed nine. The extended run also captured `info lapic` output for both clones; those initial LAPIC dumps were identical. Both runs passed RAM/disk isolation and sibling survival. This confirms per-clone QEMU-reported register/LAPIC snapshots; TPR write isolation is measured separately below. MSR writes beyond IA32_TSC_AUX and APIC state beyond TPR remain untested. Raw data: `results/2026-10-24/vcpu-register-state-2.json` and `vcpu-register-state-lapic-2.json`; see `docs/vcpu-register-state.md`.
- Multi-vCPU restore: added `densevm probe --vcpus 1..4`, applying the selected topology to conventional baselines, the frozen template, and incoming clones; preflight RAM budget includes extra vCPU overhead. Two earlier `--vcpus 2` KVM runs passed migration restore, RAM/disk isolation, unique identities, vCPU0 register sampling, and sibling survival. Their historical HMP snapshots show `CPU#0` only; the later 2026-10-30 capture of both CPU indexes is recorded below. Evidence: `results/vcpu-multi2/result.json` and `results/vcpu-multi2-run2/result.json`.
- Remaining experiment blocker: positive KSM merge measurements require administrator permission to change the host-global `/sys/kernel/mm/ksm/run`. A fresh read-only check on 2026-11-01 recorded `run=0`, all merge counters zero, mode `0644` owned by root, an `EACCES` open failure for uid 1000, and no noninteractive sudo; no setting changed. Evidence: [`current KSM permission check`](../results/2026-11-01/ksm-permission-check.json). Other distributions' SSH and DHCP services remain outside this Alpine/BusyBox validation.
- RTC alarm semantics: four repeated two-clone QEMU 11.1.2 / Linux 7.2.11 probes each included a running control and paused trial. All eight running-control alarms fired once with `RTC_IRQF | RTC_AF` (`flags=160`); all eight alarms armed before a seven-second QMP pause missed a 20-second wait after resume. One timeout reported `alarm_IRQ: yes`, `alrm_pending: no`, and RTC time 22 seconds past the programmed alarm. RAM/disk/identity isolation and sibling survival still passed. This is limited to the tested QEMU clock configuration and synthetic guest; the exact loss point and cause remain unresolved. Raw data: the four `results/2026-10-24/rtc-alarm-pause-2*.json` records.
- LAPIC capture and TPR divergence: two initial opt-in runs captured matching LAPIC dumps. Added `--lapic-tpr-state` to write x2APIC TPR MSR 0x808 (with xAPIC MMIO fallback) in the synthetic guest. In two successful runs, A changed from TPR 0x10 to 0x11 while B remained 0x10; after B changed to 0x12, A had returned to 0x10 during continued guest execution. Both values were restored to 0x10. RAM/disk isolation and sibling survival passed. This demonstrates the tested TPR field only; other LAPIC state and pending interrupts remain **unverified**. An MMIO-only false readback and a task-priority-class attempt that blocked serial output are retained as limitations in `docs/vcpu-register-state.md`. Raw results: the `lapic-tpr-divergence-2*.json` records.
- Process-isolation reporting correction: synthetic initramfs probes now serialize `process_isolation: null` with status `not-requested`; they previously emitted a placeholder `true`. Alpine process checks now query every live clone, not only the first pair. A four-clone Alpine run observed one `/bin/sleep` in clone-000 and zero in each of the other three clones; RAM/disk isolation and sibling survival passed. Historical multi-clone Alpine results are marked partial where only the first pair was sampled. Evidence: `results/2026-10-24/process-isolation-4.json`.

## 2026-10-25

- Template-tree experiment: a stopped private clone was fully migrated with `x-ignore-shared` disabled into a fresh shared writable RAM file; QEMU then saved a compact non-RAM machine-state with `x-ignore-shared` enabled. Two descendants restored from that child template. Across repeated QEMU 11.1.2 / Linux 7.2.11 runs, both descendants read the parent's RAM/disk marker, A's writes became private (RAM-map `Private_Dirty` grew by about 33.6 MiB), and B retained the old RAM/disk markers. Runs 1-2 showed shared resident RAM pages, unique machine IDs across generations, unchanged source-template hashes, and valid qcow2 backing chains. Run 3 verified the initial v1 manifest; run 4 verified v2, whose ID content-addresses child RAM/state/disk and whose parent record hashes source RAM/state/disk. A read-only validator checks artifact hashes, parent provenance, backing-image relationship, and the v2 ID. Run 5 verified that the validator still works after atomic publication under the requested final directory. Caught failures remove staging output. A hard crash can leave a hidden `.dvm-*` directory; explicit locked recovery can list and remove recognized orphan stages, but cannot resume or finish a partially built generation. Raw evidence is under `results/template-tree/2026-10-25/`. A persistent template-tree manager remains future work.

## 2026-10-26

- Recursive template-tree experiment: the materialization tool accepts a prior generation as input. Two live runs created v3 manifests through successive parent overlays; each started with inherited RAM/disk marker 73, then A wrote 91 while B retained 73. V3 records parent artifact names and hashes. Schema v4 changes parent and qcow2 backing references to relative paths. A three-generation v4 tree was copied with its root source to a new location; Python and Rust validators and `qemu-img` verified it there, then a fresh QEMU generation booted/restored from the moved template and passed RAM COW and disk-isolation checks. Legacy v1-v3 paths and partial moves remain unsupported. Explicit orphan-stage cleanup exists, but it does not resume or complete interrupted generation publication. Persistent runtime management remains unfinished. Evidence: `results/template-tree/2026-10-26/relocation-proof.json` and `docs/template-tree.md`.
- Live runtime-clone experiment: two independent QEMU processes restored from one frozen QEMU 11.1.2 template RAM file and qcow2 base. A's writes were visible to A only; B retained its RAM/disk values; unique MAC/machine IDs and sibling survival were verified. `/proc/<pid>/smaps` showed template-file-backed shared and private pages, and the guest's 32 MiB test-region writes grew A's private mapping. Raw runs: `results/runtime-clone/2026-10-26/two-clone-cow*.json`.
- Eight-clone comparison and controlled divergence: a 0/5/10/25/50/100% sweep of clone A's 32 MiB test region passed RAM and disk isolation at every point. Aggregate clone PSS rose from about 463,000 KiB to 496,000 KiB from 0% to 100%, while conventional baseline PSS was about 1.6 GiB per run. The full template file was resident; KVM metadata and host page tables remain unknown. Storage allocation after the deliberate full-disk write is separately recorded. Results and caveats: `results/runtime-clone/2026-10-26/eight-clone-divergence-sweep-run1/`.
- Twenty-target Alpine range: 21 separate QEMU clones (20 targets plus attacker) passed RAM, disk, full-disk, unique identity/MAC, process, OOM, crash, reboot, and sibling-survival checks. The attacker reached all 20 targets before a target was killed, then reached surviving target `10.77.0.11` after target `10.77.0.10` was killed. Two guest pressure workers were OOM-killed and all VMs remained responsive. Aggregate clone process PSS was 997,844 KiB before RAM divergence versus 4,222,425 KiB for the 21-VM conventional baseline; after A dirtied 32 MiB it was 1,030,264 KiB. This was one run, output files were on tmpfs because persistent storage was nearly full, and kernel/KVM memory remains excluded. Full evidence: `results/runtime-clone/2026-10-26/alpine-twenty-target-range-run1/`.
- OOM test correction: the Alpine pressure agent now protects its coordinator while assigning pressure workers a higher OOM score, then restores the coordinator setting. The enabled-OOM 21-VM range run verified two worker kills and guest/sibling survival. This exercises guest OOM only; host OOM remains untested. Guest-agent unit tests and the full Rust/Python test suites passed.
- Eight-clone repeat sample: repeated the zero-RAM-divergence synthetic-initramfs comparison. Baseline aggregate process PSS was 1,633,637 KiB versus 1,625,501 KiB in run 1; clone PSS was 461,933 KiB versus 462,997 KiB. Baseline-to-ready time was 11.52 s versus 11.22 s, and clone resume time was 2.84 s versus 3.34 s. Only two samples exist, template RAM cache residency differed slightly, and KVM/kernel overhead remains excluded. Evidence: `results/runtime-clone/2026-10-26/eight-clone-zero-divergence-run2/`.
- Repeat eight-clone divergence sweep: repeated the six 0–100% A-only RAM-dirtied points with fresh conventional baselines. Aggregate clone PSS grew by 28,112 KiB over the sweep versus 32,983 KiB in the first sample; all twelve runs passed guest RAM and disk isolation. This is directional evidence from two sweeps, not a statistical characterization; kernel/KVM overhead remains excluded. Evidence: `results/runtime-clone/2026-10-26/eight-clone-divergence-sweep-run2/`.
- Cgroup-v2 memory sample: ran the 8-VM baseline and clone probe in a user systemd scope with `MemoryAccounting=yes` and `DENSEVM_CGROUP_PATH` set. `memory.current` was 1,956,212,736 bytes for the conventional baseline and 975,228,928 bytes for clones before divergence, about 50% lower. Cgroup file/shmem pages included the `/tmp` tmpfs experiment artifacts; uncharged KVM/external allocations may remain outside the scope. `densevm stats` now preserves baseline and before/after clone cgroup samples plus aggregate template-RAM mapping PSS and shared/private counters. Evidence: `results/runtime-clone/2026-10-26/eight-clone-cgroup-accounting-run1/`.
- Repeated cgroup scale samples at 2, 4, and 8 VMs: baseline process PSS varied by about 0.5–2.5% and clone PSS by less than 3%; clone `memory.current` differed more because tmpfs-backed `memory.stat file` charges shifted substantially between runs. The cgroup metric includes useful cache/kernel charges but is sensitive to cache residency and reclaim. Evidence: `results/runtime-clone/2026-10-26/cgroup-scaling-run1/` and `cgroup-scaling-run2/`.
- Persistent clone crash reconciliation: `densevm clone reconcile --state-dir DIR` now marks a `running` record `failed` only when its recorded PID is gone and its QMP socket is unreachable. Live or ambiguous QMP endpoints remain unchanged; new `starting` records persist launcher/QEMU PID, boot ID, and process start ticks so dead launches reconcile to `failed`; legacy starting records without those fingerprints remain unresolved. `clone stop` also records a missing QEMU as `failed`, not an intentional stop. Unit and CLI integration tests cover these cases. Details: `docs/clone-lifecycle.md`.
- Persistent lifecycle verification: `clone stop` now waits for both QMP closure and recorded QEMU PID exit; a regression test caught the short interval where QMP closed before QEMU finished exiting. A real-QEMU run verified stop and SIGKILL reconciliation. A second run started two persistent clones from a relocated, nested schema-v4 generation; both inherited RAM/disk markers, A-only writes stayed private, identities were unique, RAM-map private-dirty counters diverged, and both stopped cleanly. The repeatable `experiments/runtime-clone/persistent_tree.py` driver passed twice after the initial manual run. Evidence: `results/runtime-clone/2026-10-26/persistent-lifecycle-run1/` and `persistent-template-tree-run1/` through `persistent-template-tree-run3/`.
- Persistent runtime scale: extended `persistent_tree.py` to accept 2–32 clones, verify all guests retain inherited markers while only clone 001 changes RAM/disk, and capture per-clone start time plus before/after PSS and RAM-map counters. An eight-clone, 2 GiB configured-RAM run measured aggregate QEMU PSS increasing from 314,013 KiB to 347,220 KiB after A dirtied the 32 MiB test region; A private-dirty rose by 32,876 KiB while sibling process PSS changed by at most 294 KiB per clone. This excludes KVM/kernel memory and is one sample. All eight identities were unique, template hashes stayed unchanged, and clones stopped. Evidence: `results/runtime-clone/2026-10-26/persistent-template-tree-run4/` and `run5/`.
- Persistent all-clone divergence sweep: two eight-VM sweeps of 0/5/10/25/50/100% of each VM's 32 MiB test region passed unique RAM/disk marker checks, identity uniqueness, unchanged template hashes, and clean stops. Mean template mapping `Private_Dirty` increased from baseline by 0.3, 13.4, 26.2, 64.7, 128.9, and 257.2 MiB; at full test-region divergence, aggregate QEMU PSS increased by about 259.4 MiB. This is per-process evidence, excludes kernel/KVM state, and uses only two samples. Raw data and SVG: `results/runtime-clone/2026-10-26/persistent-divergence-sweep-run1/` and `run2/`.
- Safe persistent clone deletion: added `densevm clone delete ID --state-dir DIR`, which removes only stopped/failed per-clone state after confirming the PID is gone, QMP is unreachable, and recorded artifact paths stay within that clone directory. Unit/CLI integration checks refuse live state, reachable QMP, and escaped paths. Real-QEMU runs verified deletion after both a normal stop and SIGKILL/reconciliation; each removed only the clone overlay/record and left the shared base disk hash unchanged. Evidence: `results/runtime-clone/2026-10-26/persistent-delete-run1/` and `persistent-delete-run2/`.
- Fingerprinted startup recovery: current clone records save launcher/QEMU PIDs with Linux boot ID and `/proc` start-time ticks; QEMU identity is persisted immediately after spawn. Reconcile leaves an active launcher alone, marks abandoned starts failed only when QEMU and QMP are also absent, and detects PID reuse. Full Rust tests cover live/abandoned launchers and a reused PID. Real-QEMU start/stop and SIGKILL/reconcile/delete runs passed: `results/runtime-clone/2026-10-26/persistent-start-fingerprint-run1/` and `run2/`. Older starting records without fingerprints remain unresolved.
- Template-tree staging recovery: publication and recovery share a stable `flock`; recovery is dry-run by default and only removes directories carrying DenseVM's exact staging marker. It preserves unrecognized paths and marked stages referenced by same-user `/proc` command lines or memory maps. Unit coverage exercises dry-run, removal, active-stage preservation, and concurrent-operation refusal. This covers interrupted experiment staging only; it does not provide power-loss durability or a persistent template manager.
- Initial TCG baseline: `densevm benchmark baseline --accel tcg` runs the existing synthetic Linux guest under a separate TCG QEMU process with the `max` CPU model; KVM remains the default and uses `host`. QEMU 11.1.2 booted one and two TCG guests successfully. A single untraced two-VM sample recorded 13,543 ms to readiness and 554,488 KiB aggregate QEMU PSS, versus 2,281 ms and 421,467 KiB for KVM. This is directional only (one sample, different CPU models). Raw result JSON is under `results/tcg/2026-10-26/`.
- TCG baseline and trace work: `benchmark baseline --accel tcg` has two conventional one-VM and two-VM samples, alongside two KVM two-VM samples. Opt-in `--trace-translations` records QEMU `translate_block` events and repeated guest-PC counts; the latter are not unique-TB or retranslation counts. Isolated QEMU 11.1.2 patches expose generated block bytes and monotonic wall duration around `setjmp_gen_code`. Three duration samples measured 1.155–1.173 seconds cumulative across about 109k completed blocks (10.57–10.77 µs mean each); this is elapsed wall time, not thread CPU time, and is trace-instrumented. Durations include only successful code-generation calls; failed/restarted attempts have no duration sample. Traced guests are stopped before log parsing so JSON and raw-log counts align. A stock-QEMU run confirms the patched metrics are explicitly unavailable without the patches. Evidence and limits: `results/tcg/2026-10-26/README.md` and `docs/tcg-sharing-feasibility.md`.
- TCG phase-split trace: the tracer now records QMP-frozen offsets after guest `READY`, before active workload, and after active workload, then reports boot/readiness, idle, and active summaries. Three sequential patched-QEMU samples reconcile every phase with the raw log and aggregate counts. Boot/readiness accounted for 107,795–108,304 translation starts, the post-ready idle interval 189–517, and active CPU work 711–763. QMP pauses perturb timing, and phase boundaries are not exact guest-instruction boundaries. Evidence: `results/tcg/2026-10-27/phases1/` through `phases3/`.
- TCG trace control: three one-VM runs with the same patched QEMU binary but tracing disabled had 8,331–9,036 ms readiness and 296,296–301,462 KiB process PSS, versus 8,145–8,797 ms and 302,500–303,915 KiB in traced runs. Samples are sequential and ranges overlap; this is insufficient to claim measured overhead or benefit. Readiness is measured before QMP phase pauses, while PSS includes their post-ready effects and trace output. Controls: `results/tcg/2026-10-27/untraced1/` through `untraced3/`.
- Stock-QEMU phase fallback: system QEMU 11.1.2 recorded 107,551 boot/readiness, 188 idle, and 883 active-workload translation events. Independent raw-log recounts matched each phase; patched code-size and duration metrics stayed unavailable. Evidence: `results/tcg/2026-10-27/stockphase1/`.
- 2026-10-29 vCPU topology validation: the restore probe now runs QMP `query-cpus-fast` for every clone, rejects a missing, duplicate, non-contiguous, or wrong-count CPU index set, and records the indexes per clone. The parser test and full Rust suite pass. A paused two-vCPU TCG smoke process returned indexes `[0, 1]` on QEMU 11.1.2, confirming the local QMP interface and schema; it does not validate KVM restore. The live KVM rerun failed before template creation while booting its first conventional baseline VM: `baseline-000.qemu.log` reports `KVM: entry failed, hardware error 0x0`. `densevm doctor` could open `/dev/kvm`, but does not test guest execution. No post-change KVM topology result is claimed. Evidence: `results/vcpu-qmp-smoke-2026-10-29/` and `results/vcpu-topology-2026-10-29/`.
- 2026-10-29 multi-vCPU register capture: previous `info registers` output covered only CPU#0. The probe now requests HMP `info registers -a`, validates a complete contiguous CPU header set, and namespaces GPRs as `CPU#N:REG`. A paused two-vCPU TCG process returned separate CPU#0 and CPU#1 blocks, saved verbatim in the QMP smoke result. Unit tests preserve and validate separate blocks. The KVM probe has not reached this path because its conventional baseline hit the documented KVM entry failure, so no post-change KVM architectural-state result is claimed.
- 2026-10-29 KVM diagnosis follow-up: a separate one-vCPU conventional baseline, run with a short Unix-socket path after the first attempt hit the socket path-length limit, also failed before `READY` with `KVM: entry failed, hardware error 0x0`. The two-vCPU probe baseline had failed with the same message. This makes the current KVM execution failure independent of vCPU count in these two attempts, but does not identify a cause. The `densevm doctor` device-open check remains insufficient to diagnose guest-entry failure. Evidence: `results/kvm-entry-2026-10-29/` and `results/vcpu-topology-2026-10-29/`.
- 2026-10-29 CPU-model comparison: a one-vCPU conventional guest using `-cpu qemu64` and the same prepared guest kernel/initramfs also failed before serial output with `KVM: entry failed, hardware error 0x0`. This rules out only the narrow hypothesis that the observed KVM entry failure requires `-cpu host`; the underlying cause remains unknown. Raw QEMU stderr and exact arguments: `results/kvm-cpu-model-smoke-2026-10-29/`.
- 2026-10-30 register-state follow-up: the opt-in one-vCPU register probe passed on QEMU 11.1.2 / Linux 7.2.11. A two-vCPU attempt revealed the capture gate was checking CPU 0's CPL while CPU 1 was in userspace. The gate now selects the userspace CPU whose GS base matches the guest workload. A repeated two-vCPU KVM probe passed, reporting indexes `[0, 1]` and differing GPR snapshots for each index in both clones. This verifies sampled GPR separation and the user GS base only; it does not cover other MSRs/APIC state or prove all architectural state. Both the initial failure and successful result are in `results/kvm-recovery-2026-10-30/`.
- 2026-10-30 LAPIC TPR follow-up: the dedicated ignored two-clone KVM test passed on QEMU 11.1.2 / Linux 7.2.11-arch1-1. A changed its TPR from `0x10` to `0x11` while B remained at `0x10`; B then changed to `0x12` while A read `0x10`; both returned to `0x10`. RAM/disk isolation and B survival after A was killed also passed. This is one-vCPU evidence for the x2APIC TPR field only. Other APIC state, pending interrupts, and interrupt timing remain unverified. Raw result: `results/kvm-recovery-2026-10-30/lapic-tpr-isolation.json`.
- The LAPIC TPR integration test now launches two-vCPU guests and asserts the topology. The first run on the same host verified A's CPU 0 TPR changed to `0x11` while B stayed at `0x10`, followed by B changing to `0x12` while A read `0x10`; both were restored. That run did not inspect CPU 1's TPR. The raw result is `results/kvm-recovery-2026-10-30/lapic-tpr-isolation-2vcpu.json`.
- The probe now uses QMP's `human-monitor-command` `cpu-index` argument to inspect each vCPU's LAPIC, and the synthetic guest accepts a CPU index for x2APIC MSR writes. A fresh two-clone/two-vCPU run verified the TPR isolation sequence separately on CPU 0 and CPU 1, restoring both clones' original values on each CPU. This does not cover other APIC registers or pending interrupt state. Raw result: `results/kvm-recovery-2026-10-30/lapic-tpr-per-vcpu.json`.
- 2026-10-30 cgroup memory follow-up: the two-clone KVM probe ran inside an existing delegated cgroup. Baseline `memory.current` was 416,010,240 bytes with 412,170 KiB aggregate QEMU PSS; clone `memory.current` before divergence was 356,093,952 bytes with 108,884 KiB aggregate PSS. `memory.stat` showed 3,551,232/7,684,096-byte baseline/clone `kernel` charges and 405,504/409,600-byte `sec_pagetables` charges. The cgroup includes file-cache charges; this one run is not a complete host-memory measurement. Artifacts and command: `results/kvm-recovery-2026-10-30/cg/`.
- A matched run dirtied 100% of the 32 MiB probe region in clone A. A's template mapping `Private_Dirty` increased 32,864 KiB and PSS increased 32,813 KiB; B increased 16 KiB and 181 KiB. Cgroup `memory.current` rose 28,975,104 bytes and `sec_pagetables` 45,056 bytes. This is not 100% of guest RAM, and remains a single sequential sample. Raw record and command: `results/kvm-recovery-2026-10-30/cg100/`.
- 2026-10-30 KVM recovery sample: the existing ignored two-clone isolation test passed on QEMU 11.1.2 / Linux 7.2.11-arch1-1. Both 256 MiB clones resumed from shared template RAM; A-only RAM/disk changes remained isolated, unique MAC/machine IDs were verified, and B survived A's reboot and process kill. Conventional two-VM PSS was 414,602 KiB; clone aggregate PSS was 247,816 KiB before and 280,626 KiB after A's 32 MiB divergence. Process PSS excludes KVM/kernel memory; one small synthetic-guest sample only. The successful run does not identify why 2026-10-29 attempts failed. Raw JSON and analysis: `results/kvm-recovery-2026-10-30/`.
- 2026-10-29 template-tree validation: added `densevm validate template-tree ROOT`, an opt-in full artifact integrity walk. It validates every discovered generation with the existing manifest validator, records per-generation errors, reports duplicate generation IDs, distinguishes empty trees, and exits nonzero after printing the report when validation fails. Valid and modified schema-v3 trees, empty and duplicate-ID catalogs, CLI exit behavior, and v4 relocation are covered. Hashing can read large parent RAM images; this is an audit command, not a persistent manager or a lock against concurrent mutation.
- 2026-10-29 socket path preflight: `densevm probe` and `densevm benchmark baseline` resolve the prospective output directory and validate each generated QMP, serial, and optional guest-login socket path before KSM changes or guest/disk preparation. Persistent `clone start` now uses the same Linux socket-path validator for its QMP and guest serial sockets before recording or launching the clone. An overlong `densevm probe --out ...` CLI check reported the actual 161-byte path against the 107-byte Linux pathname limit and left the requested output directory absent. The initial long-path attempt is retained only as a path-length failure, not KVM evidence.
- 2026-10-30 RTC alarm repeat: reran the opt-in QEMU/KVM alarm experiment. Both running controls received `RTC_AF`; both alarms set before a seven-second QMP stop again missed the post-resume wait. Diagnostics showed the RTC 22 seconds past the alarm with `alarm_IRQ: yes` and `alrm_pending: no`. The QEMU command omitted `-rtc`; QEMU 11.1.2 documentation states its default is host system time. This does not identify the QEMU timer/IRQ/Linux handler failure and does not test `clock=vm` or `clock=rt`. Raw result: `results/kvm-recovery-2026-10-30/rtc-alarm-pause-repeat.json`; QEMU [`-rtc` documentation](https://qemu.readthedocs.io/en/v11.1.2/system/invocation.html#rtc-clock).
- 2026-10-30 RTC clock comparison: added opt-in `--rtc-clock host|rt|vm` to the alarm probe. The live QEMU/KVM runs verified the selected clock argument on the template and both restored clones. Running controls fired for all modes; both paused alarms missed for `host` and `rt`, while both `vm` alarms fired after resume. Two sequential samples per mode repeated the same outcomes on one synthetic guest; the host/rt loss point remains unknown. Raw results and reproduction steps: `results/kvm-recovery-2026-10-30/rtc-clock-comparison.json` and `docs/rtc-clock-experiment.md`.
- 2026-10-30 memory-map reporting: `densevm memory-map PID RAM_FILE` now adds host-page-size-based estimates for resident, smaps-shared, smaps-private, and private-dirty pages while retaining KiB/PSS totals. A live two-process 8 MiB MAP_PRIVATE smoke reported 1,920 shared and 128 private-dirty pages after one process wrote 128 pages. This validates the host accounting/reporting path, not QEMU guest COW; the output does not expose guest addresses or contents. Details and limits: `docs/memory-map.md`; raw smoke output: `results/memory-map-smoke.json`.
- 2026-10-30 COW page estimates: integrated the page-estimate object into the main QEMU probe's before/after and scale snapshots. A new 2-clone KVM run dirtied the full 32 MiB test region in A; A's private-dirty estimate increased 8,208 pages (32,832 KiB), while B increased 52 pages (208 KiB). `densevm stats` consumed the expanded result successfully. One run; smaps categories are not GPA identities. Data: `results/kvm-recovery-2026-10-30/page-estimates-cow.json` and `page-estimates-cow-summary.json`.
- 2026-10-30 clone-ID memory-map lookup: added `densevm memory-map clone ID --state-dir DIR`. It reads clone metadata without creating/changing the registry, verifies the recorded boot ID and QEMU process start time before and after sampling, extracts the single RAM backend path from `/proc/PID/cmdline`, and returns the same page estimates. A live paused-QEMU smoke with a synthesized record verified lookup and reporting; it did not execute a guest or demonstrate COW. Raw output: `results/memory-map-live-qemu-smoke.json`; details: `docs/memory-map.md`.
- 2026-10-30 RTC mode repeat: ran a second sequential QEMU/KVM sample for each clock mode. The outcomes repeated exactly: both host and both `rt` paused alarms missed; both `vm` paused alarms fired; all six running controls fired. This is stronger within-host repeatability but still one QEMU version and one guest profile. Repeat raw records: `rtc-clock-host-repeat.json`, `rtc-clock-rt-repeat.json`, `rtc-clock-vm-repeat.json` under `results/kvm-recovery-2026-10-30/`.

- 2026-10-30 persistent clone-ID memory-map evidence: created a real template-tree generation and two persistent DenseVM clones from it, then sampled both with `densevm memory-map clone ID --state-dir DIR`. The registry lookup matched distinct QEMU PIDs to the same generation/RAM file; both process smaps reported 3,515 shared pages. Clone A reported 1,501 private pages (1,395 private-dirty); B reported 260 private/private-dirty. Both clones stopped cleanly afterward. This validates the persistent lookup and records observed shared mapping classifications, not exact guest-page identity or whole-host savings. The temporary template was under `/tmp`, so the result JSON is retained but the run is not yet reproducible from a checked-in fixture. See `docs/memory-map.md` and `results/kvm-recovery-2026-10-30/memory-map-persistent-comparison.json`.

- 2026-10-30 persistent clone memory-map automation: `experiments/runtime-clone/persistent_tree.py` now runs `densevm memory-map clone ID` for every launched clone and checks clone ID, generation ID, and page-estimate output before proceeding. Two actual persistent clones from one generation reported 3,598 shared pages each, had distinct QEMU PIDs, and stopped cleanly. Eight Python experiment tests and the full Rust suite passed; raw end-to-end output: `results/kvm-recovery-2026-10-30/persistent-tree-memory-map-by-id.json`. The exact generation was temporary; the documented command sequence regenerates it.

- Template-tree GC planning now takes the same nonblocking advisory flock as publication and staging recovery for the full catalog hash walk. A regression test holds the lock and verifies that planning refuses to overlap; a live Python `fcntl.flock` holder also caused the Rust planner to fail immediately. The lock file is mode 0600 and may be created in the catalog root. This serializes cooperating writers only; external tools remain outside the lock.

- Explicit template leaf collection now writes a synced, hash-checked roll-forward journal before unlinking. `densevm template gc-recover ROOT --state-dir DIR --apply` resumes partial deletion; pending journals block new plans. Tests cover interrupted unlink and the post-manifest-removal state. Power-loss durability and external QEMU references remain unverified. The disposable leaf-delete CLI smoke is at `results/kvm-recovery-2026-10-30/template-gc-cli-smoke.json`.
- Recovery tests also verify that a changed remaining artifact is preserved with its journal pending, and that new plans block while journals exist. The template-tree lock explicitly issues `LOCK_UN` when its guard drops. The all-target Cargo suite passed, followed by five repeated library-suite runs; the earlier intermittent lock reacquisition failure did not recur, so its original cause remains unconfirmed.

- Persistent disk inspection by ID: added `densevm inspect clone ID disk --state-dir DIR`, which resolves the registry's overlay only if it is the regular `disk.qcow2` file inside that clone's instance directory. A live CLI run against two stopped persistent records returned separate overlays and the same backing chain; each overlay had `actual-size` 200,704 bytes and `virtual-size` 64 MiB. This is metadata inspection, not an isolation benchmark; repeated backing-chain files must not be double-counted. Details: `docs/disk-inspection.md`; raw output: `results/kvm-recovery-2026-10-30/persistent-clone-disk-inspect.json`.

- Persistent clone NIC identity gating: clones now restore while paused with no migrated NIC, resume for entropy/machine-ID setup, then attach a fresh virtio NIC through QMP to a template PCIe root port. Startup checks QMP and guest-visible MACs before marking the clone running. Templates with saved NIC devices are rejected. A live two-clone QEMU 11.1.2 run passed with unique machine IDs/MACs, shared template RAM, and clean stops; DHCP identity behavior outside the tested guest profile remains unknown. Method and caveats: [`docs/clone-network-identity.md`](clone-network-identity.md); raw result: [`results/kvm-recovery-2026-10-30/persistent-nic-identity-gating.json`](../results/kvm-recovery-2026-10-30/persistent-nic-identity-gating.json).

- Persistent clone sibling-stop check: the runtime-clone experiment now stops clone 1 after RAM/disk divergence, checks that its QEMU PID exited, and queries RAM/disk markers from each remaining clone. The two-clone QEMU/KVM run passed; clone 2 remained responsive and all QEMU processes were gone after cleanup. This verifies the tested synthetic guest, not all device profiles. Raw data: [`persistent-sibling-stop.json`](../results/kvm-recovery-2026-10-30/persistent-sibling-stop.json).

- Eight-clone persistent identity and divergence run: all eight MACs and machine IDs were unique. Clone 1 dirtied 100% of the 32 MiB test region; aggregate QEMU PSS increased from 305,209 to 338,986 KiB, with A's PSS increasing 32,718 KiB. After clone 1 stopped, all seven siblings returned their own RAM/disk markers. Eight-clone startup took 9,236.98 ms; process PSS excludes KVM/kernel overhead and there was no matched ordinary-VM baseline. Raw data: [`persistent-eight-sibling-stop.json`](../results/kvm-recovery-2026-10-30/persistent-eight-sibling-stop.json).

- Identity-gated persistent divergence sweep: six fresh eight-clone runs modified 0%, 5%, 10%, 25%, 50%, or 100% of each clone's 32 MiB test region. Aggregate QEMU PSS increase ranged from 0.8 MiB to 259.5 MiB, and template RAM mapping `Private_Dirty` increase from 0.1 MiB to 256.8 MiB. Each point stopped clone 1 and verified the other seven guest RAM/disk markers. Single samples; no matched baseline or kernel/KVM accounting. Raw results and chart: [`persistent-divergence-sweep`](../results/kvm-recovery-2026-10-30/persistent-divergence-sweep/); method and caveats: [`docs/divergence.md`](divergence.md).

- Cgroup-accounted persistent sweep: the first run reused a template built outside the measured scope and therefore omitted its shared file-cache charge. The corrected run builds the seed/template and clones in one 3 GiB systemd cgroup: cgroup `memory.current` increased 1.6–261.9 MiB from clone start to post-divergence; at 100%, the cgroup contained about 583 MiB of shared template file cache. A separate eight-VM baseline measured 1,660,567,552 bytes cgroup `memory.current` and 1,618,782 KiB QEMU PSS; the full-scope 100% clone point measured 1,167.7 MiB and 568.9 MiB respectively. This is one sequential comparison with different cache conditions, not a general density bound. Details and both runs: [`docs/cgroup-memory-accounting.md`](cgroup-memory-accounting.md), [`corrected sweep`](../results/kvm-recovery-2026-10-30/persistent-cgroup-divergence-sweep-fullscope/), and [`baseline`](../results/kvm-recovery-2026-10-30/baseline-cgroup-eight.json).

- Cgroup pressure telemetry now records optional `memory.peak` and cumulative `memory.events` alongside `memory.current` and `memory.stat` in Rust baseline and persistent-clone samples. Sweep output preserves stage counters and reports the event delta from clone startup to divergence. A live two-VM baseline in a 3 GiB systemd cgroup recorded `memory.current == memory.peak == 427,380,736` bytes and zero `max`, `oom`, or `oom_kill` events. This is a telemetry smoke, not a matched density comparison: [`raw baseline`](../results/kvm-recovery-2026-10-30/cgroup-pressure-telemetry-baseline-2/); semantics and limits: [`cgroup accounting`](cgroup-memory-accounting.md).

- Live persistent sampler check: eight clones each dirtied 100% of a 32 MiB region under a 2 GiB cgroup cap. `memory.current` grew from 948,772,864 to 1,224,478,720 bytes; cgroup-lifetime `memory.peak` reached 1,226,051,584 bytes after sibling stop. All `memory.events` deltas were zero, all seven siblings preserved their RAM/disk markers after clone 1 stopped, and cleanup found no QEMU processes. One run, not a host-wide memory claim: [`raw result and cgroup summary`](../results/kvm-recovery-2026-10-30/persistent-cgroup-pressure-eight/).

- Per-vCPU control-state snapshots: the opt-in two-clone/two-vCPU QEMU/KVM test now records CR0, CR2, CR3, CR4, and EFER separately for CPU 0 and CPU 1 in both clones. The live test passed alongside the existing seeded GPR/GS comparisons and per-vCPU x2APIC TPR mutation check. Control-register snapshots do not demonstrate independent writes; MSR writes beyond IA32_TSC_AUX and interrupt state remain unknown. Evidence: [`two-vCPU control-register result`](../results/kvm-recovery-2026-10-30/vcpu-control-register-state-2vcpu.json); details: [`vCPU sampling`](vcpu-register-state.md).

- 2026-11-01 NMI delivery isolation: added an opt-in `--nmi-isolation` probe. QEMU 11.1.3 QMP `inject-nmi` changed clone A’s guest NMI counter from 0 to 1 while clone B remained at 0; the ignored live KVM integration test passed. This validates process-scoped NMI delivery only. Pending maskable interrupts, per-vCPU APIC IRR/ISR state, exact timing, and alternate guest distributions remain unverified. Raw result: `results/2026-11-01/nmi-isolation-two-clones.json`; reproduction and limits: `results/2026-11-01/nmi-isolation-two-clones.md`.

- 2026-11-01 maskable interrupt delivery isolation: added `--maskable-interrupt-isolation`, which sends a QMP `send-key` to clone A and samples the guest i8042 `/proc/interrupts` count in both clones. QEMU 11.1.3 live KVM result: A increased 9→10 and B remained 9; the ignored integration test passed. This covers the PS/2 keyboard and serial input paths. During a paused serial ping, QEMU `info lapic`/`info pic` showed no LAPIC or IOAPIC IRR, and `info irq` counters did not change; A returned PONG after resume. Pending IRQ state remains unverified. Precise timing, other virtual devices, and alternate guests remain unverified. Raw result: `results/2026-11-01/maskable-interrupt-isolation-two-clones.json`; method and limits: `results/2026-11-01/maskable-interrupt-isolation-two-clones.md`.

- 2026-11-01 IA32_TSC_AUX write isolation: added opt-in `--tsc-aux-state`. The live QEMU 11.1.3 two-vCPU test passed on both CPU indexes; A/B values remained separate after each side wrote, and original values were restored. This covers only `IA32_TSC_AUX`, not other MSRs. Raw result: `results/2026-11-01/tsc-aux-state-isolation-two-clones.json`; method and limits: `results/2026-11-01/tsc-aux-state-isolation-two-clones.md`.

- 2026-11-01 KSM permission recheck: at that time `run=0`, all merge counters were zero, `/sys/kernel/mm/ksm/run` was `0644 root:root`, write-open returned `EACCES`, and noninteractive sudo was unavailable. No host-global value was changed. Later, an authorized native-host experiment completed with verified restoration; see [`native KSM results`](../results/2026-12-24/native-ksm/README.md). New process-specific `/proc/PID/ksm_stat` fields were then verified against both live QEMU clones with host KSM disabled: [`current-build probe`](../results/2026-12-24/ksm-qemu-probe-smoke.json).

## 2026-12-24 KSM follow-up

- Host-off/on and pre-enabled comparisons, five repeated pairs, and an
  18-pair 0/5/10/25/50/100% divergence sweep completed with restoration
  checked. The PSS difference did not follow divergence and host-global
  `pages_sharing` stayed near 16–17 pages; this setup showed no measurable
  divergence-dependent KSM benefit. The host counters remain unattributed.
- Added optional `/proc/PID/smaps` KSM KiB/page reporting and per-process
  `/proc/PID/ksm_stat` parsing. Probe snapshots carry `ksm_stat`; paired and
  repeated summaries preserve per-phase process merging pages, zero pages,
  and profit bytes. Old records remain unknown.
- The live two-clone KVM isolation test passed after the snapshot change and
  now asserts that each clone reports an explicit available/unavailable status
  for process KSM telemetry. The measured host had KSM disabled, so both clones
  reported zero merging pages. This is collection evidence, not positive KSM
merging. Full Rust tests and all KSM Python tests passed.

## 2026-12-25 KSM divergence completion

- Completed the eight-clone cgroup-isolated KSM divergence sweep with six
  balanced-order pairs at 0%, 5%, 10%, 25%, 50%, and 100% (36 pairs total).
  The 100% point came from a fresh six-pair run after an earlier attempt
  stopped at the available-memory preflight; the partial attempt remains saved
  separately and is excluded from the consolidated statistics. Host KSM started
  and ended at `run=0` in the completed runs. Median control-minus-KSM cgroup
  `anon` differences were positive at all points but showed no monotonic trend;
  the 100% median was +23,552,000 B (range +6,950,912 to +36,212,736 B). These
  are one-host synthetic cgroup/process measurements and do not establish
  causal or whole-host savings. See the [consolidated report](../results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-6x6/README.md)
  and [raw 100% rerun](../results/2026-12-25/native-ksm/eight-clone-cgroup-divergence-100-retry-6x6/README.md).

## 2026-12-25 DHCP packet validation

- Tightened the Alpine identity probe's DHCP option-61 capture parser to bound
  reads by IPv4 and UDP datagram lengths and reject IPv4 fragments. Added
  regression cases for truncated frames, inconsistent datagram lengths, and
  fragments. The focused guest-protocol tests (18) and full Rust suite passed.
  This verifies parser behavior; live DHCP identity remains scoped to the
  tested BusyBox `udhcpc` profile.
- Refreshed the Alpine identity fixture pins after the old `apk-tools-static`
  URL disappeared, and made fixture preparation reject a kernel image whose
  embedded release differs from the host module release. A new fixture was
  built with matching kernel `6.18.68-1-lts`. The two-clone live probe was
  blocked before QEMU launch by the existing 2 GiB `MemAvailable` safety gate
  (1,091,252 KiB available); no live DHCP or sharing claim follows. See the
  [resource-gate record](../results/2026-12-25/dhcp-identity-validation/resource-gate.json).

## 2026-12-26 DHCP parser boundary cases

- Added guest-protocol regression coverage for valid IPv4 header options with
  DF set, and for a DHCP option 61 whose declared value runs past the packet.
  All 20 `guest_protocol` tests passed. These are parser-only checks; the live
  two-clone identity experiment remains blocked by the host memory gate noted
  above.
- Expanded the fragmentation rejection case to cover the IPv4 reserved flag,
  the more-fragments flag, and a nonzero fragment offset. The parser accepts
  DF by itself and rejects all three unsafe cases.

## 2026-12-26 configurable guest RAM

- Added `--ram-mib` to `probe` and `benchmark baseline`, validated from 64 to
  8192 MiB in 64 MiB steps, and threaded the selected size through QEMU's
  `-m`, file-backed RAM size, metadata, and memory preflight. The default
  remains 256 MiB and the probe retains its 2 GiB minimum `MemAvailable` gate.
- A one-VM 128 MiB conventional baseline reached `READY`. A two-clone Alpine
  identity run at 128 MiB verified distinct MACs, machine IDs, SSH host keys,
  DHCP option 61 values and leases, VMGenID reseeding, RAM/disk isolation, and
  clone B survival after clone A was killed. Guest OOM was skipped. QEMU
  process PSS was 342,937 KiB for two conventional guests and 139,733 KiB for
  the clones before divergence; this excludes kernel/KVM memory and is one
  sample. The two overlays allocated more storage than the conventional
  baseline disks. A 64 MiB baseline timed out before `READY`. Raw outputs and
  scope: [configurable RAM experiment](../results/2026-12-26/configurable-ram/README.md).
- Repeated the same Alpine identity comparison with 1 GiB per guest, or 2 GiB
  configured total. At the measured point, conventional aggregate QEMU PSS
  was 431,827 KiB and clone aggregate PSS was 130,839 KiB. The clone RAM file
  had 177,410,048 bytes resident; this is not a whole-host memory result
  because KVM/kernel memory is excluded. The overlays again allocated more
  than the baseline disks. This is one sample at each size, with the guest
  OOM workload skipped.
- Repeated the experiment with 2 GiB per guest, or 4 GiB configured total.
  The 2 GiB preflight required 4,718,592 KiB and observed 9,464,368 KiB
  available. Conventional aggregate QEMU PSS was 467,983 KiB, clone PSS was
  133,035 KiB before the 32 MiB A-only write and 165,556 KiB after. The shared
  RAM file had 191,868 KiB resident. RAM/disk/identity checks passed; OOM was
  skipped. This is one process-PSS sample and excludes KVM/kernel memory.
- A four-clone run at 1 GiB each passed the same Alpine identity, DHCP,
  VMGenID, RAM/disk, and sibling-survival checks. With 4 GiB configured total,
  aggregate baseline QEMU PSS was 858,090 KiB and clone PSS was 212,278 KiB
  before the A-only 32 MiB write and 245,398 KiB after. Overlay allocation
  (69,681,152 bytes) was below the four baseline disks (86,786,048 bytes) in
  this sample. PSS excludes kernel/KVM memory; no general storage claim follows.
- An eight-clone run at 512 MiB each (4 GiB configured total) passed identity,
  DHCP, VMGenID, RAM/disk isolation and sibling survival. Conventional PSS was
  1,651,711 KiB; clone PSS was 366,770 KiB before and 399,748 KiB after A's
  32 MiB write. The overlays allocated less than the baseline disks in this
  sample. Clone startup was 6,058 ms. This remains process-level, one-run data.
- A sixteen-clone run at 128 MiB each (2 GiB configured total) also passed
  all identity, DHCP, VMGenID, RAM/disk and sibling-survival checks. Baseline
  QEMU PSS was 2,637,575 KiB; clone PSS was 758,676 KiB before and 791,408 KiB
  after A's 32 MiB write. All clones resumed in 11,599 ms. Overlay allocation
  was lower than baseline disk allocation in this sample; no general storage
  claim follows.
- Tightened the probe's memory preflight after that 16-VM baseline measured
  2,637,575 KiB aggregate QEMU-process PSS for 2,097,152 KiB configured guest
  RAM. The preflight now includes the same 44 MiB per-VM allowance used by the
  conventional baseline gate, plus its existing 512 MiB reserve, extra-vCPU
  allowance, and 2 GiB floor. Earlier results retain the preflight values
  actually used at the time; this change only makes future runs more
  conservative.
- Repeated the 16-guest, 128 MiB Alpine identity experiment three times under
  the revised gate. All runs passed the full identity, DHCP, VMGenID, RAM/disk,
  template-integrity, and sibling-survival checks. Baseline PSS ranged from
  2,637,465 to 2,638,107 KiB; clone PSS ranged from 733,356 to 781,910 KiB
  before the A-only write and 766,071 to 814,173 KiB after. Median clone
  resume time was 12,888 ms. These are sequential samples on one host and
  fixture. See the [experiment report](../results/2026-12-26/configurable-ram/README.md)
  and its linked raw JSON.
- Added an eight-guest, 128 MiB Alpine run under the revised gate: 4,532,364
  KiB available versus 2,097,152 KiB required. Baseline PSS was 1,324,986 KiB;
  clone PSS was 405,244 KiB before and 437,617 KiB after the A-only 32 MiB
  write. All identity, DHCP, VMGenID, RAM/disk, template-integrity, and
  sibling-survival checks passed. The 130,944 KiB template-file residency and
  6,362 ms clone startup are process/cache observations, not a full host-memory
  accounting. See the
  [configurable-RAM report](../results/2026-12-26/configurable-ram/README.md)
  and [raw JSON](../results/2026-12-26/configurable-ram/eight-clone-identity-128m.json).
- Repeated the two-clone, 1,024 MiB case under the revised gate: 3,736,492 KiB
  available versus 2,711,552 KiB required. Baseline QEMU-process PSS was
  423,180 KiB; clone PSS was 126,763 KiB before and 159,625 KiB after the
  A-only write. Both clones passed identity, DHCP, VMGenID, RAM/disk,
  template-integrity, and sibling-survival checks. This is one same-host
  sequential repeat; the overlays still exceeded conventional disk allocation.
  See the [report](../results/2026-12-26/configurable-ram/README.md) and
  [raw JSON](../results/2026-12-26/configurable-ram/two-clone-identity-1024m-repeat-1.json).
- Added `experiments/configurable_ram/repeat.py`, a sequential repetition
  runner that mirrors the Rust memory preflight and checks estimated disk
  space before each sample, preserves logs
  and raw JSON, and atomically updates a summary with per-run measurements and
  min/median/max aggregates. Nine unit tests
  and a live two-clone runner smoke passed. It records in-progress state before
  each subprocess and fails closed when a successful QEMU command has no
  `result.json`. The smoke summary is saved with the
  [configurable-RAM results](../results/2026-12-26/configurable-ram/README.md).
- Hardened hierarchical template experiment publication: regular files and
  nested directories are synced before rename; newly created parent entries,
  the publication parent, and the published directory are synced at the
  relevant boundaries. A simulated file-sync failure now proves publication
  fails closed before rename, and a post-rename parent-sync failure reports
  that the output is visible but durability is unconfirmed. All 20
  template-tree Python tests pass. Actual power-loss behavior remains
  unverified. See
  [`docs/template-tree.md`](template-tree.md).
- The configurable-RAM repeat runner refused a 32-clone, 128 MiB run before
  starting DenseVM: 2,753,816 KiB available versus 6,160,384 KiB required.
  This records the safety gate only; 32-clone capacity remains unmeasured. See
  the [saved preflight summary](../results/2026-12-26/configurable-ram/32x128-preflight-blocked.json).
- A live 1 GiB template-tree experiment exposed that its former fixed 1 GiB
  disk check could pass before QEMU later exhausted `/tmp` writing migration
  state. Replaced it with a budget for two guest-RAM-sized artifacts, the base
  disk, and a 1 GiB reserve. The rerun now refuses before QEMU: 3,242,917,888
  bytes required versus 1,707,237,376 available. All 20 template-tree Python
  tests pass, including a mocked assertion that the disk gate runs before
  output creation or QEMU launch. The blocked attempt is saved at
  [`disk-preflight-blocked.json`](../results/template-tree/2026-12-26/disk-preflight-blocked.json).
- Added a free-space preflight to direct `densevm probe` and `benchmark
  baseline` runs. It uses a per-VM disk allowance, configured RAM-file size,
  and fixed reserve before creating the output directory. Rust tests cover the
  budget arithmetic and parsing `df` output; they do not prove filesystem
  quota enforcement.
- Closed the known-quota gap in both disk preflights. The Rust runtime and
  Python template-tree experiment inspect the deepest containing mount in
  `/proc/self/mountinfo` and refuse recognized user, group, or project quota
  options before output creation or QEMU launch, since neither can query the
  caller's remaining quota. The template-tree tests cover nested mount
  precedence and mountinfo-escaped spaces. This does not protect against
  concurrent quota changes or quota mechanisms not represented in mount
  options. Template-tree Python tests (22), all Python experiment suites,
  Rust tests, formatting, and Clippy passed; GitHub Actions passed for the
  quota-guard commit.
- Re-ran the ignored two-clone KVM integration test against the current source
  on QEMU 11.1.4 / Linux 6.18.68-1-lts, with temporary output on the roomy
  ext4 home filesystem. It passed RAM/disk isolation, template immutability,
  qcow2 backing, unique identity/VMGenID, and guest OOM isolation. For this
  single 256 MiB synthetic-guest sample, aggregate QEMU PSS was 407,738 KiB
  for two conventional VMs, 253,831 KiB for two template clones before the
  A-only test-region write, and 286,679 KiB after. A's template mapping gained
  32,848 KiB private-dirty while B gained 16 KiB. This is process-level data,
  without cgroup accounting or broader identity evidence. The checked-in raw
  JSON and reproduction limits are in
  [`results/2026-12-26/live-kvm-current/`](../results/2026-12-26/live-kvm-current/).
- Re-ran the ignored two-vCPU register-snapshot integration test on the same
  current QEMU/kernel host. QMP captured 32 GPR values and CR0/CR2/CR3/CR4/EFER
  on CPU 0 and CPU 1 in both clones; workload GS-base markers were distinct.
  The test passed with both clones resumed in 10,446 ms. These are live
  snapshots, not exhaustive register mutation or pending-interrupt tests. Raw
  JSON, reproduction, and limits are saved in
  [`results/2026-12-26/vcpu-registers-current/`](../results/2026-12-26/vcpu-registers-current/).
- Re-ran the ignored two-vCPU LAPIC TPR mutation test on the same host. On
  both vCPU indexes, A changed TPR `0x10`→`0x11` while B stayed `0x10`, then B
  changed it to `0x12` while A stayed at `0x10`; both clones restored `0x10`.
  This current-build run verifies only x2APIC TPR writes, not other APIC
  registers or pending interrupt behavior. Raw JSON and reproduction details
  are in [`results/2026-12-26/lapic-tpr-current/`](../results/2026-12-26/lapic-tpr-current/).
- Re-ran the ignored QMP NMI isolation test on the current QEMU/kernel host.
  Injecting an NMI into A changed A's guest counter from 0 to 1 while B stayed
  at 0; the test passed. This is one synthetic-guest trial and does not cover
  queued maskable interrupts or exact delivery timing. Raw JSON and the
  reproduction command are in
  [`results/2026-12-26/nmi-current/`](../results/2026-12-26/nmi-current/).
- Re-ran the ignored QMP keyboard/i8042 interrupt isolation test. A's guest
  counter advanced 9→10 after a running keyboard event; B stayed at 9. A
  keyboard event sent while A was paused did not increment either guest's
  count. This one synthetic-guest run does not prove queued maskable IRQ
  behavior or other device IRQ paths. Raw output and reproduction details are
  in [`results/2026-12-26/keyboard-irq-current/`](../results/2026-12-26/keyboard-irq-current/).
- Re-ran the ignored IA32_TSC_AUX test on both vCPUs in each clone. A and B
  wrote different values on CPU 0 and CPU 1, each sibling retained its own
  value, and all originals were restored. This proves only this MSR on the
  tested host/guest; other MSRs remain unverified. Raw evidence and
  reproduction details are in
  [`results/2026-12-26/tsc-aux-current/`](../results/2026-12-26/tsc-aux-current/).
- Re-ran the six-trial running-sibling timerfd test. In three trials per
  direction, the unpaused clone remained QMP-running, returned `PONG`, and
  accumulated 120–121 expirations on its 10 ms timerfd during each
  approximately 1.2-second interval; each paused clone resumed. This is
  synthetic-guest evidence for timerfd progress, not exact interrupt timing
  or every timer type. Raw result and reproduction are in
  [`results/2026-12-26/sibling-timer-current/`](../results/2026-12-26/sibling-timer-current/).
- Re-ran the paused-clone timer sample. Around the pause/resume reads, each
  guest's timerfd rose from 5 to 7, uptime advanced 10 ms, realtime advanced
  7–8 ms, and the RTC epoch crossed one second; local timer-interrupt counters
  advanced by 7 and 8. This one synthetic-guest sample is not exact delivery
  timing evidence, but confirms pause changes guest-time behavior. Raw JSON
  and reproduction details are in
  [`results/2026-12-26/parked-timer-current/`](../results/2026-12-26/parked-timer-current/).
- Re-ran the three-clone guest-kernel crash test. One guest panic was observed
  within its VM; its QEMU process remained alive and the other clones
  survived. This is synthetic-guest evidence for process/guest crash
  isolation, not every device or host failure mode. The raw JSON and
  reproduction details are in
  [`results/2026-12-26/guest-crash-current/`](../results/2026-12-26/guest-crash-current/).
- Re-ran the RTC alarm test with QEMU `clock=vm`. Both running guests received
  their five-second alarm; after both were paused for seven seconds, each
  received `RTC_AF` and one alarm interrupt after resume. This is one
  synthetic-guest sample in one clock mode, not exact interrupt-timing
  evidence. Raw output and reproduction details are in
  [`results/2026-12-26/rtc-alarm-current/`](../results/2026-12-26/rtc-alarm-current/).
- Re-ran the interrupted-probe cleanup test. After SIGTERM to its own DenseVM
  supervisor, it observed cleanup and confirmed no QEMU process remained with
  the test output path in its command line. This covers the supervised
  SIGTERM path only, not SIGKILL or host-crash recovery. See
  [`results/2026-12-26/process-interrupt-current/`](../results/2026-12-26/process-interrupt-current/).
- Completed every one of the 11 opt-in `tests/probe.rs` KVM integration tests
  individually on the current host; all passed. The tests were run one at a
  time to avoid retaining multiple 256 MiB guest fixtures under the host user
  quota. Their raw reports and exact limits are indexed at
  [`results/2026-12-26/current-kvm-suite/`](../results/2026-12-26/current-kvm-suite/).
- Added `experiments/live-kvm/run-suite.sh` to run those 11 tests serially,
  copy each JSON and log, and remove only newly created `densevm-*` scratch
  directories after a passing test. A failure keeps its scratch output. The
  runner does not change host KSM or call sudo. Its end-to-end run passed
  11/11; ShellCheck and `bash -n` passed. See
  [`results/2026-12-26/live-suite-runner/`](../results/2026-12-26/live-suite-runner/).
- Ran a current-build eight-clone probe with 256 MiB per clone, requested zero
  divergence, and guest OOM disabled. Eight conventional VMs reached ready in
  12,280 ms with 1,605,231 KiB aggregate PSS; eight template clones resumed
  in 2,613 ms with 319,633 KiB aggregate PSS before the divergence phase.
  Full 64 MiB test-region disk isolation and clone identity checks passed.
  KSM was off. One process-level synthetic sample excludes full host/KVM
  accounting and is not a density claim. The raw JSON and analysis are in
  [`results/2026-12-26/eight-clone-current/`](../results/2026-12-26/eight-clone-current/).
- Ran the matching eight-clone probe at 100% of the 32 MiB test-region
  divergence, targeting clone A only. Aggregate clone PSS rose 33,058 KiB;
  A's template-RAM mapping gained 32,856 KiB private-dirty while each of
  seven siblings changed by at most 48 KiB. RAM/disk isolation and identity
  checks passed. This is a single synthetic process-level pair, not a
  whole-host density measurement. The raw JSON is indexed with the zero-
  divergence run above.
- Completed the current-build eight-clone divergence curve at 5%, 10%, 25%,
  and 50% between the previously recorded zero and 100% points. Clone A's
  mapping `Private_Dirty` deltas were 1,668, 3,316, 8,236, 16,448, and 32,856
  KiB at 5/10/25/50/100%; the seven siblings each changed by at most 48 KiB.
  Added a reproducible CSV/SVG plot with process PSS delta and target mapping
  divergence. Each point is one synthetic sequential sample; no confidence
  intervals or whole-host memory totals are claimed.

## 2026-12-26 final verification and summary pass

- Live KVM suite rerun on the current build: 11 of 11 passed on QEMU 11.1.4 /
  Linux 6.18.68-1-lts. KSM stayed at run 0 and no QEMU process remained. See
  [final live suite](../results/2026-12-26/final-live-suite/README.md).
- A repeat of the 32-clone cgroup sample was stopped after its acceptance
  check failed. The probe created 32 clones with KSM at run 0, but the check
  expected `clones` to be a list and `ksm_run` to be an integer; the saved
  result stores `clones` as an object with `count` 32 and `ksm_run` as the
  string `'0'`. No repeat result was saved, and the raw probe output stayed
  outside the repository.
- Baseline gates before the documentation changes: fmt, clippy, `cargo test`
  (191 passed, 12 ignored), `cargo build`, ShellCheck, the KSM control helper
  tests, eight Python experiment suites (94 tests), and `doctor` all passed.
- Diary entries moved from the root status page into this file; the root page
  keeps the current status and completion criterion.
- Stale claims about template deletion, KSM, vCPU register coverage, density,
  and RTC alarms were corrected to match the recorded evidence. The
  `rtc-pause-diagnostic/repeated-3` erratum is recorded in
  [results/README.md](../results/README.md).
- The CI `shell` job now runs the KSM control helper tests.
- New [project summary](project-summary.md) with measured results, limits,
  and verification commands.

## 2026-12-26 KSM harness divergence scope

- `experiments/ksm/run.sh`, `repeat.py`, and `experiments/cgroup/run-ksm-repeat.sh`
  now forward `--divergence-all` (default off) to both arms and record it. The
  summarizer rejects pairs whose divergence scope, content, or settle time
  differ. Stub-probe tests cover the forwarding; no VM run has used the option
  through this harness yet. See `ksm-experiment.md`.

## 2026-12-26 Debian 13 prepared-guest builder

- Added a Debian 13 genericcloud image builder and a `debian-ext4-v1` guest
  kind with its own service check. The builder ran only on small synthetic
  disk images; the pinned Debian archive was not prepared or booted, and the
  agent is not installed in the guest. The agent's Alpine-only paths, one of
  which would overwrite the Debian root disk, are listed in `debian-guest.md`.
  *Superseded 2026-12-31: the Debian 13 image was later prepared with the agent
  and booted; see the 2026-12-31 entry.*

## 2026-12-27 opt-in DHCP identity step

- `densevm probe --dhcp-identity` (default off) runs the DHCP identity step for
  a prepared guest whose metadata does not declare the identity-validation
  profile, such as the Debian guest. Only unit and CLI tests cover it; no VM
  run has used it, and DHCP identity on Debian remains `UNKNOWN`.
  *Superseded 2026-12-31: DHCP identity on Debian 13 was VERIFIED in later
  probes; see the 2026-12-31 entry.*
- `result.json` now has a top-level `identity_validation` key, and
  `identity_validation_verified` is `null` instead of `true` when that check
  did not run. Earlier results are unchanged. See `debian-guest.md`.
- The first Debian run with the flag failed with `serial timeout waiting for
  PROCESS-COUNT 1`; the same run without it passed. The agent could announce
  `PROCESS-STARTED` before the process was countable: with the same spawn and
  scan code on the host, pinned to one CPU, 26 to 159 of 300 scans found 0. The
  agent now waits for the command line. That this race caused the failed run is
  an inference, because the probe does not record the reply it discarded. No VM
  run has used the changed agent.

## Entries consolidated from root progress.md

### Latest focused increment

`densevm probe --vcpus 1..4` now applies one vCPU topology consistently to
conventional baseline VMs, the frozen source, and incoming clones. The memory
preflight includes extra vCPU overhead. Two two-vCPU runs passed restore,
RAM/disk isolation, unique identities, and sibling survival. See
[`../results/vcpu-multi2/`](../results/vcpu-multi2/) and
[`../results/vcpu-multi2-run2/`](../results/vcpu-multi2-run2/).

The probe now also queries `query-cpus-fast` after every clone restore, requires
the expected contiguous vCPU index set, and writes those indexes to each
clone's result. Unit tests pass, and a two-vCPU TCG smoke test confirmed the
installed QEMU 11.1.2 reply shape. The attempted post-change KVM run failed in
the first baseline with `KVM: entry failed, hardware error 0x0`, before
template creation. Separate one-vCPU runs failed with the same error under
both `-cpu host` and `-cpu qemu64`; the underlying host cause is unknown. The
at that time, the new check still needed a successful live KVM run.
See the [`../results/vcpu-topology-2026-10-29/`](../results/vcpu-topology-2026-10-29/),
[`../results/kvm-entry-2026-10-29/`](../results/kvm-entry-2026-10-29/), and
[`../results/vcpu-qmp-smoke-2026-10-29/`](../results/vcpu-qmp-smoke-2026-10-29/)
artifacts, plus the [`../results/kvm-cpu-model-smoke-2026-10-29/`](../results/kvm-cpu-model-smoke-2026-10-29/) CPU-model comparison.

On 2026-10-30, the existing two-clone KVM isolation probe and the dedicated
LAPIC TPR mutation/isolation probe succeeded on the same reported QEMU/Linux
versions. They verified clone resume, RAM/disk isolation, identity separation,
reboot and process-kill survival; separate live register captures also passed
for one and two vCPUs. This shows guest entry and these targeted state probes
work on this host; it does not explain the earlier hardware error or establish
complete CPU/device semantics. Raw measurements:
[`../results/kvm-recovery-2026-10-30/`](../results/kvm-recovery-2026-10-30/).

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
[`kernel selection smoke`](../results/2026-12-24/kernel-selection-smoke/README.md)
and [retained mismatch](../results/2026-12-24/sibling-timer-isolation/attempt-001/failure.json).

Probe, baseline, and persistent clone-start commands now use one shared check
for QMP and serial socket path lengths (plus optional login sockets in the
probe) before enabling KSM or creating guest/disk artifacts. An overlong probe
output path returned the measured 161-byte path, the Linux limit of 107 bytes,
and created no output directory.

- 2026-10-30 RTC alarm repeat: the running controls again delivered alarms, and both paused trials again missed. The output now records the same late RTC time and no pending alarm; the QEMU command uses the documented default host clock because it supplies no `-rtc` option. Root cause remains unknown, and `clock=vm` / `clock=rt` are unmeasured. See `../results/kvm-recovery-2026-10-30/rtc-alarm-pause-repeat.json`.
- RTC clock comparison: the probe now accepts documented QEMU `host`, `rt`, or `vm` clock selection only for `--rtc-alarm` runs, applies it consistently to the conventional baseline/template/restored clones, and records it in JSON. On the tested QEMU 11.1.2 / Linux 7.2.11 host, running control alarms fired for all three settings; alarms during QMP stop missed with host/rt and fired after resume with vm. One sample per mode only; see `rtc-clock-experiment.md` and `../results/kvm-recovery-2026-10-30/rtc-clock-comparison.json`.
- Memory-map estimates: the existing `/proc/PID/smaps` command now derives rounded page counts using `getconf PAGESIZE`. A controlled two-process MAP_PRIVATE smoke reports the expected 1,920 shared and 128 private-dirty pages out of an 8 MiB resident mapping. The output explicitly distinguishes smaps classifications from exact guest-physical page ownership. See `memory-map.md` and `../results/memory-map-smoke.json`.
- COW page estimates now appear in QEMU probe snapshots as well as `densevm memory-map`. In a fresh two-clone 32 MiB-region divergence run, A gained an estimated 8,208 private-dirty pages and B gained 52. The existing `densevm stats` summary still accepts the expanded record. See `memory-map.md` and the two `page-estimates-cow*` results.
- `densevm memory-map clone ID --state-dir DIR` now resolves persistent clone metadata to a live QEMU PID and RAM file, with process fingerprint checks around the sample. A live QEMU lookup smoke used a synthesized registry record and paused QEMU; it verifies command-path resolution only. See `memory-map.md` and `../results/memory-map-live-qemu-smoke.json`.
- RTC clock-mode experiment now has two sequential samples per mode with identical results on this host; host and `rt` missed after pause, `vm` delivered after resume. Cross-version and guest-profile behavior remains unmeasured. Raw repeats are saved beside the first three mode records in `../results/kvm-recovery-2026-10-30/`.

- Persistent clone memory-map command now has a live test using two actual DenseVM-managed clones from one template generation. Each resolved to its own QEMU PID and the same RAM file; `/proc/smaps` classified 3,515 pages as shared in each process. Private/private-dirty estimates were 1,501/1,395 pages in A and 260/260 in B. Both clones were stopped cleanly. This confirms persistent registry integration and reported sharing classifications, not exact page identity or host-wide physical savings. See `memory-map.md` and `../results/kvm-recovery-2026-10-30/memory-map-persistent-comparison.json`.

- The persistent template-tree runner now captures RAM-map reports by clone ID and verifies the reported identity/generation against each started clone. A live two-clone rerun reported 3,598 smaps-shared pages per process from the common RAM file; both processes were distinct and stopped cleanly. The runner's Python tests and all Rust tests pass. Reproduction commands and limitations: `memory-map.md`; raw result: `../results/kvm-recovery-2026-10-30/persistent-tree-memory-map-by-id.json`.

- `template gc-plan` now shares the template-tree publication/recovery flock and fails immediately if another cooperating operation is active. Unit coverage and a live Python-lock/Rust-planner check passed. It may create a mode-0600 lock file in the catalog root; external writers are not coordinated. This is read/report synchronization, not deletion.

- Added explicit leaf-only template generation collection. `densevm template gc ... --apply` recomputes the verified reachability plan, coordinates with clone starts, and removes only the candidate's RAM/state/disk files and manifest. Logs, unknown entries, parent backing files, and the generation directory are preserved. It requires one invocation per leaf. No automatic collection was run against project data; power-loss durability and external QEMU references remain unresolved.

- A disposable CLI GC run assembled a one-leaf catalog from hard-linked copies of real generated artifacts. The explicit command removed only four links in the scratch catalog; source artifacts and parent-disk hash remained unchanged, and logs/result files survived. Raw output: `../results/kvm-recovery-2026-10-30/template-gc-cli-smoke.json`.

- Persistent clone disk inspection now resolves overlay paths by clone ID and refuses paths outside the clone directory. A two-clone stopped sample returned separate 200,704-byte overlays, each with 64 MiB virtual capacity and the common parent chain. This does not measure storage divergence; see `disk-inspection.md` and `../results/kvm-recovery-2026-10-30/persistent-clone-disk-inspect.json`.

- Persistent clone NIC identity gating now keeps the restored clone network-disconnected until the guest receives fresh entropy and machine identity. It then adds a unique-MAC virtio NIC with QMP and verifies both QMP and guest reports. A live two-clone run passed on QEMU 11.1.2; arbitrary DHCP clients and external network backends remain unverified. See `clone-network-identity.md` and `../results/kvm-recovery-2026-10-30/persistent-nic-identity-gating.json`.

- The persistent-tree experiment now stops one clone while siblings remain live, verifies the stopped PID is gone, and reads sibling RAM/disk markers after the stop. A live two-clone run passed; both clones were later stopped with no leftover QEMU PIDs. See `clone-lifecycle.md` and `../results/kvm-recovery-2026-10-30/persistent-sibling-stop.json`.

- Repeated the persistent identity/isolation run with eight clones (2 GiB total configured guest RAM). All MACs and machine IDs were unique. Clone 1 dirtied 100% of its 32 MiB test region; aggregate process PSS rose from 305,209 to 338,986 KiB. Stopping clone 1 left all seven siblings responsive; cleanup left no QEMU processes. This is process PSS, excludes KVM/kernel memory, and has no matched baseline. See `../results/kvm-recovery-2026-10-30/persistent-eight-sibling-stop.json`.

- Ran all-clone divergence points at 0/5/10/25/50/100% of the 32 MiB test region using the persistent identity-gated startup. Aggregate QEMU PSS increased by 0.8/15.6/28.6/66.9/130.7/259.5 MiB; template RAM mapping `Private_Dirty` increased by 0.1/12.7/25.9/64.4/128.6/256.8 MiB. At every point, all seven siblings answered after clone 1 stopped. These are single sequential samples and exclude kernel/KVM memory. See `divergence.md` and `../results/kvm-recovery-2026-10-30/persistent-divergence-sweep/`.

- Corrected cgroup sweep: the initial cgroup pass had created its template outside the measured scope, so it did not include template cache charges. Rebuilt seed, template, and clones together inside the 3 GiB scope. Cgroup `memory.current` grew 1.6–261.9 MiB from clone start to post-divergence, with about 583 MiB of shared template file cache included. At full 32 MiB-per-clone divergence, cgroup usage was 1,167.7 MiB versus 1,583.6 MiB for a separate conventional eight-VM baseline. These are single, sequential one-host samples with different cache conditions. See `cgroup-memory-accounting.md`, `../results/kvm-recovery-2026-10-30/persistent-cgroup-divergence-sweep-fullscope/`, and `baseline-cgroup-eight.json`.

- Added optional cgroup `memory.peak` and `memory.events` telemetry to conventional baseline and persistent-clone stage samples. The persistent summary preserves stage counters and computes an event delta only when both endpoint samples contain the same complete counter set. A live two-VM 3 GiB-scope baseline reported 427,380,736-byte `memory.current`/`memory.peak` and zero memory-limit/OOM events. See `cgroup-memory-accounting.md` and `../results/kvm-recovery-2026-10-30/cgroup-pressure-telemetry-baseline-2/`.

- Exercised the persistent stage sampler in a live eight-clone all-diverged run under a 2 GiB cap. Current usage rose from 948,772,864 to 1,224,478,720 bytes; the cgroup peak reached 1,226,051,584 bytes after clone 1 stopped. All memory event deltas were zero, and the seven survivors returned their own RAM/disk markers. See `cgroup-memory-accounting.md` and `../results/kvm-recovery-2026-10-30/persistent-cgroup-pressure-eight/`.

- Added structured per-vCPU CR0/CR2/CR3/CR4/EFER snapshots to the opt-in QMP register probe. A live two-vCPU clone test captured all five registers for CPU 0 and CPU 1 in both clones and passed existing GPR/GS and TPR-isolation checks. This records state but does not prove independent control-register writes. See `vcpu-register-state.md` and `../results/kvm-recovery-2026-10-30/vcpu-control-register-state-2vcpu.json`.
- A two-vCPU `IA32_TSC_AUX` probe passed for both clones and both vCPUs: each
  side wrote a distinct value, observed the sibling keep its prior value, then
  restored the original 0/1 values. Other MSR writes remain unknown. Evidence:
  `../results/2026-11-01/tsc-aux-state-isolation-two-clones.md`.

- After a `/tmp` attempt hit the tmpfs per-user quota despite passing `df`
  preflight, the post-refactor two-clone 128 MiB probe passed three sequential
  runs on ext4. All three passed identity, DHCP, RAM/disk isolation,
  template-integrity, and sibling-survival checks. Median clone PSS was
  137,058 KiB before and 169,813 KiB after an A-only write. Full repeated
  measurements are in `../results/2026-12-26/configurable-ram/README.md`; the
  failed `/tmp` run confirms `df` alone cannot prevent quota failures. Its
  evidence and retained scratch artifact list are in
  `../results/2026-12-26/configurable-ram/post-launch-config-quota-failure.json`.

- The Rust disk preflight now parses the caller's mount table and refuses
  output on known quota-enabled filesystems because remaining per-user quota
  cannot be measured. Mount selection, escaped mount paths, and the refusal
  decision have unit coverage. A live probe on `/tmp` returned the quota error
  before creating output or launching QEMU; see
  `../results/2026-12-26/configurable-ram/quota-preflight-refusal.json`. Quota-free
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
  `../results/2026-12-26/eight-clone-current/README.md`.

- Repeated the conventional-baseline versus template-clone comparison twice
  at 2, 4, 8, 16, and 32 guests with 128 MiB per guest, KSM off, and zero requested
  RAM divergence. Median aggregate QEMU process PSS ranged from 344,267.5 KiB
  for two conventional guests versus 112,223 KiB for clones to 2,634,259 KiB
  versus 602,619.5 KiB at sixteen guests, and 5,252,225.5 versus 1,161,081.5
  KiB at thirty-two. The before-divergence process-PSS ratio rose from 3.07×
  to 4.52×. Clone resume excludes template preparation;
  KVM/kernel memory is not included. The disk isolation workload deliberately
  writes a full 64 MiB region, so overlay allocation is not an idle-storage
  comparison. See `../results/2026-12-26/density-repeat-recovered/README.md` and
  the generated `density-summary.csv`.

- Repeated the 16-clone 128 MiB baseline-versus-template probe twice inside
  fresh delegated cgroup-v2 scopes. Median `memory.current` was 2,734,350,336
  bytes at ordinary-VM readiness and 762,462,208 bytes at clone readiness;
  clone `anon`, `file`, `kernel`, and `sec_pagetables` medians were
  584,945,664, 147,755,008, 28,049,408, and 3,440,640 bytes. Both scopes
  recorded zero OOM/max events. `memory.peak` is a cgroup-lifetime high-water
  mark, and cache charge differs between phases. This remains one-host,
  cgroup-scoped evidence, not complete host-memory accounting. Raw results:
  `../results/2026-12-26/cgroup-density-16/README.md`.

- A 32-clone 128 MiB cgroup-v2 probe passed once after the host showed
  7,044,144 KiB available against a 6,160,384 KiB runner threshold. Cgroup
  `memory.current` was 5,445,316,608 bytes for the ordinary baseline and
  1,377,800,192 bytes for clones; process PSS was 5,249,493 and 1,161,167 KiB.
  `memory.events` max/OOM counters stayed zero. The headroom margin was about
  864 MiB, so this result remains a single sample. Scoped charges are not a
  host-capacity claim. See `../results/2026-12-26/cgroup-density-32/README.md`.

- Added and ran an independent qcow2 block-layer COW experiment using QEMU
  11.1.4 `qemu-img`/`qemu-io`. Across 0/1/5/10/25/50/100% writes to A's
  64 MiB overlay, A's allocation grew from 200,704 to 67,379,200 bytes; B
  stayed at 200,704 bytes. Readback confirmed A's private prefix, A's
  unchanged backing suffix, B's original data, and an unchanged base SHA-256.
  This isolates overlay allocation from the VM probe's full-disk validation
  write, but is not guest-device evidence. Details and raw JSON:
  `../results/2026-12-26/disk-cow-controlled/README.md`.

- Extended the qcow2 probe with sparse 4 KiB writes distributed across selected
  64 KiB clusters. At 100% cluster coverage, 4 MiB of sectors were written
  while A allocated 67,379,200 bytes; B remained at 200,704 bytes and the base
  hash stayed unchanged. This exposes cluster-level allocation amplification
  for this layout, not a universal write-to-storage ratio. The probe unit tests,
  a fresh 1 MiB QEMU smoke run, and the pushed GitHub workflow passed. Results
  and reproduction: `../results/2026-12-26/disk-cow-controlled/README.md`.

- Repeated the RTC pause diagnostic on QEMU 11.1.4/Linux 6.18.68-1-lts: three
  trials each for `host`, `rt`, and `vm` clocks. All host/rt paused clones
  crossed their guest alarm deadline without observed alarm delivery; all vm
  paused clones delivered after resume. The running sibling delivered and
  answered PONG in every trial; RAM/disk isolation and template integrity also
  passed in all nine. The exact host/rt event-loss point remains unknown. The
  repeat harness now accepts a quota-free `--scratch-root` and retains failure
  JSON/artifacts for diagnosis. See `rtc-clock-experiment.md` and
  `../results/2026-12-26/rtc-pause-current/README.md`.

- Extended the sibling-timer probe's guest `LOCAL-TIMER-INTERRUPTS` response
  with per-CPU `LOC` counts while preserving the aggregate count. In six
  current-build trials, the running sibling's CPU 0 `LOC` counter increased by
  259–266 over the approximately 1.2-second pause interval, alongside 120–121
  timerfd expirations. RAM/disk isolation, QMP states, and PONG responsiveness
  passed. This records guest-visible local-timer counters; exact APIC pending
  state and paused-guest interrupt delivery remain unmeasured. Evidence:
  `../results/2026-12-26/sibling-timer-percpu-current/README.md`.

- Repeated the QMP keyboard/i8042 isolation probe on QEMU 11.1.4. A running
  `send-key` changed only A's guest counter (9→10); B stayed at 9. A send while
  both guests were paused showed no LAPIC IRR/ISR entry and neither guest
  counter changed after resume. The paused event may be dropped or held outside
  sampled state, so queued-interrupt behavior remains UNKNOWN. Raw evidence:
  `../results/2026-12-26/keyboard-irq-current/README.md`.

- Ran the sibling timer isolation sweep with two vCPUs per clone. Across all
  six directional trials, the running sibling accumulated 120–121 timerfd
  expirations and 261–276 aggregate `LOC` interrupts; both per-CPU counters
  were retained, and the sibling answered `PONG`. The per-CPU split differed
  by clone in this sample, so it is recorded without a scheduling explanation.
  Exact APIC timing and paused-guest pending state remain unknown. Evidence:
  `../results/2026-12-26/sibling-timer-percpu-2vcpu/README.md`.

- Expanded the cgroup probe CSV to expose additional `memory.stat` kernel
  subfields (`kernel_stack`, `pagetables`, `percpu`, slab subdivisions,
  `sock`, and `vmalloc`) and regenerated the 16-clone repeated summary from
  its two raw runs. Missing fields remain blank and overlapping counters are
  documented as non-additive. The raw JSON already preserves all fields
  supplied by the kernel; complete host-kernel accounting remains outside the
  cgroup scope. The cgroup unit suite passes; details:
  `../results/2026-12-26/cgroup-density-16/README.md`.

- Extended the Debian 13 image builder to install the guest agent and its
  systemd unit, the kernel modules, and the disk probe file. DHCP on eth0 uses
  the image's dhcpcd with option 61 set to `00` and the machine ID, and sshd
  starts on the first connection so that a frozen template holds no host key.
  All of this is configured but unverified: the image has not been booted, and
  the agent cannot check DHCP identity on Debian yet. Details:
  `debian-guest.md`.
  *Superseded 2026-12-31: the image was booted and the DHCP and offered-key
  checks were later VERIFIED; see the 2026-12-31 entry below.*

## 2026-12-31 Debian 13 identity, live-suite rerun, and status close-out

This entry records the final completion tasks. Earlier entries are not
rewritten; superseded statements carry a note instead.

- Debian exit codes: six probes of the `debian-2` image on 2026-12-30 recorded
  exit codes, all 0. The `--dhcp-identity` runs were VERIFIED and the control
  runs UNKNOWN. The 2026-12-27 Debian probes never recorded exit codes, so they
  are not counted as passes. Evidence:
  [`debian13-exit-code-repeat`](../results/2026-12-30/debian13-exit-code-repeat/README.md)
  (commit `6fc76ad`; README commit note corrected in `3099c4a`). That image
  predates the offered-key check.
- Offered SSH host keys: the guest agent reads the keys sshd offers over guest
  loopback with `ssh-keyscan`, and `densevm probe --ssh-offered-keys` (off by
  default) compares them with each clone's key files. Commits `3a05c09` and
  `3e7eb4f`.
- Debian 13 identity profile: `examples/debian/prepare.sh` now declares the
  identity profile (commit `a4ff00b`), so Debian probes run the DHCP step by
  default and refuse `--range`. Three probes of a new `debian-3` image all
  exited 0. In each run DHCP identity and offered SSH keys were VERIFIED, with
  six distinct offered fingerprints across the two clones. Evidence:
  [`debian13-identity-profile`](../results/2026-12-30/debian13-identity-profile/README.md)
  (results commit `37d084d`). The image metadata still reads
  `boot_tested: false`; it was not changed. Scope is in
  [`debian-guest.md`](debian-guest.md) (commit `4d3c725`).
- Live KVM suite on the final code: all 11 ignored tests passed in
  [`live-suite-final`](../results/2026-12-31/live-suite-final/README.md)
  (commit `2d5aaaa`). `summary.json` status is `passed`, no QEMU process
  remained, and `/sys/kernel/mm/ksm/run` was 0. The run used `37d084d`; HEAD
  moved to the docs-only `4d3c725` during the run. That README gives the Debian
  identity path as `results/2026-12-31/debian13-identity-profile/`. The correct
  path is `results/2026-12-30/debian13-identity-profile/`. The committed README
  was not edited.
- Power-loss durability: only crash-simulated publisher evidence exists.
  [`publisher-write-drop`](../results/2026-12-26/publisher-write-drop/README.md)
  used dm-flakey to drop writes at the block layer under ext4. Twenty of 20
  normal trials had zero violations. Twenty of 20 trials with fsync removed from
  a copy of the publisher lost acknowledged data. This is not a real power
  cut: drive caches, write reordering and torn sectors are untested, and the GC
  journal and clone records have no power-loss evidence. The README's statement
  that no unit tests exist for `write_drop_trials.py` is superseded by
  [`experiments/durability/test_write_drop_trials.py`](../experiments/durability/test_write_drop_trials.py)
  (commit `757a89a`).
- CI workflow: commits `8529c7c` and `cff9f95` add the host-memory and
  durability suites, ShellCheck coverage for `examples/debian` and
  `dhcp-eth0`, and the Debian builder test to `.github/workflows/tests.yml`.
  This entry does not record a GitHub run.
- Host-memory run (T7): COMPLETE. The sampler completed 12/12 probes on
  2026-12-31 for 8- and 16-VM baseline and clone windows. The idle-derived
  detection limit was 57,606 kB; 8 of 24 deltas exceeded it. The desktop's
  background load changed during the run, and the sampler's report explicitly
  treats below-limit deltas as inconclusive, not zero. The run does not
  attribute deltas to DenseVM or establish whole-host cost, so accounting
  remains PARTIAL. Full scope and raw measurements:
  [`host-memory-u`](../results/2026-12-31/host-memory-u/README.md).
- Verification for this entry: the Python suites in `tests.yml` were run with
  `python3 -m unittest discover` and all exited 0. No Rust file changed, so the
  Rust gates were not run for this entry.
- Still open, so the completion criterion stays in force: general KSM benefit;
  whole-host memory cost; maximum density (32 clones remain the largest
  measured run; probe/report acceptance is now 40, with RAM preflight);
  APIC and MSR state beyond the tested registers; distributions beyond Alpine
  and Debian 13; real power-loss durability; QEMU-version migration (only 11.1.4
  is installed); and TCG code sharing, which stays deferred.

## 2027-01-01 bounded swap-aware host-memory repeat

- Added `experiments/host-memory/sample.py --allow-swap`. The default remains
  RAM-only. Swap mode requires at least 2 GiB physical `MemAvailable` and at
  least 6 GiB combined `MemAvailable` plus `SwapFree`; it preserves DenseVM's
  own per-probe RAM preflight, records swap in each sample, and stops after
  2 GiB of additional swap use. Tests cover thresholds, missing swap, sample
  fields, and cap-triggered probe cleanup. All 28 host-memory tests passed.
- A temporary 8 GiB swapfile was activated without changing boot
  configuration. The swap-aware run completed 12/12 probes across six
  balanced-order blocks at 8 and 16 clones. All 24 VM windows were measured;
  four baseline deltas exceeded the 186,302 kB idle-derived limit, while no
  clone delta exceeded it. Peak additional swap use was 1,899,468 kB. The run
  was on a desktop with changing background load; it does not establish
  VM-attributable cost and is not comparable to the RAM-only result.
  Evidence: [`host-memory-swap-repeat-1`](../results/2027-01-01/host-memory-swap-repeat-1/README.md).
- `scripts/ci-local.sh` passed after the sampler change. Code and test change
  was committed as `bccc3b1` and pushed to `main`.

## 2027-01-01 density limit extension attempt

- Raised the live probe, baseline, and report parser count ceiling from 32 to
  40; the existing physical RAM preflight still governs starts. The 33-clone,
  64 MiB attempt passed that preflight but the first VM failed to report
  `READY`, so no measurement was produced. At 128 MiB the preflight requires
  about 6.0 GiB, above available physical RAM on this host during the attempt.
  Evidence and checksums: [`density-33-64`](../results/2027-01-01/density-33-64/README.md).
- `cargo test`, `cargo fmt --check`, and `cargo clippy --all-targets
  --all-features -- -D warnings` passed. Count 41 is rejected with the new
  explicit 2–40 range.
