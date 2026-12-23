# DenseVM Remaining Research Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Complete the DenseVM prototype's remaining correctness, realistic-guest, and reproducible-evaluation work without claiming unmeasured semantics or savings.

**Architecture:** Keep one QEMU/KVM process per guest and preserve the current immutable shared-RAM plus per-clone qcow2-overlay model. Extend the probe and guest tooling in independently testable slices, separating host capability reporting, synthetic mechanism tests, and distribution-specific integration. Every optimization remains optional until its correctness and cost are measured.

**Tech Stack:** Rust, QEMU/QMP, KVM, Linux procfs/sysfs, qcow2, shell experiment harnesses, JSON results, Markdown research records.

**Spec:** `docs/design.md`, `docs/milestone1.md`, `docs/semantic-differences.md`, and the original DenseVM project requirements.

## Global Constraints

- Each clone remains a separate QEMU process with independent vCPU and device state.
- The template RAM and base disk are immutable while clones exist; each clone has a private RAM mapping and qcow2 overlay.
- Never alter global KSM settings without preserving and restoring the prior value.
- Never infer physical savings from configured RAM or RSS alone; report PSS and disclose unmeasured kernel overhead.
- Any unverified semantic property remains `UNKNOWN` or `PARTIAL`.
- Experiments must preflight host memory and stop before uncontrolled OOM risk.
- Guest identity must be unique before clones share a network; deterministic probe tokens are not cryptographic entropy.

## Review Focus

- Missing or incompatible QEMU/KVM/KSM features should yield actionable capability errors, not partial-success claims.
- Failed restore or guest probe must clean up only the QEMU processes/artifacts created by that run.
- Disk overlays must not silently depend on a moved or replaced backing path.
- A clone crash, reboot, memory pressure event, or disk write must not mutate sibling state.
- Results from global KSM counters or old QEMU/kernel versions must not be attributed solely to DenseVM.

---

### Task 1: Refresh host capability and reproducibility record

**Files:**
- Modify: `src/inspect.rs`, `src/cli.rs`
- Modify: `docs/design.md`, `results/README.md`
- Test: existing Rust unit/integration tests

**Interfaces:**
- Consumes: existing QEMU/QMP and host inspection functions.
- Produces: explicit machine-readable host capability/version metadata used by every experiment result.

- [x] Add tests for unavailable `/dev/kvm`, missing `x-ignore-shared`, and unavailable KSM counters; assert each is reported as unsupported rather than accepted.
- [x] Run the capability tests; synthetic negative cases cover unavailable features without changing host state.
- [x] Record current kernel, QEMU, qemu-img, page size, KVM, QMP capabilities, and KSM availability in result metadata.
- [x] Run `cargo test --all-targets` and save a capability report without changing global host configuration.
- [x] Commit the capability-reporting change (`c2a7ff0`).

### Task 2: Make clone identity rotation real and network-safe

**Files:**
- Modify: `experiments/cow-memory/guest-init.rs`, `src/probe.rs`, `src/qmp.rs`
- Modify: `docs/semantic-differences.md`
- Test: guest protocol and identity tests

**Interfaces:**
- Consumes: per-clone metadata and existing vmgenid/MAC assignment.
- Produces: a pre-network identity preparation protocol with explicit supported identity fields and failure status.

- [x] Add tests for distinct clone identities and guest rejection of identity/network setup before entropy preparation.
- [x] Define guest-side machine-id and OpenSSH host-key actions; DHCP remains explicitly UNKNOWN because the fixture has no DHCP client.
- [x] Implement the protocol with fresh host-kernel entropy credited/reseeded in the guest before key generation and NIC hotplug.
- [x] Build an opt-in Alpine identity fixture and validate clone machine-id/hostname, inherited OpenSSH host-key regeneration, and actual DHCP option 61 packet contents and lease acquisition before application traffic. Raw evidence: `results/2026-10-24/identity-validation-2.json`.
- [x] Directly observe the guest kernel's reaction to a VMGenID change. Both Alpine identity-validation clones logged one VMGenID-triggered CRNG reseed event over the template baseline before explicit host entropy injection. This closes the tested kernel path only; it says nothing about userspace PRNG consumers. Evidence: `results/2026-10-24/identity-validation-2.json`.
- [x] Document image prerequisites and remaining SSH/DHCP validation gaps.

