"""Stage and verify distribution notices, or package a Windows executable."""

import argparse
import hashlib
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tarfile
import tempfile
import zipfile

import licenses


FORMATS = {
    "windows": ("-setup.exe", ".zip"),
    "macOS": (".dmg", ".zip"),
    "linux": (".AppImage", ".deb", ".rpm", ".tar.gz"),
}
TARGETS = [f"{platform}-{arch}" for platform in FORMATS
           for arch in ("x86_64", "arm64" if platform == "macOS" else "aarch64")]


def check_set(directory, version, targets):
    count = 0
    for target in targets:
        platform, arch = target.split("-")
        for suffix in FORMATS[platform]:
            name = f"gitrill-{version}-{target}{suffix}"
            path = directory / name
            if not path.is_file() or not path.stat().st_size or path.is_symlink():
                raise ValueError(f"Invalid or missing package: {name}")
            digest = hashlib.sha256(path.read_bytes()).hexdigest()
            if (directory / (name + ".sha256")).read_text().strip() != f"{digest}  {name}":
                raise ValueError(f"Checksum mismatch: {name}")
            if suffix in (".zip", ".tar.gz"):
                verify(path, platform.lower())
            if platform == "windows" and suffix == ".zip":
                with zipfile.ZipFile(path) as bundle:
                    if bundle.namelist().count("gitrill.portable") != 1 or bundle.read("gitrill.portable") != b"1\n":
                        raise ValueError("Missing portable mode")
                    with bundle.open("gitrill.exe") as stream:
                        if windows_machine(stream) != arch:
                            raise ValueError(f"Wrong Windows architecture: {name}")
            count += 1
    return count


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
        return windows_machine(stream)


def windows_machine(stream):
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
            bundle.writestr("gitrill.portable", "1\n")
            for filename in licenses.DISTRIBUTION_FILES:
                bundle.write(licenses.ROOT / filename, filename)
        verify(archive, "windows")
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        checksum = Path(tmp) / (name + ".sha256")
        checksum.write_bytes(f"{digest}  {name}\n".encode("ascii"))
        archive.replace(output / name)
        checksum.replace(output / checksum.name)
    return output / name


def windows_installer(binary, output):
    version = licenses.check()
    arch = windows_arch(binary)
    if arch not in ("x86_64", "aarch64"):
        raise ValueError("Expected a 64-bit Windows executable")
    tool = shutil.which("makensis")
    if not tool and os.name == "nt":
        tool = Path(os.environ["ProgramFiles(x86)"]) / "NSIS/makensis.exe"
    if not tool:
        raise ValueError("Install NSIS 3 to create Windows installers")
    name = f"gitrill-{version}-windows-{arch}-setup.exe"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        work = Path(tmp)
        for filename in licenses.DISTRIBUTION_FILES:
            shutil.copyfile(licenses.ROOT / filename, work / filename)
        shutil.copyfile(binary, work / "gitrill.exe")
        shutil.copyfile(licenses.ROOT / "crates/gitrill-app/assets/gitrill.ico", work / "gitrill.ico")
        shutil.copyfile(licenses.ROOT / "scripts/installer.nsi", work / "installer.nsi")
        opt = "/" if os.name == "nt" else "-"
        subprocess.run([tool, opt + "V2", opt + "DVERSION=" + version, opt + "DARCH=" + arch,
                        "installer.nsi"], cwd=work, check=True)
        setup = work / "GitRillBundle.exe"
        windows_arch(setup)  # NSIS bootstrapper, separate from the target executable
        digest = hashlib.sha256(setup.read_bytes()).hexdigest()
        checksum = work / (name + ".sha256")
        checksum.write_bytes(f"{digest}  {name}\n".encode("ascii"))
        setup.replace(output / name)
        checksum.replace(output / checksum.name)
    return output / name


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("version")
    commands.add_parser("check-set").add_argument("--target", choices=TARGETS)
    commands.add_parser("stage").add_argument("directory", type=Path)
    check = commands.add_parser("verify")
    check.add_argument("platform", choices=["linux", "macos", "windows"])
    check.add_argument("archive", type=Path)
    win = commands.add_parser("windows")
    win.add_argument("binary", type=Path)
    win.add_argument("--installer", action="store_true")
    args = parser.parse_args()
    try:
        if args.command == "version":
            print(licenses.check())
        elif args.command == "check-set":
            targets = [args.target] if args.target else TARGETS
            count = check_set(licenses.ROOT / "target/package", licenses.check(), targets)
            print(f"Verified {count} packages")
        elif args.command == "stage":
            stage(args.directory)
        elif args.command == "verify":
            licenses.check()
            verify(args.archive, args.platform)
        else:
            output = licenses.ROOT / "target/package"
            print(windows(args.binary, output))
            if args.installer:
                print(windows_installer(args.binary, output))
    except (OSError, ValueError, zipfile.BadZipFile, tarfile.TarError) as error:
        raise SystemExit(str(error)) from error
