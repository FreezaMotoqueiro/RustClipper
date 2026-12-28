#!/usr/bin/env python3
"""Gera docs/dependencias.md com as licenças das bibliotecas Rust.

Uso: scripts/licenses.py > docs/dependencias.md
"""
import collections
import json
import subprocess

meta = json.loads(subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"],
                                 capture_output=True, check=True).stdout)
own = set(meta["workspace_members"])
packages = {p["id"]: p for p in meta["packages"]}
direct = {d["name"] for i in own for d in packages[i]["dependencies"] if d["kind"] != "dev"}
others = sorted((p for i, p in packages.items() if i not in own), key=lambda p: (p["name"], p["version"]))

print("""# Dependências e licenças

O código do RustClipper é distribuído sob a licença MIT.

## Bibliotecas de sistema

| Componente | Licença | Uso |
|---|---|---|
| GStreamer e plugins base, good e bad | LGPL-2.1 ou posterior | captura, codificação, reprodução |
| FFmpeg (libavcodec, pelo gst-libav) | LGPL-2.1 ou posterior nas DLLs do pacote do Windows e no AppImage; varia por distribuição no Linux | codecs adicionais |
| x264 e x265 (gst-plugins-ugly/bad) | GPL-2.0 ou posterior | opcionais no Linux; não acompanham o pacote do Windows nem o AppImage |
| OpenH264 | BSD-2-Clause | H.264 pela CPU no Windows e no AppImage |
| SVT-AV1, libvpx, dav1d, Opus, FLAC | BSD | AV1, VP9 e áudio |
| PipeWire e WirePlumber | MIT | captura no Wayland |
| SQLite (compilado junto) | domínio público | biblioteca de mídia |
| Fonte Inter | OFL-1.1 | interface; texto em `crates/rustclipper-ui/assets/Inter-LICENSE.txt` |
| Microsoft Visual C++ Runtime | redistribuível da Microsoft | exigido pelas DLLs do GStreamer no Windows |

As DLLs do GStreamer no pacote do Windows vêm sem alteração do pacote oficial
1.28.10 publicado pelo projeto no PyPI. O código-fonte correspondente está em
<https://gstreamer.freedesktop.org/src/>. Por serem bibliotecas dinâmicas em
arquivos separados, podem ser substituídas por outra compilação compatível.

O AppImage leva os plugins do GStreamer do Ubuntu 24.04, sem alteração, e um FFmpeg
6.1.2 compilado por `packaging/appimage/build.sh` sem componentes GPL. As licenças de
cada biblioteca ficam em `usr/share/licenses`, dentro dele, e o código-fonte em
<https://launchpad.net/ubuntu/+source> e <https://github.com/FFmpeg/FFmpeg/tree/n6.1.2>.

H.264, HEVC e AAC podem estar sujeitos a patentes em alguns países. AV1, VP9 e
Opus são alternativas livres de royalties.

## Bibliotecas Rust

As marcadas com ✔ são usadas diretamente. A lista inclui as de todas as
plataformas e é gerada por `scripts/licenses.py`.

| Biblioteca | Versão | Licença | Direta |
|---|---|---|---|""")
for p in others:
    print(f"| {p['name']} | {p['version']} | {p['license'] or p['license_file']} | {'✔' if p['name'] in direct else ''} |")
