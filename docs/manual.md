# Manual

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
| Microfone | Ctrl+Shift+M |
| Ligar ou desligar replay | Ctrl+Shift+I |

Existem mais ações sem atalho definido, como salvar 15, 30, 60 ou 300 segundos.
Todos mudam em **Configurações**. No Wayland, o ambiente pode pedir confirmação e
ter a palavra final sobre a combinação.

## Monitores

Em **Captura**, escolha um monitor, vários em arquivos separados ou vários
combinados em um vídeo, com posições ajustáveis. Se um monitor for desconectado,
a captura para e avisa; ela não troca para outro sozinha.

## Áudio

Sistema, microfone e aplicativos têm volume e ajuste de sincronia próprios. Com
faixas separadas, cada um vai para uma trilha do arquivo. Use MKV ou MP4 e um
editor que mostre várias trilhas.

## Jogos

Jogos detectados ganham pasta própria e podem ter FPS, qualidade e duração de
replay próprios em **Jogos**. Um programa não reconhecido pode ser adicionado
manualmente.

## Galeria, player e editor

A galeria busca, filtra, renomeia, favorita e manda para a lixeira. No editor,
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
rustclipper open --page gallery
rustclipper daemon
rustclipper replay save --seconds 30
rustclipper replay enable | disable
rustclipper recording start | stop | pause | resume | toggle
rustclipper screenshot
rustclipper microphone on | off | toggle
rustclipper status --json
rustclipper monitors
rustclipper encoders
rustclipper quit
rustclipper update check          # também: status, download, install, install-on-exit, cancel, skip, later
```

Se o ambiente não oferecer atalhos globais, associe `rustclipper replay save` a uma
tecla nas configurações dele.

## Quando algo falha

**Desempenho** mostra o codificador em uso, quadros perdidos e memória.
**Diagnóstico** lista componentes ausentes e gera um relatório local para você
anexar a um pedido de ajuda. Ele não é enviado a ninguém.
