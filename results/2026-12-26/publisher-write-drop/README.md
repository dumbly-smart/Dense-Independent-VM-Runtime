# Publisher write-drop trials (publish_atomically, ext4 on dm-flakey)

## Result

- **Normal trials: PASS.** 20 of 20 trials had zero violations. These trials covered 1547 acknowledged pre-cut publishes, and every one was present with a matching payload sha256 after remount. `e2fsck -fn` returned 0 in all 20 trials.
- **Negative controls (fsync disabled in a copy of the publisher): losses observed in 20 of 20 trials.** Zero of 24478 pre-cut acknowledged publishes were intact. In 15 trials the trial directory itself was absent after remount. In the others, acknowledged names were missing or incomplete, and partial final names were visible. The controls are therefore not inconclusive.
- Overall: **PASS** under the pass rule (normal zero violations AND controls at least one loss). The result covers only the boundary listed below.

## What was tested

- `experiments/template-tree/probe.py` `publish_atomically` (unmodified repo file, sha256 `dc2c031b...`, see `metadata.json`). It builds into a staging dir, fsyncs the tree, renames, then fsyncs the parent. The publisher is `experiments/durability/write_drop_trials.py publish`. It publishes synthetic artifacts (a 4-32 KiB payload plus two 4 KiB parts and a manifest) in a loop. After each publish returns, it appends the name and payload sha256 to an ack file outside the mount.
- Device: 2 GiB ext4 on a dm-flakey device over a loop device (`--direct-io=on`) on this host, kernel 6.18.68-1-lts.
- Per trial: publisher started; seeded random delay of 1-5 s (control 1.1-4.6 s, normal 1.0-4.9 s); `dmsetup suspend --nolockfs`, `load` of the drop table (`up 0 / down 180 / drop_writes`), cut timestamp, `resume`; publisher SIGKILL (still running at the cut in all 40 trials); unmount; restore pass-through table; remount; check; unmount; `sudo -n e2fsck -fn /dev/mapper/dv26flk`; remount; trial directory removed.
- Checker rules. A pre-cut ack is one with `ack_ns < cut_ns`. Each such name must exist, be complete, and match its ack sha256. Every visible final name must be a complete artifact. Post-cut acks are informational only, because the storage was already dropping writes when they returned.
- A mechanism check before the trials: a write with fsync returned success under the drop table, was absent after remount, and a file synced before the drop survived.

## Controls

The control publisher is a copy of `probe.py` with its two `os.fsync(...)` calls replaced by `(lambda _fd: None)(...)`. The copy and its diff are in this directory (`probe_nofsync.py`, `probe_nofsync.diff`). The repo file was not edited. The harness refuses to run unless the source contains exactly two `os.fsync(` calls.

Control violation types (`acked_incomplete` and `partial_or_invalid_final_name` describe overlapping names and are double-counted in `violation_count`):

| type | count |
|---|---|
| acked_missing | 13346 |
| acked_incomplete | 11132 |
| partial_or_invalid_final_name | 11132 |
| publish_parent_missing (trial dir absent) | 15 trials |

## Deviations and superseded runs

These are recorded so the evidence is not silently replaced.

1. **Run 1 (superseded).** `publisher-write-drop-run1-superseded/` contains a full 40-trial run whose cut timestamp was taken after `dmsetup resume`. That is after the drop table took effect. In normal trials, every "acked_missing" entry completed 0.5-70 ms before the cut, while every verified pre-cut ack completed at least 50 ms before it. Run 1 is not used for any conclusion. See its `SUPERSEDED.txt`.
2. **Attempt 1 (aborted).** `publisher-write-drop-attempt1-aborted/` was a control trial whose check crashed when the trial directory was absent (no fsync, so the directory was never durable). The check now records that case as a violation, and the run continues. Also, the publisher's 1000-artifact cap was reached in about 1.2 s, so the publisher had already exited before the cut. The cap was raised to 1,000,000 and the publisher is now killed at the cut.
3. **Control ordering.** Control trials ran first (a positive control before the normal trials), not normal first as in the work order.
4. **Trial directories removed after each check.** This kept the 2 GiB image from filling. The ack, attempt, checker JSON, and e2fsck output for each trial were kept.
5. **Post-cut acks.** The protocol's ack set is the set returned before the cut. Acks returned after the cut are reported separately (normal: 315 post-cut acks, 314 not durable, 1 intact; control: 578 post-cut, 578 not durable). They are not counted as violations.
6. **Pass-through table features.** `dmsetup table` reports the pass-through table with default features `error_reads error_writes`. With `down_interval = 0` these never apply, and the normal trials show no I/O errors. This was not separately tested.

## Limits

- Tests ext4 on this kernel through dm-flakey only, on a single cut per trial. It is a crash-like power loss simulation at the block layer, not a power-cut test on hardware.
- Does not show drive volatile-cache loss, write reordering, torn sectors, NVMe behavior, other filesystems, or durability of GC journal or clone records.
- Does not establish a proof of atomicity. 20 normal trials with zero violations is an empirical result for this boundary only.
- No unit tests exist for `write_drop_trials.py`. Its checks were validated only by the smoke run and by a planted partial directory (the checker flagged it).
- Non-collusion, TEE, and constant-time claims do not apply here.

## Environment and teardown

- Loop device `/dev/loop0` (verified backing `/home/xtrmn8/dv26/flk.img`), dm target `dv26flk`, kernel 6.18.68-1-lts, device-mapper library 1.02.218, mke2fs/e2fsck 1.47.4, Python 3.14.10.
- `dm_flakey` was not loaded before the run and was unloaded at teardown.
- Teardown (run finished rc 0): umount rc 0; `dmsetup remove` rc 0; `losetup -d` rc 0; image removed; `modprobe -r dm_flakey` rc 0. Afterwards `sudo -n losetup -a` printed nothing, `sudo -n dmsetup ls` reported "No devices found", and `dm_flakey` was not in `lsmod`.
- The mount point and state files remain under `/home/xtrmn8/dv26/` (`mnt/`, `state.env`, `control/probe_nofsync.py`, and the per-trial ack/attempt files, which are also copied here).

## Commands

    sudo -n losetup --find --show --direct-io=on /home/xtrmn8/dv26/flk.img   # /dev/loop0
    sudo -n dmsetup create dv26flk --table "0 4194304 flakey /dev/loop0 0 180 0"
    sudo -n mkfs.ext4 -q /dev/mapper/dv26flk && sudo -n mount /dev/mapper/dv26flk /home/xtrmn8/dv26/mnt
    python3 -I -B experiments/durability/write_drop_trials.py run \
      --state-dir /home/xtrmn8/dv26 --results results/2026-12-26/publisher-write-drop \
      --probe experiments/template-tree/probe.py --loop /dev/loop0 \
      --pass-table "0 4194304 flakey /dev/loop0 0 180 0" \
      --drop-table "0 4194304 flakey /dev/loop0 0 0 180 1 drop_writes" \
      --user xtrmn8 --order control normal --trials 20 --unload-dm-flakey

Exit code 0. No trials were skipped in this run. Per-trial logs are `trial-<tag>.json` and `trial-<tag>.txt`, plus `publisher-<tag>.txt`, `e2fsck-<tag>.txt`, `ack-<tag>.txt`, and `attempts-<tag>.txt`. The run-level files are `metadata.json`, `summary.json`, `teardown.txt`, and `SHA256SUMS`.
