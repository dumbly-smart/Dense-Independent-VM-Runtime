# Two-vCPU paused keyboard-send LAPIC snapshot

The updated ignored KVM integration test passed with two vCPUs per clone. QMP paused both VMs and sent a key to A; the probe sampled LAPIC IRR and ISR on CPU 0 and CPU 1 in both clones before/after. All eight IRR/ISR observations were empty. No queued interrupt was observed, so pending interrupt behavior remains UNKNOWN. After resume the paused key did not increment either guest i8042 counter; the subsequent running key incremented A only. This is state sampling at one pause boundary, not a proof of queued-interrupt isolation.
