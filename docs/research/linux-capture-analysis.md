# Captura de tela no Linux

| Caminho | Comportamento | Evidência | No RustClipper | Limitação |
|---|---|---|---|---|
| Portal ScreenCast e PipeWire | o sistema pergunta o que compartilhar e entrega um nó | Confirmada por observação: sway, xdg-desktop-portal e PipeWire 1.0.5 | caminho único no Wayland; guarda a permissão quando o portal permite | quem escolhe a tela é a janela do sistema |
| DMA-BUF até VA-API | quadros ficam na GPU | Confirmada por código-fonte (OBS); Hipótese pendente de validação no RustClipper | primeira tentativa quando o driver oferece | não testado, pois não havia GPU |
| `pipewiresrc` com `keepalive-time` | repete o último quadro em tela parada | Confirmada por observação | mantém gravação contínua | |
| X11 por `ximagesrc` | copia a tela raiz | Confirmada por observação: Xvfb | monitor, região, janela e combinação | passa pela memória comum |
| KMS direto | exige privilégio elevado | Decisão arquitetural: não usar | nunca pede root | menos direto que ferramentas que o usam |
| Portal GlobalShortcuts | o sistema registra os atalhos | Confirmada por documentação; ausente no sway usado | usado quando existe | sem ele, usar `rustclipper replay save` em atalho do ambiente |

O xdg-desktop-portal-wlr 0.7.1 recusou a captura sem GPU, porque exige um formato
DMA-BUF mesmo para memória comum. O teste local usou uma cópia dele sem essa
condição; o RustClipper não foi alterado para isso.

O GPU Screen Recorder, citado como referência, não teve o código analisado.