### Task 3: Re-run and extend controlled RAM divergence measurements

**Files:**
- Modify: `experiments/divergence/run.sh`, `src/probe.rs`, `src/metrics.rs`
- Create: `results/divergence/` machine-readable run outputs and summary
- Test: divergence argument and aggregation tests

**Interfaces:**
- Consumes: `--divergence-percent`, clone PSS/smaps, host metadata.
- Produces: reproducible 0/5/10/25/50/100% divergence dataset, including baseline and run environment.

- [x] Add unit/CLI coverage for percentage parsing and page-count selection; reject out-of-range values.
- [x] Run tests and verify invalid percentages fail before launching VMs.
- [x] Execute the six-point sweep under the probe's conservative memory preflight, recording PSS, RAM mapping pages, clone-ready latency, and host versions.
- [x] Generate a measured summary and SVG plot; all six points completed.
- [x] Commit harness/results separately from large runtime artifacts (`47ca274`).

### Task 4: Validate scale, multi-clone isolation, and disk lifecycle

**Files:**
- Modify: `src/probe.rs`, `src/inspect.rs`, `docs/milestone1.md`
- Create: scale/isolation result records
- Test: adversarial clone and backing-path tests

**Interfaces:**
- Consumes: clone-count probe and per-overlay inspection.
- Produces: live 2/4/8 clone measurements and an auditable isolation matrix.

- [x] Add tests for stale backing paths and unique overlay ownership.
- [x] Run them to confirm invalid chains are rejected.
- [x] Exercise RAM, disk, MAC, reboot, QEMU-process-kill, OOM, and guest-crash isolation at safe counts; crash is tested with three clones.
- [x] Save matched synthetic 2/4/8/16 clone PSS, private/shared pages, storage, clone latency, and cleanup outcomes. A 32-clone request was refused before QEMU launch by memory preflight and is recorded as unmeasured.
- [x] Update milestone acceptance status from live evidence.

### Task 5: Measure KSM as a separate optional experiment

**Files:**
- Modify: `src/ksm.rs`, `src/cli.rs`, `docs/semantic-differences.md`
- Create: KSM experiment output/summary
- Test: KSM prior-state restoration and telemetry parsing tests

**Interfaces:**
- Consumes: current KSM status/counter sampler.
- Produces: isolated template-COW versus template-COW-plus-KSM comparison with configuration provenance.

- [x] Add tests that unsupported counters and failed writes preserve the previous global KSM state.
- [x] Verify failure paths without changing host-global KSM settings.
- [x] Add a paired COW-only/KSM runner, read-only permission/state preflight, comparable-run summary, and tests for PSS/counter aggregation and missing values. The local preflight is saved under `results/2026-10-24/ksm-comparison-blocked/`.
- [x] Complete a bounded nested-KVM paired pilot using a disposable QEMU 11.0.5 build pinned to `pc-q35-11.0`. The guest KSM setting returned to its original `run=0`; positive KSM counter deltas were observed inside the guest. This does not close the native-host KSM measurement. Evidence: `results/2026-12-24/nested-ksm/README.md`.
- [x] Run and validate a nested two-clone divergence sweep at 0/5/10/25/50/100% of the 32 MiB guest test region. Verify page counts, raw isolation, KSM restoration, re-summarized pairs, checksums, and retain rejected attempts. This supplies nested guest evidence only; it does not close native-host KSM. Evidence: `results/2026-12-24/nested-ksm/divergence-sweep/README.md`.
- [ ] **Native-host run blocked by host permission:** Run the paired comparison on the host and restore the original setting on success, error, and handled interruption. The harness supports `--sudo-ksm`, which uses sudo only for the sysfs switch and keeps QEMU unprivileged; cleanup refuses to overwrite a concurrent unexpected host state. A fresh 2026-11-14 check found `run=0`, `/sys/kernel/mm/ksm/run` root-owned mode `0644`, and no administrative access; the 2026-12-24 nested pilot also verified host `run=0` before and after. `SIGKILL`/host failure can bypass shell cleanup. Evidence: `results/2026-11-14/ksm-permission-check.json` and `results/2026-12-24/nested-ksm/host-run.json`.
- [ ] **Native-host metrics blocked by host permission:** Collect native PSS, pages_shared/pages_sharing/pages_unshared/pages_volatile, and ksmd CPU ticks. The nested-KVM pilot and divergence sweep measured these inside the disposable guest and document their scope, but do not measure native-host KSM merges or host ksmd cost.
- [x] Document side-channel and operational trade-offs and commit.

