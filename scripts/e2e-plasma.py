#!/usr/bin/env python3
"""Atalhos globais no KDE Plasma: KWin real, sem monitor, e teclas reais.

As teclas entram pelo KWin como se viessem de um teclado, então passam pelo
mesmo caminho de um uso normal. Tudo acontece em uma sessão D-Bus e em pastas
temporárias; a sessão do usuário não é tocada.

Uso: dbus-run-session -- scripts/e2e-plasma.py [binário]
Precisa de: kwin_wayland 6 e dbus-run-session.
"""
import json
import os
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import time

BIN = os.path.realpath(sys.argv[1] if len(sys.argv) > 1 else "target/debug/rustclipper")
APP = "io.github.freezamotoqueiro.RustClipper"
WORK = tempfile.mkdtemp(prefix="rustclipper-plasma-")
CODES = dict(ctrl=29, shift=42, alt=56, print=99, m=50, p=25, k=37, y=21, t=20)


def setup():
    env = os.environ
    for name in ("DISPLAY", "WAYLAND_DISPLAY", "KDE_FULL_SESSION", "KDE_SESSION_VERSION", "RUSTCLIPPER_HOME"):
        env.pop(name, None)
    home, run = f"{WORK}/home", f"{WORK}/run"
    env.update(
        HOME=home, XDG_RUNTIME_DIR=run, XDG_CONFIG_HOME=f"{home}/.config", XDG_DATA_HOME=f"{home}/.local/share",
        XDG_STATE_HOME=f"{home}/.local/state", XDG_CACHE_HOME=f"{home}/.cache", XDG_CURRENT_DESKTOP="KDE",
        XDG_SESSION_TYPE="wayland", LANG="C.UTF-8", KWIN_COMPOSE="Q", KWIN_WAYLAND_NO_PERMISSION_CHECKS="1",
        QT_QPA_PLATFORM="offscreen",
    )
    apps = f"{env['XDG_DATA_HOME']}/kglobalaccel"
    for d in (run, apps, f"{home}/.config/rustclipper"):
        os.makedirs(d, mode=0o700)
    # Outro programa, dono da tecla Print, que anota cada vez que é aberto.
    original = f"{WORK}/original.sh"
    with open(original, "w") as f:
        f.write(f"#!/bin/sh\necho aberto >>{WORK}/original.log\n")
    os.chmod(original, 0o755)
    with open(f"{apps}/e2e.original.desktop", "w") as f:
        f.write(f"[Desktop Entry]\nType=Application\nName=Original\nExec={original}\nX-KDE-Shortcuts=Print\n")
    with open(f"{home}/.config/rustclipper/settings.toml", "w") as f:
        f.write('schema = 1\nfirst_run_done = true\ndetect_games = false\n[startup]\nreplay_on_start = false\n'
                "[notifications]\nenabled = false\n")
    subprocess.run(["dbus-update-activation-environment", "--all"], check=True, stderr=subprocess.DEVNULL)


class Kwin:
    """KWin sem monitor. O registro de atalhos do KDE vive dentro dele."""

    def start(self):
        log = open(f"{WORK}/kwin.log", "a")
        args = ["kwin_wayland", "--virtual", "--no-lockscreen", "--socket", "wayland-9"]
        self.p = subprocess.Popen(args, stdout=log, stderr=log)
        wait(lambda: os.path.exists(f"{os.environ['XDG_RUNTIME_DIR']}/wayland-9") and keys_of("kwin", "x") is not None,
             "KWin", 20)
        os.environ["WAYLAND_DISPLAY"] = "wayland-9"

    def stop(self):
        self.p.kill()
        self.p.wait()


