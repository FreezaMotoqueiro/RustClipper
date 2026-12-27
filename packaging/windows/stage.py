#!/usr/bin/env python3
"""Reúne as DLLs do GStreamer que o RustClipper usa.

Uso: stage.py RODAS DESTINO
RODAS é a pasta com os .whl baixados; DESTINO recebe as DLLs e a pasta
gstreamer-1.0 com os plugins.
"""
import pathlib
import re
import shutil
import sys
import tempfile
import zipfile

PLUGINS = """
coreelements app typefindfunctions playback videoconvertscale videorate videofilter videotestsrc
videocrop videoparsersbad audioconvert audioresample audiomixer audiorate audiotestsrc audiofx
audioparsers level volume autodetect compositor
d3d11 d3d12 amfcodec nvcodec qsv mediafoundation wasapi wasapi2 opengl
openh264 svtav1 vpx dav1d opus opusparse flac voaacenc libav
isomp4 matroska ogg wavparse jpeg png gio pbtypes codectimestamper
""".split()

# Bibliotecas ligadas diretamente pelo executável.
ROOTS = """
gstreamer-1.0-0 gstbase-1.0-0 gstapp-1.0-0 gstvideo-1.0-0 gstaudio-1.0-0 gstpbutils-1.0-0
""".split()


def imports(dll: pathlib.Path) -> set[str]:
    """Nomes de DLL citados no arquivo, incluindo os de carregamento tardio."""
    return {n.decode().lower() for n in re.findall(rb"[\w.+-]+\.dll", dll.read_bytes(), re.IGNORECASE)}


def main() -> None:
    wheels, dest = map(pathlib.Path, sys.argv[1:3])
    plugins_dir = dest / "gstreamer-1.0"
    plugins_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        for wheel in wheels.glob("*.whl"):
            zipfile.ZipFile(wheel).extractall(tmp)
        files = [p for p in pathlib.Path(tmp).rglob("*") if p.is_file()]
        available = {p.name.lower(): p for p in files if p.suffix == ".dll" and p.parent.name == "bin"}
        found = {p.name: p for p in files if p.parent.name == "gstreamer-1.0" and p.suffix == ".dll"}

        queue = [available[f"{r}.dll"] for r in ROOTS]
        for name in PLUGINS:
            if plugin := found.get(f"gst{name}.dll"):
                shutil.copy2(plugin, plugins_dir)
                queue.append(plugin)
            else:
                print(f"aviso: plugin {name} não existe nesta versão", file=sys.stderr)
        scanner = next(p for p in files if p.name == "gst-plugin-scanner.exe")
        shutil.copy2(scanner, dest)
        queue.append(scanner)
        queue += [p for n, p in available.items() if n.startswith(("vcruntime140", "msvcp140"))]

        seen: set[str] = set()
        while queue:
            item = queue.pop()
            if item.name.lower() in seen:
                continue
            seen.add(item.name.lower())
            if item.parent.name == "bin":
                shutil.copy2(item, dest)
            queue += [available[n] for n in imports(item) if n in available]


if __name__ == "__main__":
    main()
