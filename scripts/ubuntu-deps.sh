#!/usr/bin/env bash
# Dependências para compilar e testar no Ubuntu 24.04 ou Debian 13.
set -euo pipefail
sudo=; [ "$(id -u)" = 0 ] || sudo=sudo
$sudo apt-get update
$sudo apt-get install -y --no-install-recommends \
    build-essential pkg-config dpkg-dev rpm curl patchelf nasm squashfs-tools \
    libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libxkbcommon-dev libegl1 libgl1-mesa-dri \
    gstreamer1.0-plugins-{base,good,bad,ugly} gstreamer1.0-{x,gl,libav,pipewire,pulseaudio} \
    xvfb openbox xdotool x11-utils x11-xserver-utils pulseaudio pulseaudio-utils dbus ffmpeg python3
