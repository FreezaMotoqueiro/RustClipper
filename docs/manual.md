# Manual

## A janela

No topo ficam **Captura**, **Jogos**, **Galeria** e **Desempenho**, o sino com os avisos
recentes e a engrenagem das configurações. Dentro de Captura há **Gravar**, **Replay
instantâneo**, **Áudio**, **Vídeo** e **Atalhos**.

![Página Gravar com o mixer aberto](imagens/tela-mixer.png)

Em **Gravar**, o lado esquerdo tem a fonte, a gravação, o replay e os volumes. À direita está
a prévia, com os dados reais da captura embaixo. O painel inferior alterna entre **Clipes
recentes** e **Mixer de áudio**; arraste a borda de cima para mudar a altura ou use a seta
para recolher.

A prévia não altera a gravação. Passe o mouse sobre ela para desligar, ampliar ou usar a tela
inteira; o detalhe fica em **Configurações > Aparência**. Em um computador sem placa de vídeo,
**Econômico** ou desligada poupa bastante processador.

## Primeira vez

O assistente pergunta idioma, monitor, qualidade, áudio, duração do replay, pasta,
atalhos e início automático. O microfone começa desligado. Antes de o assistente
terminar, nada é capturado.

No Wayland, o sistema abre a própria janela para você escolher a tela. O
RustClipper não consegue pular essa etapa.

## Replay instantâneo

1. Ligue em **Replay**, ou com `Ctrl+Shift+I`.
2. Quando algo acontecer, aperte `Ctrl+Shift+S`.
3. O trecho aparece na galeria, e a captura continua.

Se houver menos tempo guardado do que o pedido, ele salva o que existe e avisa.
O salvamento rápido pode incluir cerca de um segundo a mais no começo; o preciso
recodifica para começar no ponto exato.

## Gravação

`Ctrl+Shift+R` inicia e para. `Ctrl+Shift+P` pausa e continua. Replay e gravação
funcionam ao mesmo tempo. Se o computador desligar no meio, a galeria oferece
recuperar o arquivo na próxima vez.

## Atalhos iniciais

| Ação | Atalho |
|---|---|
| Iniciar ou parar gravação | Ctrl+Shift+R |
| Salvar replay | Ctrl+Shift+S |
| Pausar ou continuar | Ctrl+Shift+P |
| Capturar imagem | Ctrl+Shift+F12 |
| Capturar área | Ctrl+Shift+F11 |
| Microfone | Ctrl+Shift+M |
| Ligar ou desligar replay | Ctrl+Shift+I |

Existem mais ações sem atalho definido, como salvar 15, 30, 60 ou 300 segundos.
Todos mudam em **Captura > Atalhos**, que também abre em **Configurações > Atalhos**. A página
mostra o estado real de cada um:

| Estado | O que fazer |
|---|---|
| Ativo | nada |
| Em uso por outro programa | **Resolver** mostra as opções |
| Alterado no sistema | a tecla foi trocada nas telas do KDE; **Usar a minha** volta para a do RustClipper |
| Reconectando | esperar; os atalhos voltam sozinhos |
| Aguardando sua autorização | responder à janela do sistema |

**Testar atalhos** mostra o que o sistema entregou sem executar a ação. A janela não recebe
Print Screen, Super nem distingue o teclado numérico: para essas teclas use o botão de lista.

### Quando outro programa usa a tecla

No KDE Plasma, **Resolver > Usar no RustClipper** faz o KDE entregar a tecla ao RustClipper. É uma
mudança gravada no KDE, feita só quando você pede:

- com o RustClipper aberto, ele executa a ação dele;
- com ele fechado, travado ou no modo **Normal**, a ação original acontece, como abrir o Spectacle;
- **Devolver a tecla** desfaz tudo. Faça isso antes de desinstalar.

Em **Priorizar atalhos do RustClipper** você escolhe quando isso vale: sempre que ele estiver
aberto, só durante jogos ou nunca. **Desativado** desliga todos os atalhos globais.

Nos outros ambientes, escolha outra combinação ou mude a do outro programa. No Wayland fora do
KDE, o ambiente pede confirmação e tem a palavra final sobre a combinação.

## Capturas de tela

A captura funciona com o replay e a gravação ligados ou desligados e não interrompe nenhum dos
dois. **Capturar área** congela a tela: arraste para marcar, ajuste pelas bordas ou pelas setas
(com Shift, de 10 em 10 pixels) e confirme com Enter ou dois cliques. `Ctrl+C` copia, `Ctrl+S`
salva, e Esc ou o botão direito cancela. O arquivo é um recorte da imagem original.

Em **Configurações > Capturas de tela** você muda o formato, o monitor, o cursor, o destino e se a
área é salva ao soltar o mouse.

### Atalho pelo KDE Plasma

Se o atalho do RustClipper não chegar em um jogo, crie um no próprio Plasma: **Configurações do
Sistema > Teclado > Atalhos > Adicionar novo > Comando ou script**, com um destes comandos.

```
rustclipper screenshot
rustclipper screenshot --region
```

Com o AppImage, use o caminho completo do arquivo no lugar de `rustclipper`. Se outro programa, como
o Spectacle, já usa a combinação, escolha outra: o RustClipper não altera atalhos do sistema.

## Avisos

