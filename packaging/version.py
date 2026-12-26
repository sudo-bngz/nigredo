#!/usr/bin/env python3
"""Gives the program the version of the release: version.py 1.2.3"""

import re
import sys
from pathlib import Path

version = sys.argv[1]
if not re.fullmatch(r"\d+\.\d+\.\d+", version):
    sys.exit(f"A version is three numbers, such as 1.2.3, and not {version!r}.")

for name, before in [("Cargo.toml", r'\[package\]\nname = "nigredo"\n'), ("Cargo.lock", r'\nname = "nigredo"\n')]:
    path = Path(__file__).parent.parent / name
    text = path.read_bytes().decode()
    # Git gives other ends of lines on Windows.
    before = before.replace(r"\n", r"\r?\n")
    text, count = re.subn(f'({before}version = ")[^"]*', rf"\g<1>{version}", text)
    if count != 1:
        sys.exit(f"The version was not found in {name}.")
    path.write_bytes(text.encode())
