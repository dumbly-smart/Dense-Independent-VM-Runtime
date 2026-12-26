# Failed first attempt: Alpine eight-clone KSM pairs

This attempt stopped on trial 1 because the probe refused the default `/tmp`
scratch location (tmpfs with per-user quota enforcement). It is kept as
evidence and is not used in any result. The successful retry is
[`ksm-alpine-eight-clone-12`](../ksm-alpine-eight-clone-12/README.md), run after
setting `TMPDIR` to a non-quota ext4 path.

The wrapper's "exited with code 0" message for this attempt is incorrect: the
underlying probe exited with status 1.

Limits: failure record only; no measurement comes from this directory.

## Provenance correction

While preparing this record for commit, the wrapper's original `README.md` and
`SHA256SUMS` in this directory were overwritten by hand-written replacements.
The original text was never committed and cannot be recovered from git. The
`README.md` above is a reconstruction from the run's own error output; the
`SHA256SUMS` below covers the files as they now exist, not the originals.
`run.json`, `summary.json` and `trial-01/` were not modified.
