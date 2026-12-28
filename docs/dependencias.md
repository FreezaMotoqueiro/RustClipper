# Dependências e licenças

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
|---|---|---|---|
| ab_glyph | 0.2.33 | Apache-2.0 | ✔ |
| ab_glyph_rasterizer | 0.1.10 | Apache-2.0 |  |
| accesskit | 0.25.2 | MIT OR Apache-2.0 |  |
| accesskit_atspi_common | 0.21.2 | MIT OR Apache-2.0 |  |
| accesskit_consumer | 0.39.3 | MIT OR Apache-2.0 |  |
| accesskit_ios | 0.3.0 | MIT OR Apache-2.0 |  |
| accesskit_macos | 0.27.3 | MIT OR Apache-2.0 |  |
| accesskit_unix | 0.24.2 | MIT OR Apache-2.0 |  |
| accesskit_windows | 0.35.3 | MIT OR Apache-2.0 |  |
| accesskit_winit | 0.34.3 | Apache-2.0 |  |
| adler2 | 2.0.1 | 0BSD OR MIT OR Apache-2.0 |  |
| adler32furious | 0.1.2 | MIT OR Apache-2.0 |  |
| ahash | 0.8.17 | MIT OR Apache-2.0 |  |
| aho-corasick | 1.1.5 | Unlicense OR MIT |  |
| android-activity | 0.6.2 | MIT OR Apache-2.0 |  |
| android_system_properties | 0.1.7 | MIT OR Apache-2.0 |  |
| anstream | 1.0.1 | MIT OR Apache-2.0 |  |
| anstyle | 1.0.15 | MIT OR Apache-2.0 |  |
| anstyle-parse | 1.0.1 | MIT OR Apache-2.0 |  |
| anstyle-query | 1.1.6 | MIT OR Apache-2.0 |  |
| anstyle-wincon | 3.0.12 | MIT OR Apache-2.0 |  |
| anyhow | 1.0.105 | MIT OR Apache-2.0 | ✔ |
| arboard | 3.7.0 | MIT OR Apache-2.0 | ✔ |
| arrayvec | 0.7.9 | MIT OR Apache-2.0 |  |
| as-raw-xcb-connection | 1.0.1 | MIT OR Apache-2.0 |  |
| ashpd | 0.14.3 | MIT | ✔ |
| async-broadcast | 0.7.2 | MIT OR Apache-2.0 |  |
| async-channel | 2.5.0 | Apache-2.0 OR MIT |  |
| async-executor | 1.14.1 | Apache-2.0 OR MIT |  |
| async-io | 2.7.0 | Apache-2.0 OR MIT |  |
| async-lock | 3.5.0 | Apache-2.0 OR MIT |  |
| async-process | 2.6.0 | Apache-2.0 OR MIT |  |
| async-recursion | 1.2.0 | MIT OR Apache-2.0 |  |
| async-signal | 0.2.15 | Apache-2.0 OR MIT |  |
| async-task | 4.8.0 | Apache-2.0 OR MIT |  |
| async-trait | 0.1.95 | MIT OR Apache-2.0 |  |
| atomic-waker | 1.1.2 | Apache-2.0 OR MIT |  |
| atomic_refcell | 0.1.14 | Apache-2.0 OR MIT |  |
| atspi | 0.29.0 | Apache-2.0 OR MIT |  |
| atspi-common | 0.13.0 | Apache-2.0 OR MIT |  |
| atspi-proxies | 0.13.0 | Apache-2.0 OR MIT |  |
| autocfg | 1.5.2 | Apache-2.0 OR MIT |  |
| aws-lc-rs | 1.20.0 | ISC AND (Apache-2.0 OR ISC) |  |
| aws-lc-sys | 0.48.0 | ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0) |  |
| base64 | 0.23.1 | MIT OR Apache-2.0 |  |
| bit-set | 0.10.0 | Apache-2.0 OR MIT |  |
| bit-set | 0.11.1 | Apache-2.0 OR MIT |  |
| bit-vec | 0.10.2 | Apache-2.0 OR MIT |  |
| bit-vec | 0.9.1 | Apache-2.0 OR MIT |  |
| bitflags | 1.3.2 | MIT/Apache-2.0 |  |
| bitflags | 2.13.2 | MIT OR Apache-2.0 |  |
| block-buffer | 0.10.4 | MIT OR Apache-2.0 |  |
| block-buffer | 0.12.3 | MIT OR Apache-2.0 |  |
| block2 | 0.5.1 | MIT |  |
| block2 | 0.6.2 | MIT |  |
| blocking | 1.7.0 | Apache-2.0 OR MIT |  |
| borsh | 1.9.0 | MIT OR Apache-2.0 |  |
| borsh-derive | 1.9.0 | Apache-2.0 |  |
| bumpalo | 3.20.4 | MIT OR Apache-2.0 |  |
| bytemuck | 1.25.2 | Zlib OR Apache-2.0 OR MIT |  |
| bytemuck_derive | 1.12.1 | Zlib OR Apache-2.0 OR MIT |  |
| byteorder | 1.5.1 | Unlicense OR MIT |  |
| byteorder-lite | 0.1.0 | Unlicense OR MIT |  |
| bytes | 1.12.2 | MIT | ✔ |
| calloop | 0.13.0 | MIT |  |
| calloop-wayland-source | 0.3.0 | MIT |  |
| cc | 1.16.0 | MIT OR Apache-2.0 |  |
| cfg-expr | 0.20.11 | MIT OR Apache-2.0 |  |
| cfg-if | 1.0.5 | MIT OR Apache-2.0 |  |
| cfg_aliases | 0.2.2 | MIT |  |
| cgl | 0.3.2 | MIT / Apache-2.0 |  |
| chacha20 | 0.10.2 | MIT OR Apache-2.0 |  |
| chrono | 0.4.46 | MIT OR Apache-2.0 | ✔ |
| cipher | 0.5.3 | MIT OR Apache-2.0 |  |
| clap | 4.6.10 | MIT OR Apache-2.0 | ✔ |
| clap_builder | 4.6.10 | MIT OR Apache-2.0 |  |
| clap_derive | 4.6.9 | MIT OR Apache-2.0 |  |
| clap_lex | 1.1.2 | MIT OR Apache-2.0 |  |
| clipboard-win | 5.5.1 | BSL-1.0 |  |
| cmake | 0.1.58 | MIT OR Apache-2.0 |  |
| cmov | 0.5.4 | Apache-2.0 OR MIT |  |
| codespan-reporting | 0.13.1 | Apache-2.0 |  |
| color | 0.3.3 | Apache-2.0 OR MIT |  |
| color_quant | 1.1.0 | MIT | ✔ |
| colorchoice | 1.0.6 | MIT OR Apache-2.0 |  |
| concurrent-queue | 2.5.0 | Apache-2.0 OR MIT |  |
| constant_time_eq | 0.6.2 | CC0-1.0 OR MIT-0 OR Apache-2.0 |  |
| core-foundation | 0.10.1 | MIT OR Apache-2.0 |  |
| core-foundation | 0.9.4 | MIT OR Apache-2.0 |  |
| core-foundation-sys | 0.8.7 | MIT OR Apache-2.0 |  |
| core-graphics | 0.23.2 | MIT OR Apache-2.0 |  |
| core-graphics-types | 0.1.3 | MIT OR Apache-2.0 |  |
| core_detect | 1.0.0 | MIT/Apache-2.0 |  |
| cpufeatures | 0.2.17 | MIT OR Apache-2.0 |  |
| cpufeatures | 0.3.2 | MIT OR Apache-2.0 |  |
| crc32fast | 1.5.6 | MIT OR Apache-2.0 |  |
| crossbeam-channel | 0.5.17 | MIT OR Apache-2.0 | ✔ |
| crossbeam-queue | 0.3.14 | MIT OR Apache-2.0 |  |
| crossbeam-utils | 0.8.23 | MIT OR Apache-2.0 |  |
| crunchy | 0.2.4 | MIT |  |
| crypto-common | 0.1.7 | MIT OR Apache-2.0 |  |
| crypto-common | 0.2.2 | MIT OR Apache-2.0 |  |
| ct-codecs | 1.1.8 | MIT |  |
| ctutils | 0.4.9 | Apache-2.0 OR MIT |  |
| cursor-icon | 1.2.0 | MIT OR Apache-2.0 OR Zlib |  |
| deranged | 0.5.9 | MIT OR Apache-2.0 |  |
| digest | 0.10.7 | MIT OR Apache-2.0 |  |
| digest | 0.11.3 | MIT OR Apache-2.0 |  |
| directories | 6.0.0 | MIT OR Apache-2.0 | ✔ |
| dirs-sys | 0.5.0 | MIT OR Apache-2.0 |  |
| dispatch | 0.2.0 | MIT |  |
| dispatch2 | 0.3.1 | Zlib OR Apache-2.0 OR MIT |  |
| dlib | 0.5.3 | MIT |  |
| doctest-file | 1.1.1 | 0BSD |  |
| document-features | 0.2.12 | MIT OR Apache-2.0 |  |
| downcast-rs | 1.2.1 | MIT/Apache-2.0 |  |
| dpi | 0.1.2 | Apache-2.0 AND MIT |  |
| dunce | 1.0.5 | CC0-1.0 OR MIT-0 OR Apache-2.0 |  |
| ecolor | 0.38.1 | MIT OR Apache-2.0 |  |
| eframe | 0.38.1 | MIT OR Apache-2.0 | ✔ |
| egui | 0.38.1 | MIT OR Apache-2.0 |  |
| egui-wgpu | 0.38.1 | MIT OR Apache-2.0 |  |
| egui-winit | 0.38.1 | MIT OR Apache-2.0 |  |
| egui_glow | 0.38.1 | MIT OR Apache-2.0 |  |
| either | 1.19.0 | MIT OR Apache-2.0 |  |
| emath | 0.38.1 | MIT OR Apache-2.0 |  |
| endi | 1.1.1 | MIT |  |
| enumflags2 | 0.7.12 | MIT OR Apache-2.0 |  |
| enumflags2_derive | 0.7.12 | MIT OR Apache-2.0 |  |
| epaint | 0.38.1 | MIT OR Apache-2.0 |  |
| epaint_default_fonts | 0.38.1 | (MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0 |  |
| equivalent | 1.0.3 | Apache-2.0 OR MIT |  |
| errno | 0.3.15 | MIT OR Apache-2.0 |  |
| error-code | 3.4.1 | BSL-1.0 |  |
| euclid | 0.22.14 | MIT OR Apache-2.0 |  |
| event-listener | 5.4.2 | Apache-2.0 OR MIT |  |
| event-listener-strategy | 0.5.4 | Apache-2.0 OR MIT |  |
| fallible-iterator | 0.3.0 | MIT/Apache-2.0 |  |
| fallible-streaming-iterator | 0.1.9 | MIT/Apache-2.0 |  |
| fastrand | 2.5.0 | Apache-2.0 OR MIT | ✔ |
| fax | 0.2.7 | MIT |  |
| fdeflate | 0.3.7 | MIT OR Apache-2.0 |  |
| fearless_simd | 1.4.0 | Apache-2.0 OR MIT |  |
| fearless_simd_macros | 0.1.0 | Apache-2.0 OR MIT |  |
| find-msvc-tools | 0.1.18 | MIT OR Apache-2.0 |  |
| fixedbitset | 0.5.9 | MIT OR Apache-2.0 |  |
| flate2 | 1.2.0 | MIT OR Apache-2.0 |  |
| fnv | 1.0.7 | Apache-2.0 / MIT |  |
| foldhash | 0.1.5 | Zlib |  |
| foldhash | 0.2.0 | Zlib |  |
| font-types | 0.12.7 | MIT OR Apache-2.0 |  |
| foreign-types | 0.5.0 | MIT/Apache-2.0 |  |
| foreign-types-macros | 0.2.4 | MIT/Apache-2.0 |  |
| foreign-types-shared | 0.3.1 | MIT/Apache-2.0 |  |
| fs4 | 1.1.1 | MIT OR Apache-2.0 | ✔ |
| futures-channel | 0.3.34 | MIT OR Apache-2.0 |  |
| futures-core | 0.3.34 | MIT OR Apache-2.0 |  |
| futures-executor | 0.3.34 | MIT OR Apache-2.0 |  |
| futures-io | 0.3.34 | MIT OR Apache-2.0 |  |
| futures-lite | 2.7.0 | Apache-2.0 OR MIT |  |
| futures-macro | 0.3.34 | MIT OR Apache-2.0 |  |
| futures-sink | 0.3.34 | MIT OR Apache-2.0 |  |
| futures-task | 0.3.34 | MIT OR Apache-2.0 |  |
| futures-util | 0.3.34 | MIT OR Apache-2.0 | ✔ |
| generic-array | 0.14.7 | MIT |  |
| gethostname | 1.1.0 | Apache-2.0 |  |
| getrandom | 0.2.17 | MIT OR Apache-2.0 |  |
| getrandom | 0.4.4 | MIT OR Apache-2.0 |  |
| gif | 0.14.2 | MIT OR Apache-2.0 | ✔ |
| gio-sys | 0.22.11 | MIT |  |
| gl_generator | 0.14.0 | Apache-2.0 |  |
| glib | 0.22.11 | MIT |  |
| glib-macros | 0.22.11 | MIT |  |
| glib-sys | 0.22.11 | MIT |  |
| glifo | 0.5.0 | Apache-2.0 OR MIT |  |
| global-hotkey | 0.11.0 | Apache-2.0 OR MIT | ✔ |
| glow | 0.17.0 | MIT OR Apache-2.0 OR Zlib |  |
| glutin | 0.32.3 | Apache-2.0 |  |
| glutin-winit | 0.5.0 | MIT |  |
| glutin_egl_sys | 0.7.1 | Apache-2.0 |  |
| glutin_glx_sys | 0.6.1 | Apache-2.0 |  |
| glutin_wgl_sys | 0.6.1 | Apache-2.0 |  |
| gobject-sys | 0.22.9 | MIT |  |
| gstreamer | 0.25.4 | MIT OR Apache-2.0 | ✔ |
| gstreamer-app | 0.25.2 | MIT OR Apache-2.0 | ✔ |
| gstreamer-app-sys | 0.25.4 | MIT |  |
| gstreamer-audio | 0.25.4 | MIT OR Apache-2.0 |  |
| gstreamer-audio-sys | 0.25.4 | MIT |  |
| gstreamer-base | 0.25.4 | MIT OR Apache-2.0 |  |
| gstreamer-base-sys | 0.25.4 | MIT |  |
| gstreamer-pbutils | 0.25.4 | MIT OR Apache-2.0 | ✔ |
| gstreamer-pbutils-sys | 0.25.4 | MIT |  |
| gstreamer-sys | 0.25.4 | MIT |  |
| gstreamer-video | 0.25.4 | MIT OR Apache-2.0 | ✔ |
| gstreamer-video-sys | 0.25.4 | MIT |  |
| guillotiere | 0.7.0 | MIT/Apache-2.0 |  |
| half | 2.7.1 | MIT OR Apache-2.0 |  |
| harfrust | 0.15.0 | MIT |  |
| hashbrown | 0.15.5 | MIT OR Apache-2.0 |  |
| hashbrown | 0.17.2 | MIT OR Apache-2.0 |  |
| hashlink | 0.12.3 | MIT OR Apache-2.0 |  |
| heck | 0.5.0 | MIT OR Apache-2.0 |  |
| hermit-abi | 0.5.3 | MIT OR Apache-2.0 |  |
| hex | 0.4.3 | MIT OR Apache-2.0 |  |
| hmac | 0.13.0 | MIT OR Apache-2.0 |  |
| http | 1.6.0 | MIT OR Apache-2.0 |  |
| httparse | 1.10.1 | MIT OR Apache-2.0 |  |
| hybrid-array | 0.4.16 | MIT OR Apache-2.0 |  |
| iana-time-zone | 0.1.65 | MIT OR Apache-2.0 |  |
| iana-time-zone-haiku | 0.1.2 | MIT OR Apache-2.0 |  |
| ico | 0.6.0 | MIT |  |
| image | 0.25.10 | MIT OR Apache-2.0 | ✔ |
| image-webp | 0.2.5 | MIT OR Apache-2.0 |  |
| indexmap | 2.15.0 | Apache-2.0 OR MIT |  |
| inout | 0.2.6 | MIT OR Apache-2.0 |  |
| interprocess | 2.4.11 | 0BSD OR Apache-2.0 | ✔ |
| is-docker | 0.2.0 | MIT |  |
| is-wsl | 0.4.0 | MIT |  |
| is_terminal_polyfill | 1.70.2 | MIT OR Apache-2.0 |  |
| itertools | 0.15.0 | MIT OR Apache-2.0 |  |
| itoa | 1.0.19 | MIT OR Apache-2.0 |  |
| jiff | 1.1.1 | Unlicense OR MIT |  |
| jiff-core | 1.1.1 | Unlicense OR MIT |  |
| jiff-static | 1.1.1 | Unlicense OR MIT |  |
| jni | 0.22.5 | MIT OR Apache-2.0 |  |
| jni-macros | 0.22.5 | MIT OR Apache-2.0 |  |
| jni-sys | 0.3.1 | MIT OR Apache-2.0 |  |
| jni-sys | 0.4.1 | MIT OR Apache-2.0 |  |
| jni-sys-macros | 0.4.1 | MIT OR Apache-2.0 |  |
| jobserver | 0.1.36 | MIT OR Apache-2.0 |  |
| js-sys | 0.3.108 | MIT OR Apache-2.0 |  |
| keyboard-types | 0.8.3 | MIT OR Apache-2.0 |  |
| khronos_api | 3.1.0 | Apache-2.0 |  |
| ksni | 0.4.0 | Unlicense | ✔ |
| kstring | 2.0.2 | MIT OR Apache-2.0 |  |
| kurbo | 0.13.2 | Apache-2.0 OR MIT |  |
| lazy_static | 1.5.1 | MIT OR Apache-2.0 |  |
| libc | 0.2.192 | MIT OR Apache-2.0 | ✔ |
| libloading | 0.8.9 | ISC |  |
| libm | 0.2.16 | MIT |  |
| libredox | 0.1.25 | MIT |  |
| libsqlite3-sys | 0.41.0 | MIT |  |
| linebender_resource_handle | 0.1.1 | Apache-2.0 OR MIT |  |
| linux-raw-sys | 0.12.1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |  |
| linux-raw-sys | 0.4.15 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |  |
| litrs | 1.1.0 | MIT OR Apache-2.0 |  |
| lock_api | 0.4.14 | MIT OR Apache-2.0 |  |
| log | 0.4.35 | MIT OR Apache-2.0 |  |
| mac-notification-sys | 0.6.16 | MIT/Apache-2.0 |  |
| matchers | 0.2.0 | MIT |  |
| memchr | 2.8.4 | Unlicense OR MIT |  |
| memmap2 | 0.9.12 | MIT OR Apache-2.0 |  |
| memoffset | 0.9.1 | MIT |  |
| minisign | 0.11.0 | MIT | ✔ |
| minisign-verify | 0.3.2 | MIT | ✔ |
| miniz_oxide | 0.8.9 | MIT OR Zlib OR Apache-2.0 |  |
| miniz_oxide | 0.9.1 | MIT OR Zlib OR Apache-2.0 |  |
| mio | 1.2.6 | MIT |  |
| moxcms | 0.8.2 | BSD-3-Clause OR Apache-2.0 |  |
| muda | 0.22.3 | Apache-2.0 OR MIT |  |
| muldiv | 1.0.1 | MIT |  |
| naga | 30.0.2 | MIT OR Apache-2.0 |  |
| naga-types | 30.0.2 | MIT OR Apache-2.0 |  |
| ndk | 0.9.0 | MIT OR Apache-2.0 |  |
| ndk-context | 0.1.1 | MIT OR Apache-2.0 |  |
| ndk-sys | 0.6.0+11769913 | MIT OR Apache-2.0 |  |
| nix | 0.32.0 | MIT |  |
| nohash-hasher | 0.2.0 | Apache-2.0 OR MIT |  |
| nom | 8.0.0 | MIT |  |
| notify-rust | 4.19.1 | MIT OR Apache-2.0 | ✔ |
| ntapi | 0.4.3 | Apache-2.0 OR MIT |  |
| nu-ansi-term | 0.50.3 | MIT |  |
| num-conv | 0.2.2 | MIT OR Apache-2.0 |  |
| num-integer | 0.1.47 | MIT OR Apache-2.0 |  |
| num-rational | 0.4.2 | MIT OR Apache-2.0 |  |
| num-traits | 0.2.19 | MIT OR Apache-2.0 |  |
| num_enum | 0.7.6 | BSD-3-Clause OR MIT OR Apache-2.0 |  |
| num_enum_derive | 0.7.6 | BSD-3-Clause OR MIT OR Apache-2.0 |  |
| objc-sys | 0.3.5 | MIT |  |
| objc2 | 0.5.3 | MIT |  |
| objc2 | 0.6.5 | MIT |  |
| objc2-app-kit | 0.2.2 | MIT |  |
| objc2-app-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT |  |
| objc2-cloud-kit | 0.2.2 | MIT |  |
| objc2-contacts | 0.2.2 | MIT |  |
| objc2-core-data | 0.2.2 | MIT |  |
| objc2-core-foundation | 0.3.2 | Zlib OR Apache-2.0 OR MIT |  |
| objc2-core-graphics | 0.3.2 | Zlib OR Apache-2.0 OR MIT |  |
| objc2-core-image | 0.2.2 | MIT |  |
| objc2-core-location | 0.2.2 | MIT |  |
| objc2-encode | 4.1.0 | MIT |  |
| objc2-foundation | 0.2.2 | MIT |  |
| objc2-foundation | 0.3.2 | MIT |  |
| objc2-io-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT |  |
| objc2-io-surface | 0.3.2 | Zlib OR Apache-2.0 OR MIT |  |
| objc2-link-presentation | 0.2.2 | MIT |  |
| objc2-metal | 0.2.2 | MIT |  |
| objc2-quartz-core | 0.2.2 | MIT |  |
| objc2-symbols | 0.2.2 | MIT |  |
| objc2-ui-kit | 0.2.2 | MIT |  |
| objc2-ui-kit | 0.3.2 | Zlib OR Apache-2.0 OR MIT |  |
| objc2-uniform-type-identifiers | 0.2.2 | MIT |  |
| objc2-uniform-type-identifiers | 0.3.2 | Zlib OR Apache-2.0 OR MIT |  |
| objc2-user-notifications | 0.2.2 | MIT |  |
| once_cell | 1.21.4 | MIT OR Apache-2.0 |  |
| once_cell_polyfill | 1.70.2 | MIT OR Apache-2.0 |  |
| open | 5.4.5 | MIT | ✔ |
| openssl-probe | 0.2.2 | MIT OR Apache-2.0 |  |
| option-ext | 0.2.0 | MPL-2.0 |  |
| option-operations | 0.6.1 | MIT/Apache-2.0 |  |
| orbclient | 0.3.55 | MIT |  |
| ordered-stream | 0.2.1 | MIT OR Apache-2.0 |  |
| os_pipe | 1.2.4 | MIT |  |
| owned_ttf_parser | 0.25.3 | Apache-2.0 |  |
| parking | 2.2.1 | Apache-2.0 OR MIT |  |
| parking_lot | 0.12.5 | MIT OR Apache-2.0 | ✔ |
| parking_lot_core | 0.9.12 | MIT OR Apache-2.0 |  |
| pastey | 0.2.4 | MIT OR Apache-2.0 |  |
| pbkdf2 | 0.13.0 | MIT OR Apache-2.0 |  |
| peniko | 0.6.1 | Apache-2.0 OR MIT |  |
| percent-encoding | 2.3.2 | MIT OR Apache-2.0 |  |
| petgraph | 0.8.3 | MIT OR Apache-2.0 |  |
| phf | 0.14.0 | MIT |  |
| phf_generator | 0.14.0 | MIT |  |
| phf_macros | 0.14.0 | MIT |  |
| phf_shared | 0.14.0 | MIT |  |
| pin-project | 1.2.0 | Apache-2.0 OR MIT |  |
| pin-project-internal | 1.2.0 | Apache-2.0 OR MIT |  |
| pin-project-lite | 0.2.19 | Apache-2.0 OR MIT |  |
| piper | 0.2.5 | MIT OR Apache-2.0 |  |
| pkg-config | 0.3.34 | MIT OR Apache-2.0 |  |
| plain | 0.2.3 | MIT/Apache-2.0 |  |
| png | 0.18.1 | MIT OR Apache-2.0 |  |
| polling | 3.12.0 | Apache-2.0 OR MIT |  |
| pollster | 1.0.3 | MIT OR Apache-2.0 |  |
| polycool | 0.4.0 | MIT OR Apache-2.0 |  |
| portable-atomic | 1.15.0 | Apache-2.0 OR MIT |  |
| portable-atomic-util | 0.2.8 | Apache-2.0 OR MIT |  |
| powerfmt | 0.2.1 | MIT OR Apache-2.0 |  |
| proc-macro-crate | 3.5.0 | MIT OR Apache-2.0 |  |
| proc-macro2 | 1.0.113 | MIT OR Apache-2.0 |  |
| profiling | 1.0.18 | MIT OR Apache-2.0 |  |
| proptest | 1.12.0 | MIT OR Apache-2.0 |  |
| pulldown-cmark | 0.13.6 | MIT | ✔ |
| pxfm | 0.2.4 | BSD-3-Clause OR Apache-2.0 |  |
| quick-error | 1.2.3 | MIT/Apache-2.0 |  |
| quick-error | 2.0.1 | MIT/Apache-2.0 |  |
| quick-xml | 0.41.0 | MIT |  |
| quote | 1.0.47 | MIT OR Apache-2.0 |  |
| r-efi | 7.2.0 | MIT OR Apache-2.0 OR LGPL-2.1-or-later |  |
| rand | 0.10.5 | MIT OR Apache-2.0 |  |
| rand_core | 0.10.1 | MIT OR Apache-2.0 |  |
| rand_xorshift | 0.5.0 | MIT OR Apache-2.0 |  |
| raw-window-handle | 0.6.2 | MIT OR Apache-2.0 OR Zlib |  |
| read-fonts | 0.46.0 | MIT OR Apache-2.0 |  |
| recvmsg | 1.0.0 | 0BSD |  |
| redox_syscall | 0.4.1 | MIT |  |
| redox_syscall | 0.5.18 | MIT |  |
| redox_syscall | 0.9.5 | MIT |  |
| redox_users | 0.5.3 | MIT |  |
| regex-automata | 0.4.19 | MIT OR Apache-2.0 |  |
| regex-syntax | 0.8.12 | MIT OR Apache-2.0 |  |
| renderdoc-sys | 1.1.0 | MIT OR Apache-2.0 |  |
| rfd | 0.18.0 | MIT | ✔ |
| ring | 0.17.14 | Apache-2.0 AND ISC |  |
| rpassword | 7.5.5 | Apache-2.0 | ✔ |
| rsqlite-vfs | 0.2.0 | MIT |  |
| rtoolbox | 0.0.8 | Apache-2.0 |  |
| rusqlite | 0.44.0 | MIT | ✔ |
| rustc-hash | 1.1.0 | Apache-2.0/MIT |  |
| rustc-hash | 2.1.5 | Apache-2.0 OR MIT |  |
| rustc_version | 0.4.1 | MIT OR Apache-2.0 |  |
| rustix | 0.38.44 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |  |
| rustix | 1.1.7 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |  |
| rustls | 0.23.49 | Apache-2.0 OR ISC OR MIT |  |
| rustls-native-certs | 0.8.5 | Apache-2.0 OR ISC OR MIT |  |
| rustls-pki-types | 1.16.0 | MIT OR Apache-2.0 |  |
| rustls-platform-verifier | 0.7.1 | MIT OR Apache-2.0 |  |
| rustls-platform-verifier-android | 0.2.0 | MIT OR Apache-2.0 |  |
| rustls-webpki | 0.103.17 | ISC |  |
| rustversion | 1.0.23 | MIT OR Apache-2.0 |  |
| rusty-fork | 0.3.1 | MIT/Apache-2.0 |  |
| salsa20 | 0.11.0 | MIT OR Apache-2.0 |  |
| schannel | 0.1.31 | MIT |  |
| scoped-tls | 1.0.1 | MIT/Apache-2.0 |  |
| scopeguard | 1.2.0 | MIT OR Apache-2.0 |  |
| scrypt | 0.12.0 | MIT OR Apache-2.0 |  |
| security-framework | 3.7.0 | MIT OR Apache-2.0 |  |
| security-framework-sys | 2.17.0 | MIT OR Apache-2.0 |  |
| self_cell | 1.3.0 | Apache-2.0 OR GPL-2.0-only |  |
| semver | 1.0.28 | MIT OR Apache-2.0 | ✔ |
| send_wrapper | 0.6.0 | MIT/Apache-2.0 |  |
| serde | 1.0.230 | MIT OR Apache-2.0 | ✔ |
| serde_core | 1.0.230 | MIT OR Apache-2.0 |  |
| serde_derive | 1.0.230 | MIT OR Apache-2.0 |  |
| serde_json | 1.0.157 | MIT OR Apache-2.0 | ✔ |
| serde_repr | 0.1.21 | MIT OR Apache-2.0 |  |
| serde_spanned | 1.1.3 | MIT OR Apache-2.0 |  |
| sha2 | 0.10.9 | MIT OR Apache-2.0 | ✔ |
| sha2 | 0.11.3 | MIT OR Apache-2.0 | ✔ |
| sharded-slab | 0.1.7 | MIT |  |
| shlex | 2.0.1 | MIT OR Apache-2.0 |  |
| signal-hook | 0.4.7 | MIT OR Apache-2.0 | ✔ |
| signal-hook-registry | 1.4.9 | MIT OR Apache-2.0 |  |
| simd-adler32 | 0.3.10 | MIT |  |
| simd_cesu8 | 1.2.1 | Apache-2.0 OR MIT |  |
| simdutf8 | 0.1.5 | MIT OR Apache-2.0 |  |
| siphasher | 1.0.6 | MIT OR Apache-2.0 |  |
| sirocco | 0.4.3 | MIT OR Apache-2.0 |  |
| skrifa | 0.49.0 | MIT OR Apache-2.0 |  |
| slab | 0.4.12 | MIT |  |
| slotmap | 1.1.1 | Zlib |  |
| smallvec | 1.16.7 | MIT OR Apache-2.0 |  |
| smithay-client-toolkit | 0.19.2 | MIT |  |
| smol_str | 0.2.2 | MIT OR Apache-2.0 |  |
| socket2 | 0.6.7 | MIT OR Apache-2.0 |  |
| sqlite-wasm-rs | 0.7.1 | MIT |  |
| stable_deref_trait | 1.2.1 | MIT OR Apache-2.0 |  |
| static_assertions | 1.1.0 | MIT OR Apache-2.0 |  |
| strsim | 0.11.1 | MIT |  |
| subtle | 2.6.1 | BSD-3-Clause |  |
| syn | 2.0.119 | MIT OR Apache-2.0 |  |
| syn | 3.0.11 | MIT OR Apache-2.0 |  |
| synstructure | 0.14.0 | MIT |  |
| sys-locale | 0.3.2 | MIT OR Apache-2.0 | ✔ |
| sysinfo | 0.38.4 | MIT | ✔ |
| system-deps | 9.0.1 | MIT OR Apache-2.0 |  |
| target-lexicon | 0.13.5 | Apache-2.0 WITH LLVM-exception |  |
| tauri-winrt-notification | 0.7.3 | MIT OR Apache-2.0 | ✔ |
| tauri-winrt-notification | 0.8.1 | MIT OR Apache-2.0 | ✔ |
| tempfile | 3.27.0 | MIT OR Apache-2.0 | ✔ |
| thiserror | 1.0.69 | MIT OR Apache-2.0 | ✔ |
| thiserror | 2.0.24 | MIT OR Apache-2.0 | ✔ |
| thiserror-impl | 1.0.69 | MIT OR Apache-2.0 |  |
| thiserror-impl | 2.0.24 | MIT OR Apache-2.0 |  |
| thread_local | 1.1.10 | MIT OR Apache-2.0 |  |
| tiff | 0.11.3 | MIT |  |
| time | 0.3.55 | MIT OR Apache-2.0 |  |
| time-core | 0.1.9 | MIT OR Apache-2.0 |  |
| tokio | 1.55.1 | MIT | ✔ |
| tokio-macros | 2.7.2 | MIT |  |
| toml | 1.2.3+spec-1.1.0 | MIT OR Apache-2.0 | ✔ |
| toml_datetime | 1.1.3+spec-1.1.0 | MIT OR Apache-2.0 |  |
| toml_edit | 0.25.22+spec-1.1.0 | MIT OR Apache-2.0 |  |
| toml_parser | 1.1.7+spec-1.1.0 | MIT OR Apache-2.0 |  |
| toml_writer | 1.2.0+spec-1.1.0 | MIT OR Apache-2.0 |  |
| tracing | 0.1.45 | MIT | ✔ |
| tracing-attributes | 0.1.32 | MIT |  |
| tracing-core | 0.1.37 | MIT |  |
| tracing-log | 0.2.0 | MIT |  |
| tracing-subscriber | 0.3.24 | MIT | ✔ |
| trash | 5.4.2 | MIT | ✔ |
| tray-icon | 0.29.0 | MIT OR Apache-2.0 | ✔ |
| tree_magic_mini | 3.2.2 | MIT |  |
| ttf-parser | 0.25.1 | MIT OR Apache-2.0 |  |
| type-map | 0.5.1 | MIT/Apache-2.0 |  |
| typed-path | 0.13.0 | MIT OR Apache-2.0 |  |
| typenum | 1.20.1 | MIT OR Apache-2.0 |  |
| uds_windows | 1.2.1 | MIT |  |
| unarray | 0.1.4 | MIT OR Apache-2.0 |  |
| unicase | 2.10.0 | MIT OR Apache-2.0 |  |
| unicode-general-category | 1.1.0 | Apache-2.0 |  |
| unicode-ident | 1.0.27 | (MIT OR Apache-2.0) AND Unicode-3.0 |  |
| unicode-properties | 0.1.5 | (MIT OR Apache-2.0) AND Unicode-3.0 |  |
| unicode-segmentation | 1.14.0 | MIT OR Apache-2.0 |  |
| unicode-width | 0.2.3 | MIT OR Apache-2.0 |  |
| untrusted | 0.9.0 | ISC |  |
| ureq | 3.6.1 | MIT OR Apache-2.0 | ✔ |
| ureq-proto | 0.7.3 | MIT OR Apache-2.0 |  |
| urlencoding | 2.1.3 | MIT |  |
| utf8-zero | 0.8.1 | MIT OR Apache-2.0 |  |
| utf8parse | 0.2.2 | Apache-2.0 OR MIT |  |
| uuid | 1.30.0 | Apache-2.0 OR MIT |  |
| valuable | 0.1.1 | MIT |  |
| vcpkg | 0.2.15 | MIT/Apache-2.0 |  |
| vello_common | 0.4.0 | Apache-2.0 OR MIT |  |
| vello_cpu | 0.4.0 | Apache-2.0 OR MIT |  |
| version-compare | 0.2.2 | MIT |  |
| version_check | 0.9.5 | MIT/Apache-2.0 |  |
| wait-timeout | 0.2.1 | MIT/Apache-2.0 |  |
| wasi | 0.11.1+wasi-snapshot-preview1 | Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT |  |
| wasm-bindgen | 0.2.131 | MIT OR Apache-2.0 |  |
| wasm-bindgen-futures | 0.4.81 | MIT OR Apache-2.0 |  |
| wasm-bindgen-macro | 0.2.131 | MIT OR Apache-2.0 |  |
| wasm-bindgen-macro-support | 0.2.131 | MIT OR Apache-2.0 |  |
| wasm-bindgen-shared | 0.2.131 | MIT OR Apache-2.0 |  |
| wayland-backend | 0.3.17 | MIT |  |
| wayland-client | 0.31.15 | MIT | ✔ |
| wayland-csd-frame | 0.3.0 | MIT |  |
| wayland-cursor | 0.31.14 | MIT |  |
| wayland-protocols | 0.32.13 | MIT | ✔ |
| wayland-protocols-plasma | 0.3.12 | MIT |  |
| wayland-protocols-wlr | 0.3.12 | MIT | ✔ |
| wayland-scanner | 0.31.11 | MIT |  |
| wayland-sys | 0.31.11 | MIT |  |
| web-sys | 0.3.108 | MIT OR Apache-2.0 |  |
| web-time | 1.1.0 | MIT OR Apache-2.0 |  |
| webpki-root-certs | 1.0.12 | CDLA-Permissive-2.0 |  |
| webpki-roots | 1.0.12 | CDLA-Permissive-2.0 |  |
| weezl | 0.1.12 | MIT OR Apache-2.0 |  |
| wgpu | 30.0.2 | MIT OR Apache-2.0 |  |
| wgpu-core | 30.0.2 | MIT OR Apache-2.0 |  |
| wgpu-core-deps-windows-linux-android | 30.0.2 | MIT OR Apache-2.0 |  |
| wgpu-hal | 30.0.2 | MIT OR Apache-2.0 |  |
| wgpu-naga-bridge | 30.0.2 | MIT OR Apache-2.0 |  |
| wgpu-types | 30.0.2 | MIT OR Apache-2.0 |  |
| widestring | 1.2.1 | MIT OR Apache-2.0 |  |
| winapi | 0.3.9 | MIT/Apache-2.0 |  |
| winapi-i686-pc-windows-gnu | 0.4.0 | MIT/Apache-2.0 |  |
| winapi-x86_64-pc-windows-gnu | 0.4.0 | MIT/Apache-2.0 |  |
| windows | 0.101.0 | MIT OR Apache-2.0 | ✔ |
| windows | 0.61.3 | MIT OR Apache-2.0 | ✔ |
| windows | 0.62.2 | MIT OR Apache-2.0 | ✔ |
| windows-collections | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-collections | 0.2.0 | MIT OR Apache-2.0 |  |
| windows-collections | 0.3.2 | MIT OR Apache-2.0 |  |
| windows-core | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-core | 0.61.2 | MIT OR Apache-2.0 |  |
| windows-core | 0.62.2 | MIT OR Apache-2.0 |  |
| windows-future | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-future | 0.2.1 | MIT OR Apache-2.0 |  |
| windows-future | 0.3.2 | MIT OR Apache-2.0 |  |
| windows-implement | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-implement | 0.60.2 | MIT OR Apache-2.0 |  |
| windows-interface | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-interface | 0.59.3 | MIT OR Apache-2.0 |  |
| windows-link | 0.1.3 | MIT OR Apache-2.0 |  |
| windows-link | 0.100.0 | MIT OR Apache-2.0 |  |
| windows-link | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-link | 0.2.1 | MIT OR Apache-2.0 |  |
| windows-numerics | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-numerics | 0.2.0 | MIT OR Apache-2.0 |  |
| windows-numerics | 0.3.1 | MIT OR Apache-2.0 |  |
| windows-reference | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-result | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-result | 0.3.4 | MIT OR Apache-2.0 |  |
| windows-result | 0.4.1 | MIT OR Apache-2.0 |  |
| windows-strings | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-strings | 0.4.2 | MIT OR Apache-2.0 |  |
| windows-strings | 0.5.1 | MIT OR Apache-2.0 |  |
| windows-sys | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-sys | 0.52.0 | MIT OR Apache-2.0 |  |
| windows-sys | 0.59.0 | MIT OR Apache-2.0 |  |
| windows-sys | 0.61.2 | MIT OR Apache-2.0 |  |
| windows-targets | 0.52.6 | MIT OR Apache-2.0 |  |
| windows-threading | 0.1.0 | MIT OR Apache-2.0 |  |
| windows-threading | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-threading | 0.2.1 | MIT OR Apache-2.0 |  |
| windows-time | 0.101.0 | MIT OR Apache-2.0 |  |
| windows-version | 0.1.7 | MIT OR Apache-2.0 |  |
| windows_aarch64_gnullvm | 0.52.6 | MIT OR Apache-2.0 |  |
| windows_aarch64_msvc | 0.52.6 | MIT OR Apache-2.0 |  |
| windows_i686_gnu | 0.52.6 | MIT OR Apache-2.0 |  |
| windows_i686_gnullvm | 0.52.6 | MIT OR Apache-2.0 |  |
| windows_i686_msvc | 0.52.6 | MIT OR Apache-2.0 |  |
| windows_x86_64_gnu | 0.52.6 | MIT OR Apache-2.0 |  |
| windows_x86_64_gnullvm | 0.52.6 | MIT OR Apache-2.0 |  |
| windows_x86_64_msvc | 0.52.6 | MIT OR Apache-2.0 |  |
| winit | 0.30.13 | Apache-2.0 |  |
| winnow | 1.0.5 | MIT |  |
| winreg | 0.56.0 | MIT | ✔ |
| winresource | 0.1.34 | MIT | ✔ |
| wl-clipboard-rs | 0.9.5 | MIT OR Apache-2.0 |  |
| x11-dl | 2.21.0 | MIT |  |
| x11rb | 0.13.2 | MIT OR Apache-2.0 | ✔ |
| x11rb | 0.14.0 | MIT OR Apache-2.0 | ✔ |
| x11rb-protocol | 0.13.2 | MIT OR Apache-2.0 |  |
| x11rb-protocol | 0.14.0 | MIT OR Apache-2.0 |  |
| xcursor | 0.3.12 | MIT |  |
| xkbcommon-dl | 0.4.2 | MIT |  |
| xkeysym | 0.2.1 | MIT OR Apache-2.0 OR Zlib |  |
| xml-rs | 0.8.29 | MIT |  |
| yoke | 0.8.4 | Unicode-3.0 |  |
| yoke-derive | 0.8.4 | Unicode-3.0 |  |
| zbus | 5.19.0 | MIT |  |
| zbus | 6.9.0 | MIT |  |
| zbus-lockstep | 0.5.2 | MIT |  |
| zbus-lockstep-macros | 0.5.2 | MIT |  |
| zbus_macros | 5.19.0 | MIT |  |
| zbus_macros | 6.9.0 | MIT |  |
| zbus_names | 4.3.5 | MIT |  |
| zbus_utils | 6.2.0 | MIT |  |
| zbus_xml | 5.2.1 | MIT |  |
| zcheapstr | 1.4.0 | MIT |  |
| zerocopy | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |  |
| zerocopy-derive | 0.8.66 | BSD-2-Clause OR Apache-2.0 OR MIT |  |
| zerofrom | 0.1.8 | Unicode-3.0 |  |
| zerofrom-derive | 0.1.8 | Unicode-3.0 |  |
| zeroize | 1.9.2 | Apache-2.0 OR MIT |  |
| zeroize_derive | 1.5.0 | Apache-2.0 OR MIT |  |
| zip | 9.10.1 | MIT | ✔ |
| zlib-rs | 0.6.10 | Zlib |  |
| zmij | 1.0.23 | MIT |  |
| zocket | 0.2.2 | MIT |  |
| zopfli | 0.8.4 | Apache-2.0 |  |
| zruntime | 0.2.5 | MIT |  |
| zune-core | 0.5.6 | MIT OR Apache-2.0 OR Zlib |  |
| zune-jpeg | 0.5.19 | MIT OR Apache-2.0 OR Zlib |  |
| zvariant | 5.15.1 | MIT |  |
| zvariant_derive | 5.15.1 | MIT |  |
| zvariant_utils | 4.2.0 | MIT |  |
