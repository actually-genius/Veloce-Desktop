"""Shared release checks for the two Windows targets."""

import hashlib
import os
import re
import struct
import subprocess
import tempfile
import zipfile
from pathlib import Path, PurePosixPath

from core import AETHER_NOTICES

TARGETS = {"x64": "x86_64-pc-windows-msvc", "x86": "i686-pc-windows-msvc"}
PE_TYPES = {"x64": (0x8664, 0x20B), "x86": (0x14C, 0x10B)}
X64_CORE = "4c9e836089dab46c086d99cf05f464891029335cc4214f178db3c0d334ba7e6d"
GUI = {"Veloce.exe", "resources/tor/veloce-tor.exe"}
CORE = "resources/hiddify-core.dll"
BINARIES = GUI | {
    CORE,
    "resources/aether.exe",
    "resources/pt/psiphon-tunnel-core.exe",
    "resources/tor/tor.exe",
    "resources/tor/pluggable_transports/lyrebird.exe",
}


def filenames(arch):
    prefix = {"x64": "Veloce-windows", "x86": "Veloce-windows-x86"}[arch]
    return prefix + "-portable.zip", prefix + "-setup.exe"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def expected_core(arch):
    if arch == "x64":
        return X64_CORE
    value = os.getenv("VELOCE_X86_CORE_SHA256", "")
    require(
        arch == "x86" and re.fullmatch("[0-9a-f]{64}", value),
        "Set VELOCE_X86_CORE_SHA256 from the Win32 Go build",
    )
    return value


def pe(stream, arch, name, gui=False):
    """Check COFF Machine, optional header width, DLL bit and GUI subsystem."""
    machine, magic = PE_TYPES[arch]
    dos = stream.read(64)
    require(len(dos) == 64 and dos[:2] == b"MZ", f"Invalid DOS header in {name}")
    offset = struct.unpack_from("<I", dos, 60)[0]
    require(64 <= offset <= 1024 * 1024, f"Bad PE offset in {name}")
    stream.seek(offset)
    header = stream.read(94)
    require(len(header) == 94 and header[:4] == b"PE\0\0", f"Bad PE header in {name}")
    size, flags, width = struct.unpack_from("<HHH", header, 20)
    require(
        size >= 70
        and struct.unpack_from("<H", header, 4)[0] == machine
        and width == magic,
        f"Expected {arch} image in {name}",
    )
    require(
        flags & 2 and bool(flags & 0x2000) == name.lower().endswith(".dll"),
        f"Wrong executable type in {name}",
    )
    if gui:
        require(
            struct.unpack_from("<H", header, 92)[0] == 2,
            f"Expected a GUI application in {name}",
        )


def verify_portable(path, arch):
    """Return file digests for comparing the installer to its portable input."""
    pin = expected_core(arch)
    required = BINARIES | {
        "portable.flag",
        "resources/tor/geoip",
        "resources/tor/geoip6",
        "LICENSE",
    }
    required.update("resources/aether-licenses/" + Path(n).name for n in AETHER_NOTICES)
    if arch == "x64":
        required.add("resources/libcronet.dll")
    with zipfile.ZipFile(path) as archive:
        names = archive.namelist()
        require(
            len(names) == len({n.casefold() for n in names}), "Duplicate ZIP entries"
        )
        for name in names:
            parts = PurePosixPath(name).parts
            require(
                parts
                and not name.startswith("/")
                and ".." not in parts
                and ":" not in name
                and "\\" not in name,
                f"Unsafe ZIP entry {name}",
            )
        missing = required.difference(names)
        require(not missing, f"Missing {arch} files: {sorted(missing)}")
        require(
            archive.read("portable.flag") == b"Veloce-Data\n", "Invalid portable marker"
        )
        require(
            archive.getinfo("resources/aether.exe").file_size > 10_000_000,
            "Invalid Aether executable size",
        )
        hashes = {}
        for name in names:
            if name.lower().endswith((".exe", ".dll")):
                with archive.open(name) as f:
                    pe(f, arch, name, gui=name in GUI)
            with archive.open(name) as f:
                # Reading through EOF also validates the ZIP entry's CRC.
                hashes[name] = hashlib.file_digest(f, "sha256").hexdigest()
        require(hashes[CORE] == pin, f"Unexpected {arch} Hiddify DLL digest")
        require(
            pin.encode("ascii") in archive.read("Veloce.exe"),
            "Veloce.exe does not contain the expected Hiddify digest",
        )
        del hashes["portable.flag"]
        return hashes


def verify_setup(path, hashes):
    # The NSIS bootstrap itself is PE32 on both platforms. Inspect the payload.
    with path.open("rb") as f:
        pe(f, "x86", path.name, gui=True)
    with tempfile.TemporaryDirectory() as temp:
        subprocess.run(
            ["7z", "x", "-y", "-o" + temp, str(path.resolve())],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        folder = Path(temp)
        if (folder / "$INSTDIR" / "Veloce.exe").is_file():
            folder /= "$INSTDIR"
        require(
            not (folder / "portable.flag").exists(), "Installer includes portable.flag"
        )
        for name, checksum in hashes.items():
            src = folder / name
            require(
                src.is_file() and digest(src) == checksum,
                f"Installer file differs from portable: {name}",
            )
        for src in folder.rglob("*"):
            rel = src.relative_to(folder).as_posix()
            if src.suffix.lower() in (".dll", ".exe") and not rel.startswith(
                "$PLUGINSDIR/"
            ):
                require(
                    rel in hashes or rel == "Uninstall.exe",
                    f"Extra installer binary {rel}",
                )
