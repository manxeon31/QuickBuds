"""Synthetic fixtures only; no real earbud traffic or personal phone data."""
from pathlib import Path
import tempfile
import unittest
import zipfile

from edifier_capture import build_filter, clean_payload, export_rows, extract, summarize


class CaptureTests(unittest.TestCase):
    def test_extract_only_snoop_and_refuse_overwrite(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            report = root / "bugreport.zip"
            dest = root / "private" / "snoop.log"
            packet = b"btsnoop\x00" + b"fixture"
            with zipfile.ZipFile(report, "w") as z:
                z.writestr("FS/data/misc/bluetooth/logs/btsnoop_hci.log", packet)
                z.writestr("bugreport.txt", "unrelated data")
                z.writestr("../unrelated.txt", "not extracted")
            extract(report, dest)
            self.assertEqual(dest.read_bytes(), packet)
            self.assertEqual(list(dest.parent.iterdir()), [dest])
            with self.assertRaises(FileExistsError):
                extract(report, dest)

    def test_bad_signature(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            report = root / "report.zip"
            with zipfile.ZipFile(report, "w") as z:
                z.writestr("FS/data/misc/bluetooth/logs/btsnoop_hci.log", b"wrong")
            with self.assertRaises(ValueError):
                extract(report, root / "snoop.log")

    def test_metadata_summary(self):
        result = summarize([
            ["10", "0x0001", "0x12", "0x003c", ""],
            ["11", "0x0001", "", "", "7"],
            ["14", "0x0001", "0x1b", "0x003c", ""],
            ["20", "0x0002", "", "", "6"],
        ])
        self.assertIn((("0x0001", "att", "0x003c"), 2, (10, 14)), result)
        self.assertIn((("0x0002", "rfcomm", "6"), 1, (20, 20)), result)

    def test_filter_is_bounded(self):
        self.assertEqual(build_filter(1, 10, 20, "att", 60),
                         "bthci_acl.chandle == 1 && frame.number >= 10 && frame.number <= 20 && btatt && btatt.handle == 60")
        for values in [(1, 20, 10, "att"), (4096, 1, 2, "att"), (1, 1, 2, "invalid")]:
            with self.assertRaises(ValueError):
                build_filter(*values)

    def test_payload_normalization(self):
        self.assertEqual(clean_payload("ab:cd:01"), "ab cd 01")
        self.assertEqual(clean_payload(""), "")
        with self.assertRaises(ValueError):
            clean_payload("unexpected data")

    def test_export_relative_and_minimized(self):
        with tempfile.TemporaryDirectory() as tmp:
            output = Path(tmp) / "frames.tsv"
            count = export_rows([
                ["10", "90.000", "0x00", "0x12", "0x003c", "abcd"],
                ["11", "90.250", "0x01", "0x1b", "0x003c", "0102"],
            ], output, "att")
            self.assertEqual(count, 2)
            data = output.read_text().splitlines()
            self.assertEqual(data[1], "10\t0.000000\tphone_to_buds\tatt\t0x12\t0x3c\tab cd")
            self.assertEqual(data[2], "11\t0.250000\tbuds_to_phone\tatt\t0x1b\t0x3c\t01 02")


if __name__ == "__main__":
    unittest.main()
