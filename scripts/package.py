"""Stage and verify distribution notices, or package a Windows executable."""

import argparse
import hashlib
from pathlib import Path
import shutil
import stat
import tarfile
import tempfile
import zipfile

import licenses


def stage(directory):
    licenses.check()
    directory.mkdir(parents=True, exist_ok=True)
    for name in licenses.DISTRIBUTION_FILES:
        shutil.copyfile(licenses.ROOT / name, directory / name)


def verify(archive, platform):
    """Read the final archive without extracting or following links."""
    root = archive.name.removesuffix(".tar.gz")
    folder, binary = {
        "macos": ("GitRill.app/Contents/Resources/", "GitRill.app/Contents/MacOS/gitrill"),
        "linux": (f"{root}/share/doc/gitrill/", f"{root}/bin/gitrill"),
        "windows": ("", "gitrill.exe"),
    }[platform]
    expected = {folder + name: (licenses.ROOT / name).read_bytes()
                for name in licenses.DISTRIBUTION_FILES}
    expected[binary] = None
    seen = set()

    def check(path, regular, size, read):
        if path == folder + "LICENSE-MIT":
            raise ValueError(f"Obsolete project license in {archive}: {path}")
        if path not in expected:
            return
        if not regular or not size or path in seen:
            raise ValueError(f"Invalid or duplicate file in {archive}: {path}")
        seen.add(path)
        data = expected[path]
        if data is not None and (size != len(data) or read() != data):
            raise ValueError(f"Stale notice in {archive}: {path}")

    if platform == "linux":
        with tarfile.open(archive, "r:gz") as bundle:
            for item in bundle:
                check(item.name, item.isfile(), item.size, lambda: bundle.extractfile(item).read())
    else:
        with zipfile.ZipFile(archive) as bundle:
            for item in bundle.infolist():
                mode = stat.S_IFMT(item.external_attr >> 16)
                check(item.filename, mode in (0, stat.S_IFREG) and not item.is_dir(),
                      item.file_size, lambda: bundle.read(item))
    missing = expected.keys() - seen
    if missing:
        raise ValueError(f"Missing from {archive}: {', '.join(sorted(missing))}")


def windows_arch(binary):
    # Read the PE machine type so cross-builds never inherit the host architecture.
    with binary.open("rb") as stream:
        if stream.read(2) != b"MZ":
            raise ValueError("Expected a Windows executable")
        stream.seek(0x3c)
        stream.seek(int.from_bytes(stream.read(4), "little"))
        if stream.read(4) != b"PE\0\0":
            raise ValueError("Invalid PE header")
        machine = int.from_bytes(stream.read(2), "little")
    names = {0x8664: "x86_64", 0xaa64: "aarch64", 0x14c: "i686"}
    if machine not in names:
        raise ValueError(f"Unknown PE machine type {machine:#x}")
    return names[machine]


def windows(binary, output):
    version = licenses.check()
    name = f"gitrill-{version}-windows-{windows_arch(binary)}.zip"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        archive = Path(tmp) / name
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as bundle:
            bundle.write(binary, "gitrill.exe")
            for filename in licenses.DISTRIBUTION_FILES:
                bundle.write(licenses.ROOT / filename, filename)
        verify(archive, "windows")
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        checksum = Path(tmp) / (name + ".sha256")
        checksum.write_bytes(f"{digest}  {name}\n".encode("ascii"))
        archive.replace(output / name)
        checksum.replace(output / checksum.name)
    return output / name


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("version")
    commands.add_parser("stage").add_argument("directory", type=Path)
    check = commands.add_parser("verify")
    check.add_argument("platform", choices=["linux", "macos", "windows"])
    check.add_argument("archive", type=Path)
    commands.add_parser("windows").add_argument("binary", type=Path)
    args = parser.parse_args()
    try:
        if args.command == "version":
            print(licenses.check())
        elif args.command == "stage":
            stage(args.directory)
        elif args.command == "verify":
            licenses.check()
            verify(args.archive, args.platform)
        else:
            print(windows(args.binary, licenses.ROOT / "target/package"))
    except (OSError, ValueError, zipfile.BadZipFile, tarfile.TarError) as error:
        raise SystemExit(str(error)) from error