class Keyboard:
    """Cliente Wayland mínimo do protocolo org_kde_kwin_fake_input."""

    def __init__(self):
        self.s = socket.socket(socket.AF_UNIX)
        self.s.connect(f"{os.environ['XDG_RUNTIME_DIR']}/wayland-9")
        self.buf, self.found = b"", {}
        self.send(1, 1, struct.pack("<I", 2))
        self.sync(3)
        name, version = self.found["org_kde_kwin_fake_input"]
        version = min(version, 4)
        text = self.text("org_kde_kwin_fake_input")
        self.send(2, 0, struct.pack("<I", name) + text + struct.pack("<II", version, 4))
        self.send(4, 0, self.text("e2e") + self.text("e2e"))
        self.last = 4

    def send(self, obj, op, body=b""):
        self.s.sendall(struct.pack("<II", obj, (8 + len(body)) << 16 | op) + body)

    @staticmethod
    def text(t):
        b = t.encode() + b"\0"
        return struct.pack("<I", len(b)) + b + b"\0" * (-len(b) % 4)

    def sync(self, callback):
        self.send(1, 0, struct.pack("<I", callback))
        while True:
            while len(self.buf) < 8 or len(self.buf) < struct.unpack("<I", self.buf[4:8])[0] >> 16:
                self.buf += self.s.recv(65536)
            obj, word = struct.unpack("<II", self.buf[:8])
            body, self.buf = self.buf[8:word >> 16], self.buf[word >> 16:]
            if obj == 2 and word & 0xFFFF == 0:
                name, size = struct.unpack("<II", body[:8])
                self.found[body[8:7 + size].decode()] = (name, struct.unpack("<I", body[-4:])[0])
            elif obj == 1 and word & 0xFFFF == 0:
                raise SystemExit(f"erro do Wayland: {body!r}")
            elif obj == callback:
                return

    def hold(self, combo, down):
        names = combo.split("+")
        for n in names if down else reversed(names):
            self.send(4, 10, struct.pack("<II", CODES[n], down))
            time.sleep(0.02)
        self.last += 1
        self.sync(self.last)


def press(combo, seconds=0.05):
    k = Keyboard()
    k.hold(combo, 1)
    time.sleep(seconds)
    k.hold(combo, 0)
    k.s.close()
    time.sleep(0.4)


def ipc(command):
    s = socket.socket(socket.AF_UNIX)
    s.connect(f"{os.environ['XDG_RUNTIME_DIR']}/rustclipper.sock")
    data = json.dumps(command).encode()
    s.sendall(struct.pack("<II", len(data), 0) + data)
    out = b""
    while len(out) < 8 or len(out) < 8 + struct.unpack("<I", out[:4])[0]:
        part = s.recv(65536)
        assert part, "conexão fechada"
        out += part
    reply = json.loads(out[8:8 + struct.unpack("<I", out[:4])[0]])
    assert not (isinstance(reply, dict) and "Error" in reply), reply
    return reply


def report():
    return ipc({"Status": {"gui": False}})["Status"]["hotkeys"]


def slot(action):
    s = report()["shortcuts"][action]
    return s["slot"], s["assigned"]


def received(action):
    return report()["shortcuts"][action]["received"]


def bind(**keys):
    s = ipc("GetSettings")["Settings"]
    s["hotkeys"].update(keys)
    ipc({"SetSettings": s})


def accel(method, *args):
    cmd = ["busctl", "--user", "--json=short", "call", "org.kde.kglobalaccel", "/kglobalaccel",
           "org.kde.KGlobalAccel", method, *map(str, args)]
    r = subprocess.run(cmd, capture_output=True, text=True)
    return json.loads(r.stdout or "{}") if r.returncode == 0 else None


def keys_of(component, action):
    r = accel("shortcutKeys", "as", 4, component, action, "", "")
    return None if r is None else [k[0][0] for k in r["data"][0]]


def opened():
    """Quantas vezes a ação original aconteceu desde a última consulta."""
    time.sleep(1.2)
    path = f"{WORK}/original.log"
    if not os.path.exists(path):
        return 0
    n = len(open(path).readlines())
    os.remove(path)
    return n


def wait(f, what, seconds=10):
    end = time.time() + seconds
    while time.time() < end:
        try:
            if f():
                return
        except (OSError, AssertionError):
            pass
        time.sleep(0.1)
    raise SystemExit(f"FALHOU: {what}")


def check(got, want, what):
    if got != want:
        raise SystemExit(f"FALHOU: {what}: {got!r}, esperado {want!r}")
    print(f"   {what}")


def daemon():
    log = open(f"{WORK}/daemon.log", "a")
    return subprocess.Popen([BIN, "daemon"], stdout=log, stderr=log)


def registered():
    return report()["service"] in ("Active", "PartiallyActive")


def rc(*args):
    subprocess.run([BIN, *args], check=True, timeout=15)


def stop_all():
    """Encerra tudo o que nasceu nesta sessão, inclusive serviços do D-Bus, que
    ficariam vivos segurando a saída do script."""
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            with open(f"/proc/{pid}/environ", "rb") as f:
                ours = f"HOME={WORK}/home".encode() in f.read().split(b"\0")
            if ours and int(pid) != os.getpid():
                os.kill(int(pid), signal.SIGKILL)
        except OSError:
            pass


