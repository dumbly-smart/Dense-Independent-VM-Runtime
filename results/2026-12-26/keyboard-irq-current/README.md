# Current-build QMP keyboard interrupt observation

This two-clone KVM probe ran on QEMU 11.1.4 and Linux 6.18.68-1-lts. A
running QMP `send-key` changed clone A's guest i8042 interrupt count from 9 to
10; clone B stayed at 9. With both guests paused, another `send-key` caused no
observed pending LAPIC IRR/ISR entry, and after resume neither guest's i8042
count changed. The probe's isolation checks passed.

| Guest | Before | After running send to A | After paused send and resume |
| --- | ---: | ---: | ---: |
| A | 9 | 10 | 9 |
| B | 9 | 9 | 9 |

The QEMU LAPIC snapshots showed no ISR or IRR entry before or after the paused
send. The experiment therefore does not establish whether a paused keyboard
event is queued, discarded, or represented elsewhere in the device model. It
covers one synthetic guest, one PS/2 keyboard path, and one QEMU/kernel pair;
other devices and queued-interrupt behavior remain unknown.

Raw output: [`result.json`](result.json). Reproduce on a host with working
QEMU/KVM and sufficient memory headroom:

```sh
cargo run -- probe \
  --skip-guest-oom \
  --maskable-interrupt-isolation \
  --divergence-percent 0 \
  --out /path/to/new-output
```
