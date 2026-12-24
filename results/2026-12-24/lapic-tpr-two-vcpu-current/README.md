# Current-build two-vCPU LAPIC TPR isolation

The ignored KVM integration test passed with two vCPUs per clone. The probe targeted CPU 0 and CPU 1 independently, wrote distinct TPR values in A and B, sampled QEMU `info lapic` after each write, and restored both original values. Full per-vCPU LAPIC snapshots are in `result.json`. This proves isolation for the tested TPR writes and clone pair; it does not establish independence for every APIC register or pending interrupt state.
