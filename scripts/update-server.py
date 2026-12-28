#!/usr/bin/env python3
"""Imita a parte do GitHub que o atualizador usa, para testes locais.

Uso: update-server.py PASTA PORTA DONO/REPOSITÓRIO
Cada subpasta vX.Y.Z de PASTA é uma versão publicada, na ordem em que aparece.
"""
import http.server
import json
import pathlib
import sys
import urllib.parse

root, port, repo = pathlib.Path(sys.argv[1]), int(sys.argv[2]), sys.argv[3]


def releases():
    tags = sorted((p for p in root.iterdir() if p.name.startswith("v")), key=lambda p: p.stat().st_mtime)
    return [{"tag_name": t.name, "draft": False, "prerelease": "-" in t.name, "published_at": "2026-12-27T18:00:00Z",
             "body": f"## Novidades\n\n- Versão de teste **{t.name}**\n- Outra mudança com [link](https://github.com)\n"}
            for t in tags]


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def answer(self, status, body=b"", **headers):
        self.send_response(status)
        for k, v in headers.items():
            self.send_header(k.replace("_", "-"), v)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self):
        path = urllib.parse.urlparse(self.path).path
        if path == f"/repos/{repo}/releases/latest":
            stable = [r for r in releases() if not r["prerelease"]]
            return self.answer(200, json.dumps(stable[-1]).encode()) if stable else self.answer(404)
        if path == f"/repos/{repo}/releases":
            return self.answer(200, json.dumps(releases()).encode())
        base = f"/{repo}/releases/download/"
        if path.startswith(base):
            # O GitHub também entrega os arquivos por um redirecionamento.
            return self.answer(302, Location=f"http://127.0.0.1:{port}/files/{path[len(base):]}")
        file = (root / path.removeprefix("/files/")).resolve()
        if not path.startswith("/files/") or not file.is_relative_to(root.resolve()) or not file.is_file():
            return self.answer(404)
        size, etag, start = file.stat().st_size, f'"{file.stat().st_mtime_ns:x}"', 0
        wanted = self.headers.get("Range", "")
        if wanted.startswith("bytes=") and self.headers.get("If-Range") == etag:
            start = int(wanted[6:].rstrip("-"))
            self.send_response(206)
            self.send_header("Content-Range", f"bytes {start}-{size - 1}/{size}")
        else:
            self.send_response(200)
        self.send_header("ETag", etag)
        self.send_header("Content-Length", str(size - start))
        self.end_headers()
        with file.open("rb") as f:
            f.seek(start)
            while chunk := f.read(1 << 16):
                self.wfile.write(chunk)

    def log_message(self, form, *args):
        print(self.address_string(), form % args, file=sys.stderr, flush=True)


http.server.ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
