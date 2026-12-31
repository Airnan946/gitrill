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
    "windows": ("setup.exe", "portable.zip"),
    "macos": ("installer.dmg", "app.zip"),
    "linux": ("portable.AppImage", "package.deb", "package.rpm", "portable.tar.gz"),
}
TARGETS = [f"{platform}-{arch}" for platform in FORMATS for arch in ("x64", "arm64")]
NOTICE = "Notices.txt"
OUTPUT = licenses.ROOT / "target/package"


def target_id(platform, arch):
    aliases = {"amd64": "x64", "x86_64": "x64", "aarch64": "arm64"}
    target = f"{platform.lower()}-{aliases.get(arch, arch)}"
    if target not in TARGETS:
        raise ValueError(f"Unsupported target {target}")
    return target


def filename(version, target, kind):
    if target not in TARGETS or kind not in FORMATS[target.split("-")[0]]:
        raise ValueError(f"Unsupported package {target}/{kind}")
    return f"gitrill-v{version}-{target}-{kind}"


def folder(version, target):
    return OUTPUT / f"v{version}" / target


def check_set(directory, version, targets):
    count = 0
    if directory.is_symlink():
        raise ValueError("Linked package directory")
    if len(targets) > 1 and {p.name for p in directory.iterdir()} != set(targets):
        raise ValueError("Expected exactly six target directories")
    for target in targets:
        root = directory / target
        if root.is_symlink():
            raise ValueError("Linked target directory")
        platform, arch = target.split("-")
        expected = set()
        for kind in FORMATS[platform]:
            name = filename(version, target, kind)
            expected.update([name, name + ".sha256"])
            path = root / name
            checksum = root / (name + ".sha256")
            if not path.is_file() or not path.stat().st_size or path.is_symlink():
                raise ValueError(f"Invalid or missing package: {name}")
            digest = hashlib.sha256(path.read_bytes()).hexdigest()
            if (checksum.is_symlink() or not checksum.is_file()
                    or checksum.read_text().strip() != f"{digest}  {name}"):
                raise ValueError(f"Checksum mismatch: {name}")
            if kind.endswith((".zip", ".tar.gz")):
                verify(path, platform)
            if platform == "windows" and kind.endswith(".zip"):
                with zipfile.ZipFile(path) as bundle:
                    if bundle.read("gitrill.portable") != b"1\n":
                        raise ValueError("Missing portable mode")
                    with bundle.open("gitrill.exe") as stream:
                        if target_id(platform, windows_machine(stream)) != target:
                            raise ValueError(f"Wrong Windows architecture: {name}")
            count += 1
        if {p.name for p in root.iterdir()} != expected:
            raise ValueError(f"Unexpected files in {target}")
    return count


def stage(directory):
    licenses.check()
    directory.mkdir(parents=True, exist_ok=True)
    (directory / NOTICE).write_bytes(licenses.distribution())


def verify(archive, platform):
    """Read the final archive without extracting or following links."""
    root = archive.name.removesuffix(".tar.gz")
    folder, binary = {
        "macos": ("GitRill.app/Contents/Resources/", "GitRill.app/Contents/MacOS/gitrill"),
        "linux": (f"{root}/share/doc/gitrill/", f"{root}/bin/gitrill"),
        "windows": ("resources/", "gitrill.exe"),
    }[platform]
    expected = {folder + NOTICE: licenses.distribution()}
    expected[binary] = None
    seen = set()
    paths = set()

    def check(path, regular, size, read):
        key = path.rstrip("/").casefold()
        if key in paths or path.startswith("/") or "\\" in path or ".." in path.split("/"):
            raise ValueError(f"Invalid or duplicate path: {path}")
        paths.add(key)
        if platform == "linux" and path.rstrip("/").split("/")[0] != root:
            raise ValueError("Wrong archive root")
        if platform == "macos" and path.split("/")[0] != "GitRill.app":
            raise ValueError("Wrong archive root")
        if path.rsplit("/", 1)[-1] in (*licenses.DISTRIBUTION_FILES, "LICENSE-MIT"):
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
                if not (item.isfile() or item.isdir()):
                    raise ValueError("Invalid tar entry")
                check(item.name, item.isfile(), item.size, lambda: bundle.extractfile(item).read())
    else:
        with zipfile.ZipFile(archive) as bundle:
            for item in bundle.infolist():
                mode = stat.S_IFMT(item.external_attr >> 16)
                if mode not in (0, stat.S_IFREG, stat.S_IFDIR):
                    raise ValueError("Invalid zip entry")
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
    name = filename(version, target_id("windows", windows_arch(binary)), "portable.zip")
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        archive = Path(tmp) / name
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as bundle:
            bundle.write(binary, "gitrill.exe")
            bundle.writestr("gitrill.portable", "1\n")
            bundle.writestr("resources/" + NOTICE, licenses.distribution())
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
    name = filename(version, target_id("windows", arch), "setup.exe")
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as tmp:
        work = Path(tmp)
        stage(work)
        shutil.copyfile(binary, work / "gitrill.exe")
        shutil.copyfile(licenses.ROOT / "crates/gitrill-app/assets/gitrill.ico", work / "gitrill.ico")
        shutil.copyfile(licenses.ROOT / "scripts/installer.nsi", work / "installer.nsi")
        opt = "/" if os.name == "nt" else "-"
        subprocess.run([tool, opt + "V2", opt + "INPUTCHARSET", "UTF8", opt + "DVERSION=" + version, opt + "DARCH=" + arch,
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
    name = commands.add_parser("path")
    name.add_argument("platform")
    name.add_argument("arch")
    name.add_argument("kind", nargs="?")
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
        elif args.command == "path":
            target = target_id(args.platform, args.arch)
            version = licenses.check()
            path = folder(version, target)
            print(path / filename(version, target, args.kind) if args.kind else path)
        elif args.command == "check-set":
            targets = [args.target] if args.target else TARGETS
            count = check_set(OUTPUT / ("v" + licenses.check()), licenses.check(), targets)
            print(f"Verified {count} packages")
        elif args.command == "stage":
            stage(args.directory)
        elif args.command == "verify":
            licenses.check()
            verify(args.archive, args.platform)
        else:
            output = folder(licenses.check(), target_id("windows", windows_arch(args.binary)))
            print(windows(args.binary, output))
            if args.installer:
                print(windows_installer(args.binary, output))
    except (OSError, ValueError, zipfile.BadZipFile, tarfile.TarError) as error:
        raise SystemExit(str(error)) from error
