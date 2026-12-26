import unittest

from ndef import uri_record


class NdefTests(unittest.TestCase):
    def test_https(self):
        self.assertEqual(uri_record("https://a.cn"), b"\xd1\x01\x05U\x04a.cn")

    def test_capacity_in_bytes(self):
        url = "http://a.cn/" + "x" * 131
        self.assertEqual(len(uri_record(url)), 141)
        with self.assertRaises(ValueError):
            uri_record(url + "字")

    def test_bad_url(self):
        for url in ("https://", "file:///tmp", "http://a b"):
            with self.assertRaises(ValueError):
                uri_record(url)
