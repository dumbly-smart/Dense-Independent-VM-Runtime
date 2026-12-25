# Current-build per-vCPU LAPIC TPR isolation

The ignored `clones_keep_guest_lapic_tpr_writes_private` integration test
passed on QEMU 11.1.4 / Linux 6.18.68-1-lts on 2026-12-26. The test used two
two-vCPU KVM clones and changed the x2APIC Task Priority Register (TPR) on
each vCPU in turn. Raw QMP and guest output are in
[`two-vcpu-tpr-isolation.json`](two-vcpu-tpr-isolation.json).

For both CPU 0 and CPU 1, both guests started with TPR `0x10`. Writing `0x11`
in clone A left clone B at `0x10`; writing `0x12` in B left A at `0x10`.
Both values were then restored to `0x10`. The test also captured CR0, CR2,
CR3, CR4, and EFER on both CPU indexes in each clone. Two clones resumed in
10,301 ms.

This is evidence for clone-private x2APIC TPR writes on two vCPUs for this
QEMU, kernel, and synthetic guest. It does not cover other APIC registers,
pending interrupts, timer delivery, or all MSRs. Those remain separate
semantic questions.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  clones_keep_guest_lapic_tpr_writes_private -- --ignored --exact --nocapture
```

The temporary test directory was removed after its JSON was copied into this
repository, to release the host user's storage quota. The reproduction
command creates a fresh output directory.
