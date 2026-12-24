# LAPIC IRR/ISR observation during paused keyboard send

The updated KVM integration test passed first with one vCPU, then with two
vCPUs. Both clones were paused, QMP sent a key to A, and QEMU LAPIC IRR/ISR
were sampled before and after. The two-vCPU run queried CPU 0 and CPU 1 in
both clones; all observed IRR/ISR states were empty. No pending IRR was
observed, so queued-maskable-interrupt behavior remains UNKNOWN. After resume,
the paused send did not increment the guest i8042 interrupt counter in either
VM; a subsequent normal send incremented A only.

This establishes target-only delivery for the tested running PS/2 path and
records empty LAPIC state at these paused snapshots. It does not prove how a
pending interrupt would be queued or delivered. One-vCPU and two-vCPU raw
results are retained here.
