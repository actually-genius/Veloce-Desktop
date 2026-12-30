"""Validate release layouts and architecture, including the bundled core.

Checks every expected release asset exists, has the right magic bytes
and architecture (PE machine type, ELF, universal Mach-O), and that
archives contain the bundled cores and licenses where they belong.
"""

import hashlib
import struct
import sys
import tarfile
import zipfile
from pathlib import Path

from windows_packages import TARGETS, filenames, verify_portable, verify_setup

root = Path(sys.argv[1])
expected = {
    "Veloce-linux-x86_64.deb": b"!<arch>\n",
    "Veloce-linux-x86_64.rpm": b"\xed\xab\xee\xdb",
    "Veloce-linux-x86_64.AppImage": b"\x7fELF",
    "Veloce-linux.tar.gz": b"\x1f\x8b",
    "Veloce-macos-universal.dmg": b"",
    "Veloce-macos-universal.zip": b"PK",
}
for arch in TARGETS:
    portable, setup = filenames(arch)
    expected[portable] = b"PK"
    expected[setup] = b"MZ"
local = "--without-mac" in sys.argv


def verify(value, label):
    """Raise with the given label unless the check holds."""
    if not value:
        raise ValueError(label)


def universal(buf):
    """Return the architectures inside a universal Mach-O binary."""
    magic, count = struct.unpack_from(">II", buf)
    verify(magic in (0xCAFEBABE, 0xCAFEBABF) and count == 2, "Not a universal image")
    stride = 20 if magic == 0xCAFEBABE else 32
    verify(
        {struct.unpack_from(">I", buf, 8 + i * stride)[0] for i in range(2)}
        == {0x1000007, 0x100000C},
        "Missing macOS architecture",
    )


for name, magic in expected.items():
    if "macos" in name and local:
        continue
    path = root / name
    verify(path.stat().st_size > 30_000_000, name)
    with path.open("rb") as f:
        verify(f.read(len(magic)) == magic, name)
        if name.endswith(".dmg"):
            f.seek(-512, 2)
            verify(f.read(4) == b"koly", name)
        if name.endswith(".AppImage"):
            f.seek(8)
            verify(f.read(3) == b"AI\x02", name)
    print("OK", name)
for arch in TARGETS:
    portable, setup = filenames(arch)
    verify_setup(root / setup, verify_portable(root / portable, arch))
    print("Verified Windows portable and setup payloads", arch)
with tarfile.open(root / "Veloce-linux.tar.gz") as archive:
    for name in [
        "Veloce/AppRun",
        "Veloce/usr/bin/veloce",
        "Veloce/usr/lib/veloce/resources/aether",
        "Veloce/usr/lib/veloce/resources/pt/psiphon-tunnel-core",
        "Veloce/usr/lib/veloce/resources/tor/tor",
        "Veloce/usr/lib/veloce/resources/tor/pluggable_transports/lyrebird",
    ]:
        verify(archive.getmember(name).mode & 0o111, name)
    f = archive.extractfile("Veloce/usr/lib/veloce/resources/hiddify-core.so")
    verify(
        hashlib.file_digest(f, "sha256").hexdigest()
        == "bc655f76f19d9989210d826ffe1b93db4a674be0d47a31259845d12f1e547b1f",
        "Linux core",
    )
    aether = archive.extractfile("Veloce/usr/lib/veloce/resources/aether")
    verify(aether.read(4) == b"\x7fELF", "Linux Aether core")
if not local:
    with zipfile.ZipFile(root / "Veloce-macos-universal.zip") as archive:
        verify(
            "Veloce.portable" in archive.namelist() and archive.testzip() is None,
            "macOS portable layout",
        )
        binary = next(
            n
            for n in archive.namelist()
            if n.startswith("Veloce.app/Contents/MacOS/")
            and n.lower().endswith("/veloce")
        )
        for n in [
            binary,
            "Veloce.app/Contents/Resources/resources/hiddify-core.dylib",
            "Veloce.app/Contents/Resources/resources/aether",
            "Veloce.app/Contents/Resources/resources/pt/psiphon-tunnel-core",
        ]:
            with archive.open(n) as f:
                universal(f.read(96))
print("Passed all package checks")
