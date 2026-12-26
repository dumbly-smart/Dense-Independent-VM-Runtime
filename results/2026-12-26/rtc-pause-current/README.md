# Current-build RTC pause diagnostics

Nine two-clone KVM diagnostics ran on QEMU 11.1.4 and Linux 6.18.68-1-lts,
three each with QEMU RTC clocks `host`, `rt`, and `vm`. Each trial paused clone
A through QMP for approximately seven seconds, then sampled for twelve seconds
after resume while clone B continued running. Alarm delivery was classified
from the guest RTC alarm worker's event and `RTC_AF` flag, not from generic RTC
interrupt counts alone.

| RTC clock | Paused A delivered | Paused A classification | B delivered and answered PONG | Pause range |
| --- | ---: | --- | ---: | ---: |
| `host` | 0/3 | Guest RTC passed the alarm deadline; worker remained armed; no alarm pending | 3/3 | 7,011–7,014 ms |
| `rt` | 0/3 | Guest RTC passed the alarm deadline; worker remained armed; no alarm pending | 3/3 | 7,013–7,017 ms |
| `vm` | 3/3 | Alarm event or `RTC_AF` observed after resume | 3/3 | 7,011–7,015 ms |

All nine probes also passed their RAM isolation, disk isolation, and template
RAM immutability checks. The repeating result is consistent with paused virtual
RTC time preserving a future alarm, while host and monotonic clocks advance
past the alarm during QMP stop without a guest-visible delivery afterward.
It does not identify the exact point of loss inside QEMU's RTC/device state,
interrupt injection, or guest handling. This is one host, QEMU build, kernel,
and synthetic guest profile; it does not generalize to other pause mechanisms,
devices, distributions, or versions.

Machine-readable summary: [`summary.json`](summary.json). Each clock/trial
directory contains a full raw `result.json`. `SHA256SUMS` covers the summary,
README, and raw results.

Reproduce with an existing quota-free scratch directory:

```sh
python3 experiments/rtc/repeat.py \
  --out /path/to/rtc-results \
  --trials-per-mode 3 \
  --scratch-root /path/to/existing-scratch-directory
```
