# Current-build RTC alarm during clone pause

The ignored `probe_records_guest_rtc_alarm_delivery_with_virtual_clock`
integration test passed on QEMU 11.1.4 / Linux 6.18.68-1-lts on 2026-12-26.
The test configured `-rtc clock=vm` on the template and both clones. It first
observed a five-second RTC alarm in both running guests, then armed another
alarm and QMP-paused both clones for seven seconds. After resume, both guests
reported `RTC_AF` and one interrupt event. The full raw JSON is
[`vm-clock-alarm-pause-resume.json`](vm-clock-alarm-pause-resume.json).

This is one synthetic-guest sample for `clock=vm`. It establishes that this
alarm path delivered after resume in this configuration, not exact interrupt
timing or behavior under other QEMU clock modes. Both clones resumed in
19,307 ms in this probe.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  probe_records_guest_rtc_alarm_delivery_with_virtual_clock -- --ignored --exact --nocapture
```

The temporary test directory was removed after its JSON was copied into this
repository, to release the host user's storage quota. The reproduction
command creates a fresh output directory.
