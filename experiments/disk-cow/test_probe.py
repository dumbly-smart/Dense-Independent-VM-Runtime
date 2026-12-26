import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from probe import DEFAULT_POINTS, written_bytes


class DiskCowProbeTests(unittest.TestCase):
    def test_default_points_cover_empty_to_full_disk_write(self) -> None:
        self.assertEqual(DEFAULT_POINTS, (0, 1, 5, 10, 25, 50, 100))
        self.assertEqual(written_bytes(64, 0), 0)
        self.assertEqual(written_bytes(64, 100), 64 * 1024 * 1024)

    def test_writes_are_rounded_down_to_4k_units(self) -> None:
        self.assertEqual(written_bytes(64, 1) % 4096, 0)
        self.assertEqual(written_bytes(64, 1), 163 * 4096)


if __name__ == "__main__":
    unittest.main()
