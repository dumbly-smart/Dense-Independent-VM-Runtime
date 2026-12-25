# Current-build paused-clone timer behavior

The ignored `parked_clones_report_guest_timerfd_samples` integration test
passed on QEMU 11.1.4 / Linux 6.18.68-1-lts on 2026-12-26. It recorded guest
timerfd, `/proc/uptime`, realtime, RTC epoch, and local timer interrupt
readings around the pause/resume experiment. The raw JSON is
[`paused-clone-timer-samples.json`](paused-clone-timer-samples.json).

Each guest's 10 ms timerfd count increased from 5 to 7 across the sampled
pause interval. The observed guest uptime deltas were 10 ms, realtime deltas
were 7–8 ms, and RTC epoch values advanced by one second. The JSON also
records local timer-interrupt counter deltas of 7 and 8. The two clones
resumed in 359 ms in this run.

This is one synthetic-guest sample and the counters are read before and after
QMP pause/resume boundaries; it does not establish exact timer or APIC
delivery timing. It does show why pausing must be documented as a guest-time
semantic change, rather than described as equivalent to continuously running
hardware.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  parked_clones_report_guest_timerfd_samples -- --ignored --exact --nocapture
```

The temporary test directory was removed after its JSON was copied into this
repository, to release the host user's storage quota. The reproduction
command creates a fresh output directory.
