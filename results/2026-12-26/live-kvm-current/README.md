# Current-build two-clone KVM isolation run

The repository's ignored live integration test passed on 2026-12-26 with the
current source, QEMU 11.1.4, Linux kernel 6.18.68-1-lts, KVM, and a 256 MiB
synthetic guest. The test built two conventional baseline VMs, restored two
clones from a shared RAM template, exercised clone A's RAM and disk writes,
and triggered the guest OOM workload.

Reproduce from the repository root:

```sh
TMPDIR=/home/xtrmn8 cargo test --test probe \
  two_clones_resume_and_isolate_ram_and_disk -- --ignored --exact --nocapture
```

The raw JSON is [`two-clone-isolation.json`](two-clone-isolation.json). It
records 1,889 ms for two conventional VMs to become ready and 948 ms for two
template clones to resume. Aggregate QEMU process PSS was 407,738 KiB for the
baseline, 253,831 KiB for clones before A's test-region write, and 286,679 KiB
after it. In the template-RAM mappings, aggregate `Private_Dirty` was
144,672 KiB before and 177,536 KiB after; A rose by 32,848 KiB while B rose by
16 KiB. Each clone mapping reported 25,196 KiB shared before divergence.
These are one-run process-level measurements; they exclude a complete host
memory inventory and are not a general density claim. The probe did not place
the processes in a cgroup.

The run reported successful RAM and disk isolation, an unchanged template RAM
file, verified qcow2 backing, unique clone identity and VMGenID, and guest OOM
isolation. The synthetic guest reports SSH keys absent and DHCP identity
unknown, so this run adds no evidence for those properties. QEMU PSS includes
process pages but not all KVM/kernel costs. The full raw report preserves the
per-VM readings and command lines.

An initial attempt to put `TMPDIR` under the deeply nested `target/` directory
was rejected by DenseVM's Unix socket path preflight before QEMU launch. The
successful reproduction uses `/home/xtrmn8`, on the host's ext4 `/home`
filesystem, to avoid `/tmp`'s user quota and keep socket paths within the Linux
limit. The test output directory and generated artifacts remain at
`/home/xtrmn8/densevm-probe-917712-1798237990670725563/` on the measurement
host; the checked-in JSON is the retained machine-readable result.