Positive native-host KSM measurement remains blocked: `/sys/kernel/mm/ksm/run`
is root-writable only and noninteractive sudo is unavailable. The 2026-12-24
nested pilot and six-point divergence sweep observed guest KSM counter changes
and restored the guest setting, while the outer host remained at `run=0`; see
`results/2026-12-24/nested-ksm/README.md` and
`results/2026-12-24/nested-ksm/divergence-sweep/README.md`.
The paired runner and summarizer are implemented and tested, but native
activation and merge telemetry require host administrative access. Existing
guard and failure-path tests pass, and side-channel/operational trade-offs are
documented.

### Task 6: Validate idle CPU sampling and explicit parking

**Files:**
- Modify: `src/probe.rs`, `src/qmp.rs`, `docs/semantic-differences.md`
- Create: parking experiment results
- Test: state-transition and resume-after-failure tests

**Interfaces:**
- Consumes: explicit stop/resume mode and process CPU tick sampling.
- Produces: live idle-vs-parked CPU data and documented guest-visible pause semantics.

- [x] Test failed stop and failed resume states, plus child cleanup that affects only owned QEMU processes.
- [x] Run state-transition tests and verify unexpected states are surfaced.
- [x] Measure idle and explicitly parked clones over equal intervals, resume latency, guest wall-clock, and `/proc/uptime` around a pause. Timerfd, RTC epoch, and separate RTC alarm trials were added; post-resume counters cannot isolate delivery timing within the pause.
- [x] Add a guest `CLOCK_MONOTONIC` timerfd counter and collect pre-pause/post-resume expiration samples in repeated live two-clone runs. The samples do not isolate expiration delivery during the paused interval or count APIC interrupts. Four RTC alarm probes found successful running controls but missed all eight paused-trial alarms on QEMU 11.1.2 / Linux 7.2.11.
- [x] Record guest `/proc/interrupts` local-timer (`LOC`) totals and RTC `since_epoch` before pause and after resume. The tested QEMU RTC epoch advanced with wall time; exact in-pause interrupt delivery remains unknown. Timeout diagnostics showed RTC time later than the alarm with `alarm_IRQ: yes` and `alrm_pending: no`; this narrows but does not identify the failing QEMU device/IRQ step. Data: the four `results/2026-10-24/rtc-alarm-pause-2*.json` records.
- [x] State clearly that parking is not semantically equivalent to continuous execution; automatic detection and packet wake remain out of scope.
- [x] Commit code, data, and documentation.

### Task 7: Add an ordinary Linux guest integration and security-range topology

**Files:**
- Create: `examples/` guest provisioning and isolated network configuration
- Modify: `src/probe.rs`, `docs/design.md`, `docs/semantic-differences.md`
- Test: integration tests requiring an explicitly configured guest image

**Interfaces:**
- Consumes: identity protocol, template/clone flow, qcow2 backing model.
- Produces: documented supported distro image workflow and independent target NICs behind a controlled range network.

