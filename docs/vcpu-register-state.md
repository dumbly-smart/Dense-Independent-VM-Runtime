# vCPU register state sampling

`densevm probe` includes an opt-in integration test that checks whether two
restored QEMU/KVM clones expose independent general-purpose register state.
Each clone runs a different seeded arithmetic workload and reports that the
workload is active. The host then pauses each QEMU process through QMP and asks
the QEMU HMP command `info registers` for the saved x86-64 CPU state. Both
clones resume and must finish their workloads.

The experiment reads QEMU's reported register state; it does not inspect KVM
kernel structures. The default machine has one vCPU per guest; the probe now
accepts `--vcpus 1..4` and applies that count to conventional baselines, the
frozen template, and restored clones. QMP `info registers -a` returns a block
for each vCPU. DenseVM records GPRs and CR0, CR2, CR3, CR4, and EFER in
per-CPU-keyed maps. Each guest sets a different user GS base (`0x11110000` or
`0x22220000`) in its workload thread; the probe matches that value to the
vCPU whose QEMU-reported CPL is 3. The distinct GS bases and seeded GPR values
show sampled per-vCPU state. Control-register and EFER values are observations
only: matching values do not establish whether independent writes to them
would remain isolated.
Sampling/resume did not prevent the workloads or ordinary RAM/disk isolation
checks from completing.

Two repeated two-vCPU KVM runs saved and restored a template into two clones
with `-smp 2` on every process. Both runs passed RAM/disk isolation, unique
identity, vCPU0 register sampling, and sibling-survival checks. The raw records
are `results/vcpu-multi2/result.json` and
`results/vcpu-multi2-run2/result.json`. QEMU's HMP output contained only
`CPU#0`, so this proves the multi-vCPU restore path ran, not independent
register state for vCPU1. The sample does not verify every part of architectural
CPU state. Independent control-register writes, MSR writes beyond IA32_TSC_AUX, APIC
registers beyond TPR and pending interrupts remain unmeasured. The later
per-vCPU TPR experiment below checks that register on both vCPU indexes. The
result preserves the full HMP output for inspection, while the structured
parser records per-CPU GPR and control-register values plus the workload's GS
base. QEMU's output format can vary by version and architecture. Do not treat
these sampled states as exhaustive proof of all CPU-state isolation.

A further QEMU 11.1.2 run added structured CR0/CR2/CR3/CR4/EFER snapshots for
CPU 0 and CPU 1 in both two-vCPU clones. The values are present in the raw
result, and the per-vCPU LAPIC TPR mutation sequence passed for both CPU
indexes. This proves that the monitor parser observes those fields for each
vCPU and separately tests TPR writes; it does not prove isolation of
independent control-register or EFER writes. Raw result:
[`vcpu-control-register-state-2vcpu.json`](../results/kvm-recovery-2026-10-30/vcpu-control-register-state-2vcpu.json).

The opt-in register probe also requests QEMU HMP `info lapic` for each paused
clone. Two repeated live two-clone runs captured LAPIC state from both guests;
within each run, the dumps were identical and both reported `TPR 0x10`. This
confirms that QEMU returned consistent LAPIC snapshots for both paused clones,
but alone does not prove independent APIC state.

## LAPIC task-priority register divergence

The opt-in `--lapic-tpr-state` experiment writes each guest's LAPIC task
priority register and captures it with QEMU `info lapic`. It tries the guest
x2APIC TPR MSR first and falls back to xAPIC MMIO. Both successful runs used
the MSR path. Each guest began at TPR `0x10`. DenseVM set clone A's TPR to
`0x11`; QMP then reported A at `0x11` and B still at `0x10`. It next set B to
`0x12`; QMP reported B at `0x12`, while A had returned to `0x10` during the
intervening guest execution. This is consistent with Linux rewriting TPR as
the guest runs. It did not show B's value appearing in A. Both clones were
then restored to `0x10`, verified through QMP. The transitions repeated in
two runs; RAM/disk isolation and sibling survival passed in each.

