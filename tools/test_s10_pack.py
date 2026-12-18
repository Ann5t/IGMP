import tempfile
import unittest
from pathlib import Path
from s10_pack import pack


class LocalPack(unittest.TestCase):
    def test_phase_lengths_and_existing_files(self):
        with tempfile.TemporaryDirectory() as tmp:
            src = Path(tmp) / 'input'
            dst = Path(tmp) / 'output'
            src.mkdir()
            for name, size in [('early-D-1',48000),('early-D-2',48002),('late-K-0',72000)]:
                (src/(name+'.pcm')).write_bytes(bytes(size))
            with self.assertRaises(ValueError):
                pack(src,dst)
            self.assertFalse(dst.exists())
            (src/'early-D-2.pcm').write_bytes(bytes(48000))
            self.assertEqual(pack(src,dst),3)
            with self.assertRaises(FileExistsError):
                pack(src,dst)
            self.assertTrue((dst/'manifest.json').is_file())

    def test_impossible_role(self):
        with tempfile.TemporaryDirectory() as tmp:
            (Path(tmp)/'late-D-0.pcm').write_bytes(bytes(48000))
            with self.assertRaises(ValueError):
                pack(Path(tmp),Path(tmp)/'dest')


if __name__ == '__main__':
    unittest.main()
