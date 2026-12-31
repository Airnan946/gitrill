"""Publish verified GitRill artifacts. The network boundary is injectable in tests."""
import hashlib
import json
import os
import time
from urllib.request import Request, urlopen

from release import REPO, URL, MANIFEST, descriptor, history, require, version


def github(method, path, data=None):
    upload = isinstance(data, bytes)
    host = "uploads.github.com" if upload else "api.github.com"
    headers = {"Authorization": "Bearer " + os.environ["GH_TOKEN"],
               "Content-Type": "application/octet-stream" if upload else "application/json"}
    if data is not None and not upload:
        data = json.dumps(data).encode()
    request = Request(f"https://{host}/repos/{REPO}/{path}", data, headers, method=method)
    with urlopen(request, timeout=180) as response:
        return json.load(response)


def check_remote(api, tag, commit):
    require(api("GET", "commits/" + tag)["sha"] == commit, "Tag moved")
    releases = []
    for page in range(1, 101):
        rows = api("GET", f"releases?per_page=100&page={page}")
        releases.extend(rows)
        if len(rows) < 100:
            break
    else:
        raise ValueError("Too many releases")
    stable = {r["tag_name"] for r in releases if not r["draft"] and not r["prerelease"]}
    require(stable == {"v" + i["version"] for i in history(tag)[1:]}, "Release history changed")
    if stable:
        latest = api("GET", "releases/latest")["tag_name"]
        require(max(stable, key=version) == latest and version(latest) < version(tag), "Latest changed")
    existing = [r for r in releases if r["tag_name"] == tag]
    require(len(existing) <= 1, "Ambiguous draft")
    if existing:
        release = existing[0]
        require(release["draft"] and not release["prerelease"] and release["target_commitish"] == commit,
                "Release exists or draft has different source")
        return release["id"]


def publish(api, directory, tag, commit, body):
    files = {p.name: descriptor(p) for p in directory.iterdir()}
    require(len(files) == 19, "Expected exactly 19 assets")
    rid = check_remote(api, tag, commit)
    title = "GitRill " + tag
    if rid is None:
        rid = api("POST", "releases", dict(draft=True, tag_name=tag, name=title,
                                          target_commitish=commit, body=body))["id"]
    path = f"releases/{int(rid)}"

    def readback():
        assets = api("GET", path + "/assets?per_page=100")
        names = set()
        for a in assets:
            name = a["name"]
            require(name in files and name not in names and a["state"] == "uploaded"
                    and a["size"] == files[name]["size"] and a["digest"] == "sha256:" + files[name]["sha256"],
                    "Unexpected draft asset")
            names.add(name)
        return names

    for name in sorted(files.keys() - readback()):
        api("POST", path + "/assets?name=" + name, (directory / name).read_bytes())
    require(readback() == files.keys() and check_remote(api, tag, commit) == rid, "Draft changed")
    result = api("PATCH", path, dict(draft=False, make_latest="true", name=title, body=body))
    require(not result["draft"] and result["tag_name"] == tag, "Publication failed")


def public_check(directory, tag):
    for index, name in enumerate([MANIFEST, *sorted(p.name for p in directory.iterdir())]):
        link = f"{URL}/releases/download/{tag}/{name}"
        if index == 0:
            link = f"{URL}/releases/latest/download/{name}"
        file = directory / name
        for attempt in range(4):
            try:
                with urlopen(link, timeout=120) as response:
                    data = response.read(file.stat().st_size + 1)
                if hashlib.sha256(data).hexdigest() == descriptor(file)["sha256"]:
                    break
            except OSError:
                pass
            time.sleep(2 ** attempt)
        else:
            raise ValueError("Public download mismatch: " + name)
