# Análise do AMD Software Adrenalin

- **Aplicativo:** AMD Software Adrenalin Edition.
- **Versão:** não identificada; a página de suporte não informa uma versão única.
- **Fonte:** [AMD DH3-023](https://www.amd.com/en/resources/support-articles/faqs/DH3-023.html).
- **Limitação:** não havia Windows com Radeon nem instalação autorizada. Nada aqui
  vem de observação do programa ou de análise do binário.

| Funcionalidade | Comportamento | Evidência | No RustClipper | Compatibilidade |
|---|---|---|---|---|
| Perfis de qualidade | Baixo 720p60 a 5 Mb/s, Médio 60 fps a 10 Mb/s, Alto a 30 Mb/s e personalizado | Confirmada por documentação | níveis proporcionais à resolução, FPS e codec, e modo personalizado | Windows e Linux |
| Resolução e FPS | 360p a 2160p ou a do jogo; 30 ou 60 | Confirmada por documentação | original por padrão, tamanhos comuns e FPS livre | Windows e Linux |
| Codecs | AV1, HEVC e AVC | Confirmada por documentação | os mesmos e VP9, conforme o teste de cada codificador | depende da placa |
| Instant Replay | até 20 minutos, passos de 15 s | Confirmada por documentação | 15 s a 15 min, como pede a especificação | Windows e Linux |
| Instant GIF | 1 a 30 s em três tamanhos | Confirmada por documentação | GIF pelo editor, com tamanho, FPS e estimativa real | Windows e Linux |
| Microfone | faixa separada e apertar para falar | Confirmada por documentação | ambos | Windows e Linux |
| Região | captura de área da área de trabalho | Confirmada por documentação | modo região | Windows e X11 |
| Pasta e atalhos | `Vídeos\Radeon ReLive`; atalhos alteráveis | Confirmada por documentação | pasta de vídeos do sistema, subpastas por jogo; atalhos editáveis | Windows e Linux |
| Navegação, transições, galeria e comportamento minimizado | não estudados | Hipótese pendente de validação | fluxo próprio | |

A identidade visual (nome, símbolo, cores, disposição) é própria. Nenhum recurso
gráfico ou código da AMD foi usado.
