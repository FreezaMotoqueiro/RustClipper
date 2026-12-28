# Histórico de alterações

## Não lançado

## 0.3.0-beta.1 (2026-12-28)

### Novidades

- Interface refeita: navegação no topo, tema preto e vermelho em todas as páginas e uma
  página **Gravar** com fonte, gravação, replay, prévia, dados da captura e clipes recentes.
- Mixer de áudio na página Gravar e em Áudio: medidores do sinal real em dBFS, ganho por
  canal de −60 a +12 dB, silêncio que preserva o ganho, nomes e ordem dos canais. Tudo muda
  sem reiniciar a captura e fica salvo.
- Prévia da fonte antes e durante a captura, com detalhe Econômico, Equilibrado, Alto ou
  desligada, tela cheia e ampliada.
- Galeria com abas por tipo, ordem crescente ou decrescente, filtros lembrados, seleção de
  vários arquivos e espiada rápida com a barra de espaço.
- Páginas próprias para Áudio, Vídeo e Atalhos, e Configurações separadas por categoria.
- Ganho de sistema e microfone por jogo.
- Avisos próprios por cima da tela, que não roubam o foco nem recebem cliques, com canto, monitor,
  duração, opacidade e som ajustáveis em **Configurações > Notificações**. Onde o sistema não
  permite, são usadas as notificações dele.
- Captura de área (`Ctrl+Shift+F11`): a tela congela, você ajusta a área e salva ou copia.
- `rustclipper screenshot` aceita `--fullscreen`, `--region` e `--monitor`, e liga o programa se
  ele estiver fechado.
- Capturas de tela em PNG, JPEG ou WebP, para arquivo, área de transferência ou os dois, com monitor
  e cursor próprios.
- Galeria: exclusão permanente com `Shift+Delete`, confirmação com a lista e o espaço, `Ctrl+A`,
  `F2`, `F5`, `Ctrl+E`, `Ctrl+Shift+C`, abrir em outro programa e copiar a imagem.
- O editor tem uma lista para escolher a gravação e abre vídeos de fora da galeria.
- Página de atalhos com o estado real de cada tecla, teste que mostra o que o sistema entregou,
  escolha por lista para Print Screen, Super e teclado numérico, e solução de conflitos.
- No KDE Plasma, uma tecla de outro programa pode ser entregue ao RustClipper com a sua
  autorização, sempre ou só durante jogos. Com ele fechado ou travado, a ação original acontece.
- `rustclipper hotkeys`: `status`, `diagnose`, `reconnect`, `conflicts`, `test`, `prioritize`,
  `restore` e `dispatch`.

### Correções

- Atalhos globais no KDE Plasma: agora são registrados direto no KDE. Antes falhavam se o
  programa fosse aberto fora do menu, ignoravam uma combinação trocada no RustClipper e ficavam
  mudos para sempre se o pedido de autorização fosse fechado uma vez.
- Os atalhos voltam sozinhos quando o ambiente gráfico ou o portal reinicia, e esperam por ele
  quando o RustClipper inicia primeiro.
- Uma tecla presa não repete a ação, e o microfone de falar enquanto pressiona não fica aberto
  quando a conexão cai, a tela bloqueia ou o computador suspende.
- Uma combinação antiga inválida não impede mais de salvar outras configurações.
- Duas consultas simultâneas aos dispositivos de áudio podiam derrubar o processo de captura.
- Com o codificador abaixo do tempo real, o atraso crescia sem limite e uma gravação iniciada
  depois podia terminar vazia. Agora os quadros repetidos que chegariam tarde são descartados.
- O primeiro clique direito na galeria fechava o próprio menu, e **Editar** só funcionava depois
  de abrir um vídeo antes.
- Capturas de tela funcionam com o replay desligado e usam a captura aberta quando ela existe, sem
  novo pedido de permissão no Wayland e sem perder quadros da gravação.
- Avisos do replay sumiam em jogos em tela cheia: o KDE Plasma silencia as notificações comuns
  nessa situação e enquanto a tela é compartilhada.
- No Wayland, depois de parar uma captura, a próxima gravação ou captura de tela podia ficar
  esperando para sempre.
- Um portal do sistema que não responde não prende mais as capturas de tela nem o encerramento.
- Uma falha ao excluir vários arquivos não impede mais os outros, e cada falha é informada.
- A prévia reduz o próprio ritmo quando o codificador está no limite.

### Alterações

- `rustclipper open --page` aceita `record`, `audio`, `video` e `hotkeys`. Os nomes antigos
  `home`, `capture` e `editor` continuam funcionando.
- As configurações da 0.2.1 são lidas sem conversão, e o que você escolheu nelas é mantido.
- `status --json` descreve os atalhos com mais detalhes, em `hotkeys.shortcuts`.

## 0.2.1 (2026-12-28)

### Novidades

- Atualização pela interface, em Configurações > Atualizações: consulta, notas,
  download retomável, instalação e volta à versão anterior se a nova não abrir.
- Canais Estável e Beta, versão ignorada, adiamento e instalação ao encerrar.
- `rustclipper update` na linha de comando.
- AppImage, com o GStreamer incluído.
- Página Sobre com versão, commit e tipo de instalação.
- Instalador do Windows em português e inglês, com escolha de atalhos e de início com o Windows,
  e opções de reparar ou desinstalar quando o programa já existe.
- O AppImage pode entrar no menu de aplicativos, sem senha de administrador.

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
- O desinstalador do Windows apaga só os arquivos do programa.

### Instalação

- Primeira versão com instaladores prontos. Quem compilou uma anterior precisa instalar esta
  à mão. As próximas chegam pela interface.

## 0.2.0 (2026-12-28)

Publicada só como página, com o código-fonte e sem instaladores. As mudanças dela saem na
0.2.1, a primeira com arquivos para baixar.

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
