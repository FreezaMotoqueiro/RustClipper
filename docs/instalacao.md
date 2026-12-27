# Instalação

## CachyOS e Arch Linux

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
sudo apt install ./rustclipper_0.1.0_amd64.deb
```

O `apt` instala as dependências. O pacote usa a glibc do Ubuntu 24.04 e não serve
para versões anteriores.

## Fedora

Há um `.rpm` gerado, ainda não instalado em um Fedora real. H.264 e VA-API para
H.264 e HEVC precisam dos pacotes do RPM Fusion.

## Outras distribuições

Instale o GStreamer 1.22 ou mais novo com os plugins base, good, bad e PipeWire, e
extraia `rustclipper-0.1.0-linux-x86_64.tar.gz` ou compile com
`cargo build --release -p rustclipper-app`.

## Windows 10 e 11

Execute `RustClipper-Setup-x86_64.exe`. A instalação é por usuário e não pede
administrador. Tudo o que o programa precisa vai junto.

O arquivo não tem assinatura digital, então o SmartScreen pode avisar. Só continue
se o arquivo veio deste repositório.

O zip portátil dispensa instalação: extraia e abra `RustClipper.exe`.

Instalação silenciosa: `RustClipper-Setup-x86_64.exe /S /D=C:\Caminho`.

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
