#!/usr/bin/env bash
# Monta o AppImage com o GStreamer e as bibliotecas que ele usa.
# Uso: packaging/appimage/build.sh PASTA_DOS_BINÁRIOS SAÍDA
#
# Ficam de fora a glibc, os drivers gráficos e o que conversa com serviços do
# sistema (PipeWire, VA-API, Wayland, X11): precisam ser os da máquina.
set -euo pipefail
root=$(realpath "$(dirname "$0")/../..")
bin=$(realpath "$1"); out=$(realpath -m "$2")
cache=${XDG_CACHE_HOME:-$HOME/.cache}/rustclipper-build; mkdir -p "$cache"
work=$(mktemp -d); trap 'rm -rf "$work"' EXIT
app=$work/AppDir; own=$app/usr/lib/rustclipper; id=io.github.freezamotoqueiro.RustClipper
multi=/usr/lib/$(gcc -print-multiarch)

fetch() { # ARQUIVO ENDEREÇO SHA256
    if ! echo "$3  $cache/$1" | sha256sum -c --status 2>/dev/null; then
        curl -fsSL --retry 3 -o "$cache/$1" "$2"
        echo "$3  $cache/$1" | sha256sum -c --quiet
    fi
}

# x264, x265 e faad têm licença GPL e ficam de fora. O FFmpeg do Ubuntu
# também, por incluir os dois primeiros; esta compilação é LGPL e só tem os
# decodificadores usados pelo player e pelo editor.
ffmpeg=6.1.2
fetch "ffmpeg-$ffmpeg.tar.gz" "https://codeload.github.com/FFmpeg/FFmpeg/tar.gz/refs/tags/n$ffmpeg" 9cbefd67b7e4fffde3846699ec03324b7ef789a81c2e9b1059e93719b5b8d189
if [ ! -e "$cache/ffmpeg-$ffmpeg/pronto" ]; then
    rm -rf "$cache/ffmpeg-$ffmpeg"; mkdir "$work/ffmpeg"
    tar -xzf "$cache/ffmpeg-$ffmpeg.tar.gz" -C "$work/ffmpeg" --strip-components=1
    (cd "$work/ffmpeg"
     ./configure --prefix="$cache/ffmpeg-$ffmpeg" --enable-shared --disable-static --disable-programs --disable-doc \
        --disable-autodetect --disable-network --disable-everything \
        --enable-decoder=h264,hevc,vp8,vp9,av1,mpeg4,aac,aac_latm,mp3,flac,opus,vorbis,ac3,pcm_s16le,pcm_s24le,pcm_f32le \
        --enable-encoder=aac,flac --enable-parser=h264,hevc,aac,av1,vp9 \
        --enable-filter=buffer,buffersink,yadif,format >/dev/null
     make -j"$(nproc)" >/dev/null 2>&1; make install >/dev/null)
    touch "$cache/ffmpeg-$ffmpeg/pronto"
fi

"$root/packaging/linux/install.sh" "$bin" "$app" appimage
mkdir -p "$own/lib" "$own/gstreamer-1.0"
plugins="coreelements app typefindfunctions playback videoconvertscale videorate videofilter videotestsrc videocrop
videoparsersbad audioconvert audioresample audiomixer audiorate audiotestsrc audiofx audioparsers level volume
autodetect compositor pipewire pulseaudio ximagesrc va nvcodec qsv opengl openh264 svtav1 vpx aom opus opusparse flac
voaacenc libav isomp4 matroska ogg wavparse jpeg png gio pbtypes codectimestamper"
for p in $plugins; do
    f=$multi/gstreamer-1.0/libgst$p.so
    [ -e "$f" ] || { echo "plugin ausente: $p" >&2; exit 1; }
    install -m755 "$f" "$own/gstreamer-1.0/"
done
install -m755 "$multi/gstreamer1.0/gstreamer-1.0/gst-plugin-scanner" "$own/"

# Bibliotecas da máquina, e não do pacote.
host='^(ld-linux.*|lib(c|m|dl|rt|pthread|resolv|util|gcc_s|stdc\+\+)\.so.*'
host+='|lib(GL|EGL|GLX|GLdispatch|OpenGL|GLESv2|gbm|drm|va|va-drm|va-x11|va-wayland|vulkan)\.so.*'
host+='|libdrm_.*|libwayland-.*|libX11.*|libxcb.*|libpipewire-0\.3.*|libpulse.*|libasound.*|libfontconfig.*|libfreetype.*'
host+='|lib(z|expat|uuid|selinux|dbus-1|systemd|udev|cap|gcrypt|gpg-error)\.so.*)$'
queue=("$app/usr/bin/rustclipper" "$own/gst-plugin-scanner" "$own"/gstreamer-1.0/*.so)
while [ ${#queue[@]} -gt 0 ]; do
    item=${queue[0]}; queue=("${queue[@]:1}")
    while read -r name _ path _; do
        [[ $name =~ $host ]] && continue
        [ "$path" = not ] && { echo "$item precisa de $name" >&2; exit 1; }
        [ -e "$own/lib/$name" ] && continue
        install -m644 "$path" "$own/lib/$name"
        queue+=("$own/lib/$name")
    done < <(LD_LIBRARY_PATH="$cache/ffmpeg-$ffmpeg/lib" ldd "$item" | grep '=>')
done
for l in x264 x265 faad postproc; do
    if compgen -G "$own/lib/lib$l*" >/dev/null; then echo "biblioteca GPL incluída: $l" >&2; exit 1; fi
done
# RPATH relativo em vez de LD_LIBRARY_PATH, que vazaria para outros programas.
# shellcheck disable=SC2016
{
    patchelf --set-rpath '$ORIGIN/../lib/rustclipper/lib' "$app/usr/bin/rustclipper"
    patchelf --set-rpath '$ORIGIN/lib' "$own/gst-plugin-scanner"
    find "$own/gstreamer-1.0" -name '*.so' -exec patchelf --set-rpath '$ORIGIN/../lib' {} +
    find "$own/lib" -type f -exec patchelf --set-rpath '$ORIGIN' {} +
}
# Licenças das bibliotecas incluídas.
for f in "$own"/lib/* "$own"/gstreamer-1.0/*; do
    pkg=$(dpkg -S "*/$(basename "$f")" 2>/dev/null | head -1 | cut -d: -f1) || true
    [ -n "$pkg" ] && [ -e "/usr/share/doc/$pkg/copyright" ] && install -Dm644 "/usr/share/doc/$pkg/copyright" "$app/usr/share/licenses/$pkg/copyright"
done
printf 'FFmpeg %s, LGPL-2.1-or-later\nhttps://github.com/FFmpeg/FFmpeg/tree/n%s\n' $ffmpeg $ffmpeg | install -Dm644 /dev/stdin "$app/usr/share/licenses/ffmpeg/README"

ln -s usr/bin/rustclipper "$app/AppRun"
ln -s "usr/share/applications/$id.desktop" "$app/$id.desktop"
cp "$root/packaging/icons/256.png" "$app/$id.png"; ln -s "$id.png" "$app/.DirIcon"

fetch runtime-x86_64 "https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64" 2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
mksquashfs "$app" "$work/fs" -root-owned -noappend -comp zstd -Xcompression-level 19 -b 256K -quiet -no-progress
mkdir -p "$(dirname "$out")"
cat "$cache/runtime-x86_64" "$work/fs" >"$out"; chmod 755 "$out"
