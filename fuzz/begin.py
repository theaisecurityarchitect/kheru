#!/usr/bin/env python3
"""Gives every fuzz target something to begin with, from the examples.

Usage, from the top directory, after `cargo build`:
    python3 -I fuzz/begin.py
"""

import io
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
import zipfile

TOP = pathlib.Path(__file__).resolve().parent.parent
KHERU = TOP / "target/debug/kheru"
CORPUS = TOP / "fuzz/corpus"
# Larger ones make every run slow.
MOST = 64 * 1024


def put(target, name, data):
    if len(data) <= MOST:
        folder = CORPUS / target
        folder.mkdir(parents=True, exist_ok=True)
        (folder / name).write_bytes(data)


def main():
    if not KHERU.exists():
        sys.exit("cargo build comes first")
    samples = TOP / "crates/kheru/src/samples"
    for path in sorted(samples.glob("*.json")):
        part = path.read_bytes()
        put("deck", f"sample-{path.name}", part)
        value = json.loads(part)
        if isinstance(value, dict) and "type" in value:
            deck = {"kheru": 1, "slides": [{"title": "T", "content": [value]}]}
            put("deck", f"slide-{path.name}", json.dumps(deck).encode())
    for folder in ["examples", "templates", "evals/answers"]:
        for path in sorted((TOP / folder).glob("*.json")):
            put("deck", f"{path.parent.name}-{path.name}", path.read_bytes())
    for path in [samples / "change.json", *(TOP / "evals/answers").glob("change*.json")]:
        put("change", path.name, path.read_bytes())

    with tempfile.TemporaryDirectory() as made:
        made = pathlib.Path(made)
        assets = made / "assets"
        assets.mkdir()
        shutil.copy(TOP / "examples/plant.svg", assets)
        shutil.copy(TOP / "examples/hills.png", assets / "logo.png")
        base = made / "base.pptx"
        subprocess.run(
            [KHERU, "render", TOP / "fuzz/base.json", "-o", base, "--assets", assets],
            check=True,
            stdout=subprocess.DEVNULL,
        )
        data = base.read_bytes()
        put("archive", "base.pptx", data)
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            for name in z.namelist():
                if name.endswith((".xml", ".rels", ".svg", ".xlsx")) and name != "[Content_Types].xml":
                    for way in "012":
                        put("part", way + name.replace("/", "_"), f"{way}/{name}\n".encode() + z.read(name))
    for way in range(3):
        for part in range(0, 60, 3):
            put("twisted", f"{way}-{part}", bytes([way, part, 7, 0, 0, part, part, 20, 0, 6, 3]))
    for path in (TOP / "crates/kheru-view/tests/metafiles").iterdir():
        put("metafile", path.name, path.read_bytes())
    for path in (TOP / "examples").iterdir():
        kind = path.suffix.lower()
        if kind == ".svg":
            put("svg", path.name, path.read_bytes())
        elif kind in (".png", ".jpg"):
            put("picture", path.name, path.read_bytes())
        elif kind in (".mp3", ".mp4", ".srt", ".vtt"):
            put("clip", path.name, path.read_bytes())
    for folder in (TOP / "fuzz/seeds").iterdir():
        for path in folder.iterdir():
            put(folder.name, path.name, path.read_bytes())


main()
