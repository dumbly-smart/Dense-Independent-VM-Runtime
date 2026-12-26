import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
from probe import DEFAULT_POINTS, sparse_cluster_indexes, written_bytes


class DiskCowProbeTests(unittest.TestCase):
    def test_default_points_cover_empty_to_full_disk_write(self) -> None:
        self.assertEqual(DEFAULT_POINTS, (0, 1, 5, 10, 25, 50, 100))
        self.assertEqual(written_bytes(64, 0), 0)
        self.assertEqual(written_bytes(64, 100), 64 * 1024 * 1024)

    def test_writes_are_rounded_down_to_4k_units(self) -> None:
        self.assertEqual(written_bytes(64, 1) % 4096, 0)
        self.assertEqual(written_bytes(64, 1), 163 * 4096)

    def test_sparse_points_distribute_sector_writes_over_selected_clusters(self) -> None:
        indexes = sparse_cluster_indexes(64, 10)
        self.assertEqual(len(indexes), 102)
        self.assertEqual(indexes[0], 0)
        self.assertGreater(indexes[-1], 1000)
        self.assertEqual(len(set(indexes)), len(indexes))
        self.assertEqual(sparse_cluster_indexes(64, 0), ())
        self.assertEqual(len(sparse_cluster_indexes(64, 100)), 1024)


if __name__ == "__main__":
    unittest.main()
