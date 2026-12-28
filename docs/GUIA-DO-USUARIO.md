# Guia do usuário

Como baixar, instalar e usar o RustClipper, sem termos técnicos.

> Os instaladores começam na versão 0.2.1. Se a
> [página de versões](https://github.com/FreezaMotoqueiro/RustClipper/releases) ainda não
> mostra um arquivo da tabela abaixo, ele ainda não foi publicado.

## Qual arquivo baixar

Abra a [versão mais recente](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest) e
escolha pelo seu sistema:

| Seu sistema | Arquivo |
|---|---|
| Windows 10 ou 11 | `RustClipper-Setup.exe` |
| Windows, sem instalar | `RustClipper-Windows-Portable.zip` |
| CachyOS ou Arch | `rustclipper-x86_64.pkg.tar.zst` |
| Ubuntu 24.04 ou Debian 13, ou mais novos | `rustclipper_amd64.deb` |
| Fedora | `rustclipper-x86_64.rpm` |
| Outro Linux | `RustClipper-x86_64.AppImage` |

Os arquivos com número no nome são os mesmos. Os demais, como `SHA256SUMS`, servem para
conferência e você não precisa deles.

## Windows

1. Abra o `RustClipper-Setup.exe`.
2. Escolha os atalhos e se ele inicia com o Windows, e clique em **Instalar**.
3. Abra o RustClipper pelo menu Iniciar.

Não é preciso senha de administrador nem instalar outro programa.

**Apareceu "O Windows protegeu o computador".** O instalador ainda não tem assinatura digital
paga, e o SmartScreen avisa sobre programas pouco conhecidos. Confira se o arquivo veio de
`github.com/FreezaMotoqueiro/RustClipper`. Se veio e você quer continuar, clique em **Mais
informações** e **Executar assim mesmo**. Não desligue o antivírus nem o SmartScreen.

**Versão portátil.** Extraia o `.zip` inteiro em uma pasta e abra `RustClipper.exe`.

## CachyOS e Arch

Abra o arquivo com o instalador de pacotes do sistema, se houver um que aceite arquivos. Se não
houver, abra o terminal na pasta do arquivo:

```sh
sudo pacman -U ./rustclipper-x86_64.pkg.tar.zst
```

## Ubuntu e Debian

Clique duas vezes no arquivo e escolha **Instalar**. Se não funcionar, na pasta do arquivo:

```sh
sudo apt install ./rustclipper_amd64.deb
```

## Fedora

Clique duas vezes no arquivo e escolha **Instalar**. Se não funcionar, na pasta do arquivo:

```sh
sudo dnf install ./rustclipper-x86_64.rpm
```

## AppImage

1. Clique com o botão direito no arquivo, abra **Propriedades** e permita executar como programa.
2. Clique duas vezes para abrir.
3. O programa pergunta se deve entrar no menu de aplicativos. Se você aceitar, ele guarda uma
   cópia em `.local/bin`, na sua pasta pessoal, e o arquivo baixado pode ser apagado.

Para retirar do menu: **Configurações > Menu de aplicativos > Retirar do menu**.

**Não abriu.** Falta o FUSE em alguns sistemas. No terminal, na pasta do arquivo:

```sh
APPIMAGE_EXTRACT_AND_RUN=1 ./RustClipper-x86_64.AppImage
```

Se aparecer um erro com `GLIBC`, seu sistema é antigo demais para esta versão.

## Atualizar

O programa avisa quando há versão nova. Abra **Configurações > Atualizações** e confirme. Ele
espera a gravação terminar e mantém vídeos e configurações.

Também dá para baixar o instalador novo e abrir por cima do atual.

## Desinstalar

- **Windows:** Configurações do Windows, Aplicativos instalados, RustClipper, Desinstalar.
- **CachyOS e Arch:** `sudo pacman -R rustclipper`
- **Ubuntu e Debian:** `sudo apt remove rustclipper`
- **Fedora:** `sudo dnf remove rustclipper`
- **AppImage:** retire do menu pelas Configurações e apague o arquivo.

Seus vídeos e configurações ficam. Apague a pasta deles à mão se não quiser mais.

## Onde estão as gravações

Na pasta de vídeos do sistema, dentro de `RustClipper`. A página **Galeria** mostra todas, e a
pasta pode ser trocada em Configurações.

## Pedir ajuda

Descreva o problema em
[Issues](https://github.com/FreezaMotoqueiro/RustClipper/issues), com o seu sistema e a versão
mostrada em **Sobre**. A página **Diagnóstico** abre a pasta de registros. Antes de enviar um
registro, veja se ele não mostra nomes de pastas que você prefere não divulgar.
