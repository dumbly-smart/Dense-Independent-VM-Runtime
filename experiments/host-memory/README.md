# Host memory sampler

`sample.py` compares `U = (MemTotal - MemFree) - C`, where `C` is the sum of
direct top-level cgroup `memory.current` values, across baseline and restored
clone windows. It reports the idle-derived detection limit and preserves the
raw time series. U includes root-cgroup memory and kernel memory that is not
charged to the sampled cgroups; it is not a whole-host memory inventory.

By default, the sampler requires at least 6 GiB of physical `MemAvailable`.
The opt-in `--allow-swap` mode requires at least 2 GiB physical `MemAvailable`
and at least 6 GiB combined `MemAvailable` plus `SwapFree`. DenseVM's own
per-probe RAM preflight is unchanged. Swap use is recorded in every sample,
and the run stops if swap use rises more than 2 GiB from its initial level.
Swap-backed runs should be interpreted separately from RAM-only runs.

See the [2027-01-01 swap-backed run](../../results/2027-01-01/host-memory-swap-repeat-1/README.md)
and the [2026-12-31 RAM-only run](../../results/2026-12-31/host-memory-u/README.md)
for evidence and limitations.
