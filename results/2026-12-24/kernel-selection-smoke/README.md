# Synthetic kernel selection smoke (2026-12-24)

This run verifies that the default synthetic guest kernel selection accepted a
matching image and completed the ordinary two-clone probe. The command was
initially intended as an existing-output-path preflight check, but the chosen
`/tmp` path did not exist. The normal probe therefore ran to completion. This
was not a sibling-timer experiment.

The result selected `/usr/lib/modules/6.18.68-1-lts/vmlinuz` without an
explicit override. Its embedded release was `6.18.68-1-lts`, matching the
running host kernel and the module vermagic recorded in the companion
sibling-timer experiment. The complete probe result contains no false
`*_verified` fields. Host KSM was not enabled or written.

Only `result.json` and small provenance metadata are retained; temporary RAM
and disk files remain outside the repository. The raw result is hashed in
`sha256.json`.
