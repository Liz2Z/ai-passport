import hashlib
import struct
import unittest

from verify_image import component


class ImageTests(unittest.TestCase):
    def setUp(self):
        block = bytearray(48)
        block[:4] = bytes.fromhex("e9010230")
        block[12] = 5
        block[23] = 1
        struct.pack_into("<I", block, 28, 4)
        block[47] = 0xef
        self.image = block + hashlib.sha256(block).digest()

    def test_boundary(self):
        self.assertEqual(component(self.image), 80)
        for end in range(80):
            with self.assertRaises(ValueError):
                component(self.image[:end])

    def test_corruption(self):
        for index in [0, 1, 3, 12, 23, 28, 32, 47, 79]:
            bad = self.image.copy()
            bad[index] ^= 0x10
            with self.assertRaises(ValueError):
                component(bad)
