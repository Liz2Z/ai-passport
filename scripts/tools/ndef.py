"""Generate a single NDEF URI record for an external NTAG213 writer."""
import argparse
from pathlib import Path
from urllib.parse import urlsplit


def uri_record(url: str) -> bytes:
    parts = urlsplit(url)
    if not parts.hostname or any(c.isspace() for c in url):
        raise ValueError("Expected an HTTP(S) URL without spaces")
    for scheme, code in (("https://", 4), ("http://", 3)):
        if url.startswith(scheme):
            payload = bytes([code]) + url[len(scheme):].encode("utf-8")
            # NTAG213 user area, reserving Type 2 TLV header and terminator.
            if len(payload) + 4 + 3 > 144:
                raise ValueError("URI exceeds NTAG213 capacity")
            return bytes([0xD1, 1, len(payload), ord("U")]) + payload
    raise ValueError("Expected http:// or https://")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("url")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        record = uri_record(args.url)
        with args.output.open("xb") as out:
            out.write(record)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    print(f"{len(record)} bytes of NDEF saved to {args.output}")
