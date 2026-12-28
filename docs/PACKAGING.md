# Pacotes

| Arquivo | Script | Compatibilidade |
|---|---|---|
| `RustClipper-<v>-windows-x86_64-setup.exe` | `packaging/windows/build.sh` | Windows 10 e 11 |
| `RustClipper-<v>-windows-x86_64-portable.zip` | o mesmo | Windows 10 e 11 |
| `RustClipper-<v>-linux-x86_64.AppImage` | `packaging/linux/build.sh appimage` | glibc 2.39 ou mais nova |
| `rustclipper_<v>_amd64.deb` | `packaging/linux/build.sh deb` | Ubuntu 24.04, Debian 13 |
| `rustclipper-<v>-1.x86_64.rpm` | `packaging/linux/build.sh rpm` | Fedora atual |
| `RustClipper-<v>-linux-x86_64.tar.gz` | `packaging/linux/build.sh tar` | glibc 2.39; GStreamer do sistema |
| `rustclipper-<v>-1-x86_64.pkg.tar.zst` | `packaging/arch/PKGBUILD` | Arch e CachyOS atualizados |

O resultado vai para `dist/`, exceto o do Arch. O processador precisa ser x86_64
comum: não há compilação para um modelo específico.

O número da versão sai do `Cargo.toml`. Em versões de teste, `1.3.0-beta.1` vira
`1.3.0~beta.1` dentro do `.deb` e do `.rpm` e `1.3.0beta.1` no Arch, para cada
gerenciador ordenar antes da final.

## Por que Ubuntu 24.04

Os pacotes de Linux são compilados nele, com glibc 2.39. Uma base mais antiga, como
o Debian 12, alcançaria mais sistemas, mas o AppImage levaria o GStreamer 1.22, com
suporte pior a VA-API e PipeWire, que são o caminho principal em uma Radeon.

## Windows

Compilado a partir do Linux com MinGW, com o GStreamer oficial das *wheels* do PyPI,
fixadas por SHA-256 em `packaging/windows/requirements.txt`. O instalador (NSIS) é
por usuário, não pede administrador, segue o idioma do Windows, instala por cima da versão
anterior e nunca toca nos vídeos nem nas configurações. Sobre uma instalação existente, oferece
trocar, reparar ou desinstalar, mantém os atalhos escolhidos e pergunta antes de encerrar uma
gravação. O desinstalador apaga só os arquivos que o instalador criou.

`build.sh` compila; `package.sh` monta o zip e o instalador a partir de uma pasta pronta, e a
publicação o usa de novo depois de assinar. `scripts/test-signing.sh` testa a montagem e as
assinaturas com chaves descartáveis. O zip leva `README.txt`, `licenses/` e o
mesmo atualizador.

## AppImage

Leva os plugins do GStreamer que o programa usa e um FFmpeg compilado aqui, só com
os decodificadores necessários e sob LGPL. O x264, o x265 e o faad ficam de fora por
serem GPL. Sem GPU, a codificação usa OpenH264, SVT-AV1 ou VP9.

Os drivers de vídeo, o PipeWire, o Wayland, o X11 e a glibc são os do sistema. Sem
FUSE, abra com `APPIMAGE_EXTRACT_AND_RUN=1`.

`integrate` copia o arquivo para `~/.local/bin/RustClipper.AppImage` e cria a entrada e os ícones em
`~/.local/share`, sem root. `integrate --remove` desfaz. A interface oferece o mesmo uma vez, e
depois em Configurações. O atualizador troca o arquivo no lugar, então a entrada continua valendo.

## Arch

```sh
cd packaging/arch && makepkg -si
```

Nunca como root. Este PKGBUILD compila o repositório clonado; não está no AUR.

`packaging/aur/` tem um modelo do `rustclipper-bin`, que reaproveita o pacote publicado no GitHub.
Ele **não foi publicado nem testado** com um pacote real, porque ainda não existe um.

## Flatpak

`packaging/flatpak/` tem um manifesto com as permissões mínimas, **ainda não
compilado nem testado**. Falta:

1. gerar `cargo-sources.json` com o `flatpak-cargo-generator`;
2. compilar com `flatpak-builder` e conferir se o runtime traz `pipewiresrc`;
3. testar portal, VA-API e início automático dentro do Flatpak.

## Conferências

`scripts/lint.sh` valida scripts, workflows, metadados, licenças e falhas conhecidas
das dependências. O CI instala, atualiza e remove cada pacote no sistema a que ele se
destina.
