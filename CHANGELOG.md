# Histórico de alterações

## Não lançado

### Novidades

- Atualização pela interface, em Configurações > Atualizações: consulta, notas,
  download retomável, instalação e volta à versão anterior se a nova não abrir.
- Canais Estável e Beta, versão ignorada, adiamento e instalação ao encerrar.
- `rustclipper update` na linha de comando.
- AppImage, com o GStreamer incluído.
- Página Sobre com versão, commit e tipo de instalação.

### Correções

- Gravações convertidas para MP4 ou MOV, e cortes sem recodificar, perdiam cerca de 30%
  dos quadros de áudio, o que causava falhas no som.
- Gravações perdiam o som do primeiro quarto de segundo, de novo ao retomar da pausa e em
  cada arquivo dividido, e o som sobrava depois do último quadro.
- No Windows, abrir o programa durante uma atualização podia impedir a troca do executável.
- O MP4 podia ficar uma fração de segundo mais longo quando o áudio começava atrasado.

### Segurança

- Só são aceitas atualizações assinadas pelo projeto e baixadas do repositório oficial.
- A conferência é refeita como administrador antes de instalar um pacote no Linux.

### Alterações

- Uma atualização espera gravações, salvamentos e exportações, e religa o replay.
- Nomes de todos os pacotes padronizados com a versão.
- O instalador do Windows remove as bibliotecas da versão anterior.

### Instalação

- Quem usa a 0.1.0 precisa instalar esta versão à mão. As próximas chegam pela interface.

## 0.1.0 (2026-12-27)

Primeira versão.

- Replay instantâneo em RAM, disco ou híbrido, com salvamentos simultâneos.
- Gravação com pausa, junto com o replay, e recuperação de interrompidas.
- Captura no Windows, X11 e Wayland: monitor, vários monitores, janela e região.
- Áudio do sistema, microfone e aplicativos, em faixas separadas ou misturadas.
- Escolha de codificador por teste real de codificação.
- Detecção de jogos, perfis e pastas por jogo.
- Galeria, player, editor, exportação e GIF.
- Atalhos globais, bandeja, notificações, início automático e linha de comando.
- Interface em português e inglês, com assistente inicial.
- Pacotes para Arch, Debian/Ubuntu, Fedora e Windows, e CI.
- Memória parada reduzida de 125 para 41 MiB no ambiente de medição.
