"""Prepare a deterministic, signed release from the six verified package sets."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

import licenses
import package

REPO = "Airnan946/gitrill"
URL = "https://github.com/" + REPO
PREFIX = b"GitRill stable update v1\0"
MANIFEST = "gitrill-update.json"
HISTORY = "gitrill-history.json"
SUMS = "SHA256SUMS"
TITLES = {"highlights": ("亮点", "Highlights"), "added": ("新增", "New"),
          "improved": ("改进", "Improvements"), "fixed": ("修复", "Fixes"),
          "installation": ("兼容性与升级", "Compatibility and installation")}
OPENSSL = os.getenv("OPENSSL", "openssl")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def version(tag):
    require(re.fullmatch(r"v(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}", tag), "Invalid tag")
    parts = tuple(map(int, tag[1:].split(".")))
    require(max(parts) <= 65535, "Version overflow")
    return parts


def encode(data):
    return json.dumps(data, ensure_ascii=False, sort_keys=True, separators=(",", ":")).encode()


def unique(pairs):
    require(len(dict(pairs)) == len(pairs), "Duplicate JSON key")
    return dict(pairs)


def history(tag):
    version(tag)
    items = []
    for path in (licenses.ROOT / "releases").glob("*.json"):
        version(path.stem)
        item = json.loads(path.read_bytes(), object_pairs_hook=unique)
        require(set(item) == {"version", "entries"} and "v" + item["version"] == path.stem
                and item["entries"], "Invalid release")
        for e in item["entries"]:
            require(set(e) == {"category", "platform", "zh", "en"} and e["category"] in TITLES
                    and e["platform"] in (*package.FORMATS, "all"), "Invalid entry")
            for lang in ("zh", "en"):
                value = e[lang].strip()
                require(value and len(value) <= 2000 and not re.search(
                    r"TODO|TBD|FIXME|待补|[<>\r\n]", value, re.I), "Incomplete translation")
        items.append(item)
    items.sort(key=lambda x: version("v" + x["version"]), reverse=True)
    require(items and items[0]["version"] == tag[1:], "Missing current notes")
    return items


def body(items, assets):
    tag = "v" + items[0]["version"]
    lines = [f"# GitRill {tag}"]
    for i, (lang, heading) in enumerate((("zh", "简体中文"), ("en", "English"))):
        lines.extend(["", "## " + heading])
        for category, labels in TITLES.items():
            rows = [e for e in items[0]["entries"] if e["category"] == category]
            if rows:
                lines.extend(["", "### " + labels[i]])
            for e in rows:
                prefix = "" if e["platform"] == "all" else f'({e["platform"]}) '
                lines.append("- " + prefix + e[lang])
    lines.extend(["", "## 下载 / Downloads", "", "| OS | CPU | Package |", "|---|---|---|"])
    for a in assets:
        link = f'{URL}/releases/download/{tag}/{a["name"]}'
        lines.append(f'| {a["platform"]} | {a["arch"]} | [{a["kind"]}]({link}) |')
    if len(items) > 1:
        lines.append(f'\n[比较 / Compare]({URL}/compare/v{items[1]["version"]}...{tag})')
    return "\n".join(lines) + "\n"


def descriptor(path):
    return dict(name=path.name, size=path.stat().st_size, sha256=hashlib.sha256(path.read_bytes()).hexdigest())


def fingerprint(key):
    raw = base64.b64decode(key, validate=True)
    require(len(raw) == 32, "Expected raw Ed25519 public key")
    return hashlib.sha256(raw).hexdigest()


def openssl(*args):
    return subprocess.check_output([OPENSSL, *args])


def sign(payload, key, private):
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "key.pem"
        path.write_bytes(private)
        public = openssl("pkey", "-in", path, "-pubout", "-outform", "DER")
        require(public == bytes.fromhex("302a300506032b6570032100") + base64.b64decode(key), "Wrong key")
        msg = Path(work) / "message"
        msg.write_bytes(PREFIX + payload)
        sig = openssl("pkeyutl", "-sign", "-inkey", path, "-rawin", "-in", msg)
    return encode(dict(schema=1, key_id=fingerprint(key), payload=base64.b64encode(payload).decode(),
                       signature=base64.b64encode(sig).decode()))


def verify(envelope, key):
    obj = json.loads(envelope, object_pairs_hook=unique)
    require(obj["schema"] == 1 and obj["key_id"] == fingerprint(key), "Unrecognized signature")
    data = base64.b64decode(obj["payload"], validate=True)
    with tempfile.TemporaryDirectory() as work:
        path = Path(work)
        (path / "pk").write_bytes(bytes.fromhex("302a300506032b6570032100") + base64.b64decode(key))
        (path / "sig").write_bytes(base64.b64decode(obj["signature"], validate=True))
        (path / "message").write_bytes(PREFIX + data)
        openssl("pkeyutl", "-verify", "-pubin", "-inkey", path / "pk", "-keyform", "DER",
                "-sigfile", path / "sig", "-rawin", "-in", path / "message")
    return data


def prepare(source, output, tag, commit, timestamp):
    require(re.fullmatch("[a-f0-9]{40}", commit), "Invalid commit")
    items = history(tag)
    package.check_set(source, tag[1:], package.TARGETS)
    output.mkdir(parents=True)
    assets = []
    for target in package.TARGETS:
        platform, arch = target.split("-")
        for kind in package.FORMATS[platform]:
            name = package.filename(tag[1:], target, kind)
            shutil.copyfile(source / target / name, output / name)
            assets.append(dict(descriptor(output / name), platform=platform, arch=arch, kind=kind,
                               minimum={"linux": "glibc-2.35", "macos": "11", "windows": "10"}[platform]))
    (output / HISTORY).write_bytes(encode(items))
    (output / SUMS).write_bytes("".join(f'{a["sha256"]}  {a["name"]}\n' for a in assets).encode())
    payload = encode(dict(schema=1, product="GitRill", repo=REPO, channel="stable", tag=tag,
                          version=tag[1:], commit=commit, timestamp=timestamp, assets=assets,
                          notes=items[0], history=descriptor(output / HISTORY), checksums=descriptor(output / SUMS)))
    require(len(payload) <= 180000 and (output / HISTORY).stat().st_size <= 4194304, "Metadata too large")
    return payload, body(items, assets)


def preflight(tag):
    version(tag)
    require(tag == "v" + licenses.check(), "Tag mismatch")
    history(tag)
    if os.environ.get("GITHUB_EVENT_NAME") == "push":
        require(os.environ.get("GITHUB_REPOSITORY") == REPO and
                os.environ.get("GITHUB_REF_PROTECTED") == "true" and
                os.environ["GITHUB_REF"] == "refs/tags/" + tag, "Expected protected production tag")
        require(fingerprint(os.environ["GITRILL_UPDATE_KEY"]) == os.environ["UPDATE_FINGERPRINT"],
                "Check signing key fingerprint")
        subprocess.run(["git", "merge-base", "--is-ancestor", "HEAD", "origin/main"], check=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("action", choices=["check", "assemble", "publish"])
    args = parser.parse_args()
    tag = os.environ["GITHUB_REF_NAME"] if os.environ["GITHUB_EVENT_NAME"] == "push" else "v" + licenses.check()
    secret = os.environ.pop("UPDATE_PRIVATE_KEY", "")
    preflight(tag)
    commit = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    if args.action == "check":
        if os.environ["GITHUB_EVENT_NAME"] == "push":
            from publish import check_remote, github
            check_remote(github, tag, commit)
        return
    stamp = int(subprocess.check_output(["git", "show", "-s", "--format=%ct", "HEAD"]))
    dest = Path("target/release-assets")
    payload, markdown = prepare(Path("target/sets"), dest, tag, commit, stamp)
    key = os.environ.get("GITRILL_UPDATE_KEY")
    if args.action == "assemble":
        if os.environ["GITHUB_EVENT_NAME"] == "push":
            require(secret.strip(), "Missing production signing key")
            private = secret.encode()
        else:
            private = openssl("genpkey", "-algorithm", "Ed25519")
            raw = subprocess.check_output([OPENSSL, "pkey", "-pubout", "-outform", "DER"], input=private)
            key = base64.b64encode(raw[-32:]).decode()
        envelope = sign(payload, key, private)
        require(verify(envelope, key) == payload, "Signature failed")
        (dest / MANIFEST).write_bytes(envelope)
        Path("target/release.md").write_text(markdown, encoding="utf-8")
    else:
        from publish import publish, github, public_check
        require(os.environ["GITHUB_EVENT_NAME"] == "push", "Cannot publish rehearsal")
        envelope = Path("target/signed/release-assets", MANIFEST).read_bytes()
        require(verify(envelope, key) == payload, "Unexpected signed metadata")
        (dest / MANIFEST).write_bytes(envelope)
        publish(github, dest, tag, commit, markdown)
        public_check(dest, tag)


if __name__ == "__main__":
    main()