- [x] Specify explicit prepared guest paths and validate image metadata/hashes; the workflow does not download or alter host images implicitly.
- [x] Clone NIC attachment and range network configuration occur only after identity preparation; live range runs verify connectivity after that gate.
- [x] Boot Alpine to a stable service/login checkpoint, clone multiple targets, and verify machine identity, disk, RAM, processes, and range connectivity. SSH keys and DHCP are absent from this image and remain unverified.
- [x] Record image hashes, package/service configuration, host capabilities, and semantic unknowns.
- [x] Commit reproducible scripts/configuration and bounded result summaries.

### Task 8: Complete workload, resource, and adversarial evaluation

**Files:**
- Modify: `src/metrics.rs`, `src/probe.rs`, `docs/semantic-differences.md`
- Create: benchmark workload harnesses and results
- Test: aggregation/parser tests plus opt-in live integration tests

**Interfaces:**
- Consumes: baseline, clone, host metadata, disk and memory metrics.
- Produces: comparable measurements for idle/active CPU, I/O latency, network throughput, OOM/crash/reboot behavior, and declared unmeasured kernel overhead.

- [x] Add deterministic unit tests for metric aggregation and missing samples.
- [x] Verify unavailable values are errors rather than zero.
- [x] Run matched conventional and DenseVM workloads at safe counts; collect CPU, I/O, network, clone latency, PSS, disk allocation, OOM, crash, reboot, and process-kill results.
- [x] Add bounded OOM/crash/reboot/network adversarial checks with guest memory capped and sibling liveness checked. Device/register-level coverage remains partial.
- [x] Publish raw JSON and interpretations without treating configured RAM as physical savings.
- [x] Add optional delegated cgroup-v2 accounting for `memory.current` and `memory.stat` at baseline and clone snapshots; collect two live runs and document page-cache/kernel-accounting limits. Evidence: `results/2026-10-24/cgroup-memory-summary.json`.
- [x] Capture x86-64 general-purpose registers and distinct user GS-base values from two running clones through QMP while they execute distinct seeded workloads; preserve the raw monitor output and keep other MSR/APIC state explicitly open. Evidence: `results/2026-10-24/vcpu-register-state-2.json`.
- [x] Add an opt-in guest LAPIC TPR divergence probe. Initial repeated x2APIC MSR runs observed A's subpriority write without changing B, then B's write without matching A; both original values were restored and the MMIO false-readback failure was preserved. A later QEMU 11.1.2 two-vCPU run selected and verified CPU 0 and CPU 1 separately. APIC registers beyond TPR and pending interrupts remain open. Evidence: `results/2026-10-24/lapic-tpr-divergence-2.json`, `lapic-tpr-divergence-2-run2.json`, and `results/kvm-recovery-2026-10-30/lapic-tpr-per-vcpu.json`.
- [x] Correct process-isolation evidence reporting: synthetic guest results now mark the check not requested; disk-backed guest probes check every clone. A four-clone Alpine run confirms only clone-000 contains the test process. Historical pair-only multi-clone results are marked partial. Evidence: `results/2026-10-24/process-isolation-4.json`.
- [x] Commit workloads, results, and semantic status updates.

### Task 9: Close project status and defer unsupported research branches honestly

**Files:**
- Modify: `README.md`, `docs/milestone1.md`, `docs/semantic-differences.md`, `docs/tcg-sharing-feasibility.md`

**Interfaces:**
- Consumes: all verified result files and test outcomes.
- Produces: status matrix separating implemented, experimentally demonstrated, unknown, and deferred work.

- [x] Cross-check project requirements against live results, automated tests, or explicit unknown/deferred status.
- [x] Measure a bounded two-generation template-tree migration/COW proof after one-level COW passed; defer persistent tree management and TCG execution-code sharing pending broader compatibility evidence.
- [x] Run formatting, the full unit/integration suite, and all three available safe KVM integration tests; list unavailable host/image prerequisites in the status documents.
- [x] Commit the final evidence-backed status.
