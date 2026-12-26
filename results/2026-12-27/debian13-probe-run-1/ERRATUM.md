# Erratum for debian13-probe-run-1

The probe at commit 251f5fd had a bug in its aggregate identity check
(`src/probe.rs`, around line 4850). When the DHCP identity step never ran, the
expression `!identity_validation || (...)` evaluated to true. The result
therefore reported `identity_validation_verified: true` even though DHCP identity
was not measured (`dhcp_identity.status` = UNKNOWN).

What this affects:
- `identity_validation_verified: true` in `result.json` is not evidence of DHCP identity. Disregard it.
- The README's identity summary repeats that aggregate. Read the individual fields instead: `identity_unique`, `mac_unique`, `vmgenid_unique`, the SSH host-key checks, and the VMGENID reaction. Those are separate checks and do not depend on the buggy expression.
- The top-level `identity_validation` key was absent from the output at that commit. `jq` prints an absent key as null, so the null shown in the README reflects the absence, not a recorded value.

Fixed in 70da60f (`fix: report identity validation consistently`). The captured
`result.json` and README are left unchanged as produced.
