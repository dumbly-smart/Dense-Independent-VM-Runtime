# Host memory accounting with bounded swap, 2027-01-01

## Result

- Status: **complete**, 12/12 probes.
- Six balanced-order blocks at 8 and 16 clones, each with 128 MiB guest RAM.
- All 24 VM windows (12 baseline and 12 clone) and all 13 idle windows were
  measured. No foreign QEMU process was observed in any sample.
- Idle-derived detection limit: **186,302 kB**.
- Four of 24 VM-window deltas exceeded the limit; all four were baseline
  windows. None of the 12 clone-window deltas exceeded it.
- Swap-aware preflight was enabled. Peak total swap use was 2,056,796 kB,
  an increase of 1,899,468 kB from the 157,328 kB at run start. The stop limit
  was 2,097,152 kB of additional use.

The command was:

```sh
python3 experiments/host-memory/sample.py \
  --out results/2027-01-01/host-memory-swap-repeat-1 \
  --allow-swap --execute
```

The 8 GiB temporary swapfile was active for this run. `--allow-swap` requires
at least 2 GiB of physical `MemAvailable` and 6 GiB combined `MemAvailable` plus
`SwapFree`; DenseVM's own per-probe RAM preflight remains in force. The sampler
records swap totals in every sample and stops if swap use grows by more than
2 GiB from the initial value.

## Interpretation and limits

This is a swap-backed run and is not directly comparable to the RAM-only
host-memory run at `results/2026-12-31/host-memory-u/`. The host was a desktop
with other processes active. The four above-limit baseline deltas show that
background host changes remained large enough to affect the measurement. The
clone deltas were below the run's detection limit, which is inconclusive rather
than evidence of zero cost. `U = (MemTotal - MemFree) - C` still includes root
cgroup memory and uncharged kernel memory; this is not a complete physical
memory inventory or a causal estimate of DenseVM cost.

Environment: Linux `6.18.68-1-lts`, QEMU `11.1.4`, KSM `run=0`. The 8 GiB
swapfile was temporary and was not added to boot configuration.

## Files

- `summary.json`, `summary.md`: sampler outputs.
- `samples.jsonl.gz`: all 5 Hz samples, including `SwapTotal`, `SwapFree`, and
  `swap_used_kb`.
- `block-*-count-*.json` and `.log`: raw probe results and logs.
- `SHA256SUMS`: checksums for every file in this directory except itself.