def main():
    kwin = Kwin()
    print("== processo de captura antes do KWin")
    d = daemon()
    wait(lambda: report()["service"] == "WaitingForSession", "espera pelo ambiente")
    kwin.start()
    wait(registered, "registro quando o KWin aparece")
    check(report()["backend"], "Kde", "registro no KGlobalAccel")

    print("== eventos")
    for _ in range(3):
        press("ctrl+shift+m")
    check(received("toggle_microphone"), 3, "três pressões, três ações")
    press("ctrl+shift+m", 1.5)
    check(received("toggle_microphone"), 4, "tecla presa conta uma vez")

    print("== mudança sem reiniciar")
    bind(save_replay="Ctrl+Shift+KeyP", toggle_pause="Ctrl+Alt+KeyK")
    wait(lambda: slot("save_replay") == ("Active", "Ctrl+Shift+P"), "combinações trocadas")
    press("ctrl+shift+p")
    press("ctrl+alt+k")
    check((received("save_replay"), received("toggle_pause")), (1, 1), "cada tecla na ação nova")

    print("== mudança nas telas do KDE")
    accel("setForeignShortcutKeys", "asa(ai)", 4, APP, "save_replay", "", "", 1, 4, 0x0C000059, 0, 0, 0)
    wait(lambda: slot("save_replay") == ("Changed", "Ctrl+Alt+Y"), "mudança percebida")
    press("ctrl+alt+y")
    check(received("save_replay"), 2, "tecla escolhida no KDE funciona")
    ipc({"Hotkeys": {"Apply": "save_replay"}})
    wait(lambda: slot("save_replay") == ("Active", "Ctrl+Shift+P"), "volta para a do RustClipper")

    print("== KWin reiniciado")
    kwin.stop()
    wait(lambda: report()["service"] == "Reconnecting", "queda percebida")
    kwin.start()
    wait(registered, "recuperação")
    press("ctrl+shift+m")
    check(received("toggle_microphone"), 5, "atalhos voltam sozinhos")

    print("== conflito")
    opened()
    bind(screenshot="PrintScreen")
    wait(lambda: slot("screenshot")[0] == "Conflict", "conflito encontrado")
    check(report()["shortcuts"]["screenshot"]["owner"]["app"], "Original", "dono informado pelo KDE")
    before = keys_of("e2e.original.desktop", "_launch")
    press("print")
    check((opened(), received("screenshot")), (1, 0), "sem autorização, a tecla continua com o dono")

    print("== prioridade")
    rc("hotkeys", "prioritize", "screenshot")
    check(slot("screenshot")[0], "Redirected", "tecla encaminhada")
    press("print")
    check((opened(), received("screenshot")), (0, 1), "aberto: só o RustClipper age")
    d.send_signal(signal.SIGKILL)
    d.wait()
    press("print")
    check(opened(), 1, "morto: a ação original acontece uma vez")
    d = daemon()
    wait(registered, "volta do processo")
    press("print")
    check((opened(), received("screenshot")), (0, 1), "de volta: só o RustClipper age")
    d.send_signal(signal.SIGSTOP)
    press("print")
    time.sleep(1)
    n = opened()
    d.send_signal(signal.SIGCONT)
    time.sleep(1)
    check((n, received("screenshot")), (1, 1), "travado: a original acontece, e a nossa não roda depois")

    print("== devolução")
    rc("hotkeys", "restore", "screenshot")
    check(keys_of("e2e.original.desktop", "_launch"), before, "teclas originais devolvidas")
    press("print")
    check((opened(), received("screenshot")), (1, 1), "a tecla é do dono de novo")

    print("== aviso por cima da tela")
    check(ipc({"Status": {"gui": False}})["Status"]["overlay_error"], None, "o KWin aceita avisos próprios")
    s = ipc("GetSettings")["Settings"]
    s["notifications"].update(enabled=True, method="overlay")
    ipc({"SetSettings": s})
    ipc("TestNotice")
    time.sleep(1.5)
    log = open(f"{WORK}/daemon.log", errors="replace").read()
    check("aviso próprio não exibido" in log, False, "aviso desenhado sem recusa")

    print("== encerramento")
    rc("quit")
    d.wait(timeout=20)
    kwin.stop()
    print("TUDO CERTO")


if __name__ == "__main__":
    ok = False
    setup()
    try:
        main()
        ok = True
    finally:
        stop_all()
        if not ok:
            for name in ("kwin.log", "daemon.log"):
                if os.path.exists(f"{WORK}/{name}"):
                    print(f"--- {name}\n" + "".join(open(f"{WORK}/{name}", errors="replace").readlines()[-15:]))
        shutil.rmtree(WORK, ignore_errors=True)