Os avisos aparecem por cima da tela por 3 segundos, sem tirar o foco do jogo e sem receber
cliques. Eles só dizem que algo foi salvo depois de o arquivo estar pronto. Em
**Configurações > Notificações** você escolhe quando, onde e como eles aparecem e testa o
resultado.

No Windows eles ficam fora da gravação. No Linux o sistema não oferece isso, então, se a tela
gravada for a mesma do aviso, **Avisos dentro da gravação** decide: mostrar mesmo assim, usar outro
monitor, só tocar um som ou não mostrar. Capturas de tela retiram o aviso antes.

## Monitores

Em **Captura > Gravar**, escolha um monitor. O segmento **Vários**, que aparece com mais de
um monitor, grava vários em arquivos separados ou vários
combinados em um vídeo, com posições ajustáveis. Se um monitor for desconectado,
a captura para e avisa; ela não troca para outro sozinha.

## Áudio

O mixer mostra o nível real de cada canal, depois do ganho, e a mistura final. A escala vai de
−60 a 0 dBFS; amarelo pede atenção, e o aviso vermelho indica estouro. Arraste o controle para
mudar o ganho, de −60 a +12 dB, ou digite o valor. Com Shift o ajuste é mais fino, e o duplo
clique volta a 0 dB. Silenciar preserva o ganho. Nada disso muda o volume do seu computador,
só o da gravação, e tudo vale na hora.

Em **Adicionar fonte** você escolhe aplicativos separados, onde o sistema oferece isso.
Nos três pontos de cada canal dá para renomear, reordenar e trocar o dispositivo.

Sistema, microfone e aplicativos têm volume e ajuste de sincronia próprios. Com
faixas separadas, cada um vai para uma trilha do arquivo. Use MKV ou MP4 e um
editor que mostre várias trilhas.

## Jogos

Jogos detectados ganham pasta própria e podem ter FPS, qualidade e duração de
replay próprios em **Jogos**, além do ganho de sistema e microfone. Um programa não reconhecido pode ser adicionado
manualmente.

## Galeria, player e editor

A galeria busca, filtra, renomeia, favorita, protege e exclui. Clique com o botão direito para
ver todas as ações.

| Tecla | Ação |
|---|---|
| Espaço | espiar sem sair da galeria |
| Enter | abrir |
| Ctrl+E | editar |
| Delete | enviar para a lixeira |
| Shift+Delete | excluir de vez, sempre com confirmação |
| Ctrl+A, Esc | selecionar tudo, limpar a seleção |
| F2 | renomear |
| F5 | procurar arquivos novos |
| Ctrl+F | buscar |
| Ctrl+Shift+C | copiar o caminho |

Se a lixeira não estiver disponível, nada é apagado: o programa avisa e pergunta antes de excluir
de vez.

O editor abre pelo menu do arquivo, pelo player ou pela página **Editor**, que lista as gravações;
marque início e fim, divida e remova partes. O original nunca é alterado.

- **Exportação rápida**: sem recodificar, corta nos quadros-chave.
- **Precisa**: recodifica, corta no quadro exato e permite recortar e mudar o
  tamanho.
- **GIF**: com tamanho, quadros por segundo e cores ajustáveis, prévia e estimativa de tamanho medida em uma
  amostra.

## Atualizações

Em **Configurações > Atualizações** você vê a versão instalada, consulta, lê as notas
e instala. A consulta automática pode ser desligada ou ter outro intervalo, e o
download automático começa desligado. Em conexão limitada ele espera, se você quiser.

Uma gravação nunca é interrompida sem você confirmar. O histórico do replay se perde
quando o programa reinicia; antes de instalar, dá para salvá-lo. O canal **Beta**
recebe versões de teste. Se algo falhar, veja [RECOVERY.md](RECOVERY.md).

## Linha de comando

```
rustclipper open --page gallery    # record, replay, audio, video, hotkeys, games, performance, settings
rustclipper daemon
rustclipper replay save --seconds 30
rustclipper replay enable | disable
rustclipper recording start | stop | pause | resume | toggle
rustclipper screenshot             # também: --fullscreen, --region, --monitor 1
rustclipper microphone on | off | toggle
rustclipper status --json
rustclipper monitors
rustclipper encoders
rustclipper quit
rustclipper update check          # também: status, download, install, install-on-exit, cancel, skip, later
```

Para os atalhos globais:

```sh
rustclipper hotkeys status                   # estado de cada tecla
rustclipper hotkeys diagnose                 # relatório para um pedido de ajuda
rustclipper hotkeys reconnect
rustclipper hotkeys conflicts
rustclipper hotkeys test save-replay         # espera a tecla, sem executar
rustclipper hotkeys prioritize screenshot    # KDE: recebe a tecla de outro programa
rustclipper hotkeys restore screenshot       # KDE: devolve a tecla
rustclipper hotkeys dispatch save-replay
```

Se o ambiente não oferecer atalhos globais, associe `rustclipper hotkeys dispatch save-replay` a
uma tecla nas configurações dele. Para ter uma alternativa quando o RustClipper estiver fechado,
escreva o programa depois de `--`: `rustclipper hotkeys dispatch screenshot -- spectacle -r`.

## Quando algo falha

**Desempenho** mostra o codificador em uso, quadros perdidos e memória.
**Diagnóstico** lista componentes ausentes e gera um relatório local para você
anexar a um pedido de ajuda. Ele não é enviado a ninguém.
