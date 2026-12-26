# Live KVM suite rerun on current build (2026-12-26)

- Commit: `f77827ece99d9994802e434848854006b7688355`
- QEMU: 11.1.4
- Kernel: Linux 6.18.68-1-lts
- Command: `experiments/live-kvm/run-suite.sh --out results/2026-12-26/final-live-suite --tmp-root "$HOME/densevm-tmp"`
- Result: 11/11 live KVM tests passed (`summary.json` status `passed`, `completed_tests` 11).
- Host state before the run: KSM run 0, no QEMU process. KSM run 0 and no QEMU process after the run.
- `interruption_reaps_owned_qemu_processes` has a log but no JSON result file; the summary records its result as `null` with status `passed`.

Scope: one host, synthetic guest; bounded checks, not exhaustive VM semantics.
