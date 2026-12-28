# Instalação

Detalhes técnicos. Para um passo a passo simples, veja o [guia do usuário](GUIA-DO-USUARIO.md).

Os arquivos estão em
[Releases](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest). Nos
comandos, troque `VERSÃO` pelo número.

## CachyOS e Arch Linux

```sh
sudo pacman -U rustclipper-VERSÃO-1-x86_64.pkg.tar.zst
```

Ou compile o repositório:

```sh
git clone https://github.com/FreezaMotoqueiro/RustClipper
cd RustClipper/packaging/arch
makepkg -si
```

Para codificar na Radeon: `sudo pacman -S --needed gst-plugin-va mesa`. Para a
alternativa pela CPU: `gst-plugins-ugly`. No Plasma com Wayland,
`xdg-desktop-portal-kde` precisa estar instalado, o que é o normal.

Confira o que funciona na sua placa:

```sh
rustclipper daemon &
rustclipper encoders
```

`vah264enc`, `vah265enc` ou `vaav1enc` com resultado positivo indicam codificação
na GPU. Algumas distribuições retiram H.264 e HEVC do Mesa; nesse caso, use AV1 ou
a versão completa do Mesa.

## Ubuntu 24.04 e Debian 13

```sh
sudo apt install ./rustclipper_VERSÃO_amd64.deb
```

O `apt` instala as dependências. O pacote usa a glibc do Ubuntu 24.04 e não serve
para versões anteriores.

## Fedora

```sh
sudo dnf install ./rustclipper-VERSÃO-1.x86_64.rpm
```

H.264 e VA-API para H.264 e HEVC precisam dos pacotes do RPM Fusion.

## Outras distribuições

O AppImage leva o que precisa, exceto os drivers, e serve para sistemas com
glibc 2.39 ou mais nova:

```sh
chmod +x RustClipper-VERSÃO-linux-x86_64.AppImage
./RustClipper-VERSÃO-linux-x86_64.AppImage
```

Deixe-o em uma pasta sua, para ele poder se atualizar. Sem FUSE, defina
`APPIMAGE_EXTRACT_AND_RUN=1`.

`./RustClipper-VERSÃO-linux-x86_64.AppImage integrate` coloca o programa no menu de aplicativos, só
para o seu usuário, e `integrate --remove` retira.

Como alternativa, instale o GStreamer 1.22 ou mais novo com os plugins base, good, bad e PipeWire, e
extraia `RustClipper-VERSÃO-linux-x86_64.tar.gz` ou compile com
`cargo build --release -p rustclipper-app`.

## Windows 10 e 11

Execute `RustClipper-VERSÃO-windows-x86_64-setup.exe`. A instalação é por usuário e não pede
administrador. Tudo o que o programa precisa vai junto.

O arquivo não tem assinatura digital, então o SmartScreen pode avisar. Só continue
se o arquivo veio deste repositório.

O zip portátil dispensa instalação: extraia e abra `RustClipper.exe`.

Instalação silenciosa: `RustClipper-VERSÃO-windows-x86_64-setup.exe /S /D=C:\Caminho`. Ela cria só o
atalho do menu Iniciar e não liga o início com o Windows. Sobre uma instalação existente, encerra o
programa, finalizando uma gravação em andamento.

## Atualizar

Em **Configurações > Atualizações** o programa consulta, baixa, confere e instala.
No Linux com pacote, o sistema pede a sua senha. Se algo der errado, veja
[RECOVERY.md](RECOVERY.md).

A 0.1.0 e a 0.2.0 não se atualizam sozinhas: instale a 0.2.1 por cima.

## Remover

Use o gerenciador de pacotes ou Aplicativos Instalados no Windows. Vídeos,
configurações e biblioteca ficam. No Linux, se o início automático estava ligado,
desligue-o antes nas Configurações, ou apague
`~/.config/autostart/io.github.freezamotoqueiro.RustClipper.desktop`.

## Onde ficam os dados

| | Linux | Windows |
|---|---|---|
| Vídeos | pasta de vídeos do sistema, em `RustClipper` | idem |
| Configurações | `~/.config/rustclipper` | `%APPDATA%\RustClipper` |
| Registros | página Diagnóstico, botão da pasta de registros | idem |
