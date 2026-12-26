# Controlled qcow2 disk COW allocation

This block-layer experiment used QEMU 11.1.4 `qemu-img` and `qemu-io`. It
created a fully allocated 64 MiB qcow2 base containing a known byte pattern,
then created two thin overlays for each write percentage. Clone A overwrote a
contiguous prefix of its overlay. Clone B and the base were checked to retain
the original pattern; A was checked for both its private prefix and unchanged
backing suffix. Every overlay's backing path was verified, and the base SHA-256
was identical before and after all writes.

| Requested A write | Effective bytes written | A overlay allocated bytes | B overlay allocated bytes |
| ---: | ---: | ---: | ---: |
| 0% | 0 | 200,704 | 200,704 |
| 1% | 667,648 | 987,136 | 200,704 |
| 5% | 3,354,624 | 3,674,112 | 200,704 |
| 10% | 6,709,248 | 7,016,448 | 200,704 |
| 25% | 16,777,216 | 17,043,456 | 200,704 |
| 50% | 33,554,432 | 33,824,768 | 200,704 |
| 100% | 67,108,864 | 67,379,200 | 200,704 |

The base occupied 67,379,200 allocated bytes and remained unchanged. The
untouched sibling overlay stayed at 200,704 allocated bytes at every point.
At 100% A's overlay grew to approximately one base image. At low divergence,
its allocated bytes tracked the written region plus qcow2 metadata. This
isolates qcow2 block-layer allocation from the full-disk writes used by the
larger VM isolation probe.

This experiment uses `qemu-io` directly; it does **not** boot a guest or
measure QEMU/KVM process, device, page-cache, or host-wide behavior. Guest-level
disk isolation is separately exercised by the live QEMU/KVM and Alpine range
tests. Do not combine these allocated-byte figures with PSS.

Raw machine-readable data: [`result.json`](result.json).

Reproduce using installed QEMU image tools and a new output directory:

```sh
python3 experiments/disk-cow/probe.py \
  --out /path/to/new/disk-cow-output
```
