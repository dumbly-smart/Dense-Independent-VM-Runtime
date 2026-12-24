# Current-build two-vCPU register snapshot

The KVM integration test now explicitly requests two vCPUs and passed. Both clones reported 32 GPR values across CPU 0 and CPU 1, plus CR0/CR2/CR3/CR4/EFER per CPU. The capture found differing GPRs across clones and matched each workload's user GS base on CPU 0. These are snapshots from one paused execution point; they do not test independent writes to control registers/MSRs or full CPU-state equivalence. Raw result is retained.
