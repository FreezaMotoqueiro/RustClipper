#!/usr/bin/env python3
"""Imita as chamadas `gh api` de publish-release.sh, guardando o estado em FAKE_GH."""
import json
import os
import pathlib
import re
import subprocess
import sys

root = pathlib.Path(os.environ["FAKE_GH"])
state_file = root / "state.json"
state = json.loads(state_file.read_text()) if state_file.exists() else {"next": 1, "releases": []}
args, method, path, fields, data, jq = sys.argv[2:], None, None, {}, None, None
while args:
    a = args.pop(0)
    if a == "-X":
        method = args.pop(0)
    elif a in ("-f", "-F"):
        k, v = args.pop(0).split("=", 1)
        fields[k] = v if a == "-f" else json.loads(v)
    elif a == "-H":
        args.pop(0)
    elif a == "--input":
        data = pathlib.Path(args.pop(0)).read_bytes()
    elif a == "--jq":
        jq = args.pop(0)
    else:
        path = a
method = method or "GET"
path, _, query = path.partition("?")
path = re.sub(r".*repos/[^/]+/[^/]+/", "", path)
with (root / "calls").open("a") as f:
    f.write(f"{method} {path}\n")


def new_id():
    state["next"] += 1
    return state["next"]


def release(i):
    return next(r for r in state["releases"] if r["id"] == int(i))


out = None
if path == "releases" and method == "GET":
    out = state["releases"] if "page=1" in query.split("&") else []
elif path == "releases" and method == "POST":
    out = {"id": new_id(), "assets": [], "prerelease": False, "html_url": "x", **fields}
    state["releases"].append(out)
elif path == "releases/generate-notes":
    out = {"body": "gerado"}
elif m := re.fullmatch(r"releases/(\d+)/assets", path):
    r = release(m[1])
    if method == "POST":
        name = query.removeprefix("name=")
        once = root / "once"
        if name == os.environ.get("FAKE_GH_FAIL") or (name == os.environ.get("FAKE_GH_FAIL_ONCE") and not once.exists()):
            # Como no GitHub, o envio interrompido deixa um arquivo pela metade.
            once.touch()
            r["assets"].append({"id": new_id(), "name": name, "size": 1, "state": "starter"})
            state_file.write_text(json.dumps(state))
            sys.exit("falha simulada no envio")
        if any(a["name"] == name for a in r["assets"]):
            sys.exit(f"{name} already_exists")
        if name == os.environ.get("FAKE_GH_CORRUPT"):
            data = b"X" + data[1:]
        out = {"id": new_id(), "name": name, "size": len(data), "state": "uploaded", "uploader": {"login": "github-actions[bot]"}}
        (root / str(out["id"])).write_bytes(data)
        r["assets"].append(out)
    else:
        out = r["assets"]
elif m := re.fullmatch(r"releases/assets/(\d+)", path):
    if method == "DELETE":
        for r in state["releases"]:
            r["assets"] = [a for a in r["assets"] if a["id"] != int(m[1])]
    else:
        sys.stdout.buffer.write((root / m[1]).read_bytes())
elif m := re.fullmatch(r"releases/(\d+)", path):
    out = release(m[1])
    if method == "PATCH":
        out.update(json.loads(data))
else:
    sys.exit(f"chamada inesperada: {method} {path}")
state_file.write_text(json.dumps(state))
if out is not None:
    text = json.dumps(out)
    sys.stdout.write(subprocess.run(["jq", "-r", jq], input=text, text=True, capture_output=True, check=True).stdout if jq else text)
