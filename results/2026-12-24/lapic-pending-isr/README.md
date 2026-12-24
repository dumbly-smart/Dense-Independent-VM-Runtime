# LAPIC IRR/ISR observation during paused keyboard send

The updated KVM integration test passed. Both clones were paused, QMP sent a key to A, and QEMU LAPIC IRR/ISR were sampled before and after. The parser reported ISR empty for A and B before/after. No pending IRR was observed, so queued-maskable-interrupt behavior remains UNKNOWN. After resume, the paused send did not increment the guest i8042 interrupt counter in either VM; a subsequent normal send incremented A only.

This establishes target-only delivery for the tested running PS/2 path and records empty ISR at these paused snapshots. It does not prove how a pending interrupt would be queued or delivered. Raw result and checksum are retained here.