The experiment changes only TPR's subpriority bits. Intel documents TPR bits
7:4 as the task-priority class and bits 3:0 as the sub-class; the sub-class
does not control interrupt delivery. This keeps the priority class unchanged
while giving each guest a distinct observable TPR value ([Intel SDM, APIC
TPR/PPR description](https://cdrdv2-public.intel.com/874240/325462-090-sdm-vol-1-2abcd-3abcd-4.pdf)).
The initial results demonstrate independent TPR writes for the tested
one-vCPU QEMU/KVM configuration. A later probe extended the test to two-vCPU
guests: the guest writes `/dev/cpu/N/msr` and QMP's
`human-monitor-command` `cpu-index` selects the matching LAPIC snapshot. A
QEMU 11.1.2 run tested CPU 0 and CPU 1 independently in both clones, observed
the same isolation sequence on each, and restored all original values. The
guest uses the x2APIC MSR path for CPU 1; xAPIC MMIO fallback is deliberately
limited to CPU 0. This does not establish isolation for other LAPIC registers,
pending interrupts, or other MSRs.

A fresh current-build rerun on 2026-12-24 passed the same two-vCPU sequence
with QEMU 11.1.4 / Linux 6.18.68-1-lts. Both CPUs began at TPR `0x10`; A's
write to `0x11` stayed private while B stayed at `0x10`, B's write to `0x12`
stayed private while A returned to `0x10`, and both restored to `0x10`. Raw
per-vCPU LAPIC snapshots are in
[`current two-vCPU run`](../results/2026-12-24/lapic-tpr-two-vcpu-current/README.md).
This refreshes the TPR evidence only; the limits above still apply.

The register-snapshot integration test was also corrected to request two
vCPUs explicitly (it previously exercised only the default one-vCPU case).
The current QEMU 11.1.4 / Linux 6.18.68-1-lts run passed and recorded 32 GPR
values across CPU 0 and CPU 1, plus CR0/CR2/CR3/CR4/EFER for each CPU in both
clones. The workload's user GS base was observed on CPU 0. These are paused
snapshots, not independent writes to those registers. Raw data:
[`current two-vCPU register run`](../results/2026-12-24/vcpu-register-state-two-vcpu/README.md).

The current-build two-vCPU `IA32_TSC_AUX` isolation integration also passed.
Each guest CPU received distinct values in clones A and B; writes to one clone
left the sibling's value unchanged, and all original CPU 0/CPU 1 values were
restored. This checks one MSR only. See
[`TSC_AUX result`](../results/2026-12-24/tsc-aux-two-vcpu/README.md).

An earlier `/dev/mem`-only attempt read back the value from its mapping but
QEMU continued to report TPR `0x10`; that raw failed observation is retained
separately. A first task-priority-class attempt also timed out on the guest
serial console, so the final experiment changes only subpriority bits.

Raw results: [`results/2026-10-24/vcpu-register-state-2.json`](../results/2026-10-24/vcpu-register-state-2.json),
[`results/2026-10-24/vcpu-register-state-lapic-2.json`](../results/2026-10-24/vcpu-register-state-lapic-2.json),
[`results/2026-10-24/vcpu-register-state-lapic-2-run2.json`](../results/2026-10-24/vcpu-register-state-lapic-2-run2.json),
[`results/2026-10-24/lapic-tpr-divergence-2.json`](../results/2026-10-24/lapic-tpr-divergence-2.json),
[`results/2026-10-24/lapic-tpr-divergence-2-run2.json`](../results/2026-10-24/lapic-tpr-divergence-2-run2.json),
and [`results/2026-10-24/lapic-tpr-divergence-mmio-noeffect-2.json`](../results/2026-10-24/lapic-tpr-divergence-mmio-noeffect-2.json).
The per-vCPU follow-up is [`results/kvm-recovery-2026-10-30/lapic-tpr-per-vcpu.json`](../results/kvm-recovery-2026-10-30/lapic-tpr-per-vcpu.json).


A QEMU 11.1.3 two-vCPU follow-up wrote distinct `IA32_TSC_AUX` values
through `/dev/cpu/N/msr` in both clones. For both CPU indexes, the sibling
retained its original value after each write and both originals were restored.
This verifies this one MSR in the tested guest only; it does not prove isolation
for the rest of the MSR set. See
[`the 2026-11-01 two-vCPU result`](../results/2026-11-01/tsc-aux-state-isolation-two-clones.md).
