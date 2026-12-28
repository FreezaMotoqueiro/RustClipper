# Resultados dos testes

Data: 28/12/2026. Versão 0.2.0 e o que está em "Não lançado". Nada abaixo foi executado em uma placa de vídeo
nem em um computador físico.

## Ambientes

| Nome | Descrição |
|---|---|
| Local | máquina virtual, 4 núcleos, sem GPU, Ubuntu 24.04, GStreamer 1.24.2 |
| CI Ubuntu, CI Arch | executores do GitHub |
| CI Windows | executor `windows-latest` do GitHub, GStreamer 1.28.10 incluído no pacote |

## Automatizados

| Teste | Local |
|---|---|
| Formatação e clippy sem avisos | passou |
| Unidade: atualizador 52, core 38, interface 34, plataforma 31, mídia 18, motor 17, publicação (`xtask`) 14, biblioteca 8, aplicativo 1 | 213 de 213 |
| Mídia com fonte sintética: replay e gravação no mesmo codificador, divisão de arquivo, edição e exportação, recuperação, codecs por software, quadros B e sincronia, prévia e imagem sem perda na captura, medidores com sinal conhecido, codificador lento sem acumular atraso | 12 de 12 |

## Ponta a ponta no Linux

Os vídeos são conferidos com `ffprobe` e decodificação completa pelo FFmpeg, ou pela
cor de pontos conhecidos.

| Script | O que confere | Resultado local |
|---|---|---|
| `scripts/e2e.sh` | assistente obrigatório, instância única, replay com histórico parcial, gravação com replay e atalho global, pausa, imagem com e sem replay, dez imagens ao mesmo tempo, monitor inexistente, seleção de área com mouse e teclado e cancelamento, queda e volta do áudio, `kill -9` e recuperação, encerramento com gravação ativa | passou |
| `scripts/e2e-sources.sh` | monitor, três monitores separados, dois combinados com posição trocada, região, janela, monitor ausente não é trocado por outro, imagem por monitor e de uma área que cruza três | passou |
| `scripts/e2e-wayland.sh` | portal, PipeWire, replay e gravação no sway, aviso por cima da tela e ausente da imagem, imagem com e sem replay, seleção de área confirmada e cancelada, captura ligada de novo três vezes | passou, com uma cópia do xdg-desktop-portal-wlr sem a exigência de GPU |
| `scripts/e2e-plasma.py` | KWin 6.6.4 real sem monitor, com teclas reais: início antes do KWin, tecla presa, troca de combinação, mudança nas telas do KDE, KWin reiniciado, conflito, prioridade com o processo aberto, morto e travado, devolução da tecla, aviso por cima da tela aceito | passou, em Ubuntu 26.04 |

### Avisos, capturas e editor

| O que, em X11 virtual | Resultado |
|---|---|
| Primeiro clique direito na galeria e **Editar** sem abrir vídeo antes | falhava no código antigo, passa no novo; teste automático |
| Lista de gravações do editor, diálogos de lixeira e de exclusão permanente | conferido na tela, com arquivos descartáveis |
| Aviso de gravação iniciada, imagem salva (com contador) e aviso de teste | conferido na tela |
| `Avisos dentro da gravação`: mostrar, ocultar, só som e outro monitor, com um monitor só | só **mostrar** desenhou o aviso |
| Aviso com a janela minimizada e outra em primeiro plano | apareceu, o foco não mudou e o clique chegou à janela de baixo |
| Aviso de teste no KWin 5.27 sem monitor | apareceu no canto, em uma foto feita pelo próprio KWin |
| Portal que não responde | a imagem desiste em 2 minutos e o programa fecha em 5 s; antes, esperava sem fim |
| Método **Sistema** | uma chamada a `org.freedesktop.Notifications`; sem servidor real de notificações |
| Copiar, salvar e copiar, JPEG e WebP | lidos de volta com `xclip` e ImageMagick |
| Imagem sem replay | 10 a 23 ms para obter, 0,16 a 0,22 s até o arquivo |

O silêncio das notificações no KDE Plasma foi confirmado no código-fonte dele, não em uma sessão
Plasma. O som foi tocado em uma saída virtual e não foi ouvido.

A interface da 0.2.1 foi conferida visualmente em X11 virtual: assistente, todas as páginas,
galeria, player, editor, prévia de GIF e exportação precisa com recorte, cujo
arquivo foi decodificado.

### Atalhos no Plasma

Além do script, no mesmo KWin: Print, F13, Pause, Scroll Lock, teclado numérico, Super+F10,
Ctrl+Shift+1 e teclado ABNT2; portal do KDE com queda e volta; conflito resolvido pela interface;
0,00 s de CPU em 20 s parado; 10 ms do despachante até a ação. O `Print` do Spectacle foi conferido
com um programa no lugar dele, porque o Spectacle não abre sem placa de vídeo.

Não testado: Plasma em computador real, captura de imagem pelo portal do KDE, GNOME, Hyprland,
Flatpak, suspensão e bloqueio de tela reais.

### Interface nova

Conferida em X11 virtual, sem placa de vídeo, com captura e áudio reais: uma cena animada em um
monitor virtual e duas fontes de teste no PulseAudio, uma como saída e outra como microfone.

| O que | Resultado |
|---|---|
| Todas as páginas em 1240x780, comparadas com as imagens de referência | conferido na tela |
| Gravar em 860x560, em 3840x1700 e em escala 200% | conferido na tela |
| Parado, replay ligado, gravando, pausado, avisos, espiada rápida, menus da galeria | conferido na tela |
| Medidores acompanham o som; arrastar o ganho durante a gravação muda o controle rápido e o arquivo de configurações | passou |
| Altura do painel ajustada com o mouse | passou |
| Janela minimizada | nenhum uso de CPU em 8 s |
| Configurações com a estrutura da 0.2.1 lidas pela versão nova, sem perda | passou |
| Assistente, 10 etapas | conferido na tela |

Não testado: placa de vídeo, Plasma, Wayland com a interface nova, Windows na tela, áudio por
aplicativo no mixer, leitor de tela, troca física de dispositivo de áudio e uso prolongado.
Consumo comparado com a 0.2.1 em [docs/performance.md](docs/performance.md).

O `e2e.sh` também passou com o AppImage, usando só as bibliotecas dele.

`scripts/e2e-menu.sh` coloca o AppImage no menu em uma pasta de usuário temporária, abre pela entrada
criada sem o arquivo baixado e retira. A pergunta na interface foi conferida na tela.

## Atualização de ponta a ponta

Da versão `1.0.0-test.1` para a `1.0.0-test.2`, com um servidor local no lugar do
GitHub e uma chave descartável (`scripts/test-versions.sh`, `scripts/e2e-update.sh` e
`scripts/e2e-update-windows.ps1`). Cada execução instala a primeira, muda
preferências, grava, recusa um pacote e um manifesto adulterados, inicia outra
gravação, pede a atualização, confere que ela espera, atualiza e confere versão,
preferências, SHA-256 das gravações, integridade da biblioteca, replay religado, nova
gravação e que a versão não é oferecida de novo.

| Instalação | Onde | Resultado |
|---|---|---|
| AppImage | local | passou; uma terceira versão, que não abre, foi desfeita |
| `.deb` | local, Ubuntu 24.04 | passou, inclusive com a autorização negada |
| AppImage, `.deb` no Ubuntu e no Debian 13, `.rpm` no Fedora, Arch | CI | repetido a cada execução, tarefas "Arch Linux", "Versões de teste" e "Instalar, atualizar e remover" |
| Instalador e portátil do Windows | CI | repetido a cada execução, tarefa "Windows (instalar, gravar e atualizar)" |

Nos pacotes do sistema, a janela de senha foi substituída por um programa que
responde sim ou não. A autenticação real do Polkit, no Plasma, não foi testada.

A página Atualizações foi conferida na tela em português e inglês, em X11 virtual. Uma
atualização completa foi feita só com os botões, com o replay salvo antes.

### Matriz de cenários

**E**: de ponta a ponta. **U**: teste automatizado do atualizador com um servidor HTTP
local. **P**: pendente.

| Cenários | Como |
|---|---|
| versão igual, menor e maior; 1.9.0 para 1.10.0; beta para estável; estável ignora beta; beta recebe | U; igual e menor também E |
| sem versões publicadas; sem pacote para o sistema ou arquitetura; manifesto ausente ou inválido | U |
| assinatura inválida; resumo incorreto | U e E |
| download interrompido e retomado; sem internet; limite do GitHub; falta de espaço; pasta sem escrita | U |
| instalação cancelada ou não autorizada | E no Linux |
| portátil e instalador do Windows | E no CI |
| AppImage e pacote do pacman no CachyOS | E no Ubuntu e no contêiner do Arch; **P** no CachyOS |
| Flatpak | U para a detecção; **P** com um Flatpak real |
| gravação ativa; replay ativo | U e E |
| salvamento ou exportação em andamento | U |
| programa minimizado ou só na bandeja | E sem janela aberta; **P** com a bandeja real |
| encerramento durante o download | U para a retomada; **P** de ponta a ponta |
| falha na instalação; falha na primeira abertura; volta à versão anterior | U; a volta também E no AppImage |
| configurações, vídeos e SQLite preservados | E |
| duas solicitações ao mesmo tempo; versão ignorada; oferecida de novo quando sai outra | U |
| arquitetura errada; origem não autorizada | U |
| autenticação do gerenciador negada | E |
| versão nova do próprio auxiliar | E: cada atualização troca o auxiliar |
| continuar depois de reiniciar o computador | U |

### Publicação

`scripts/test-publish.sh` publica em um GitHub simulado: publicação completa, versão já
publicada intocada, falha passageira, envio interrompido e retomado, rascunho de outro commit
recusado, arquivo corrompido no envio, arquivo público alterado ou apagado, correção de uma linha
antiga, página publicada à mão sem instaladores (inclusive interrompida e com pacotes compilados de
novo, sem trocar nenhum arquivo público), página imutável ou com arquivos de outra origem, tag sem
`v`, mesma versão com e sem `v`, assinatura GPG, pacote faltando, secret vazio e chave de teste
recusada.

`scripts/test-signing.sh` monta o instalador e o zip com executáveis mínimos e chaves descartáveis:
assina os dois executáveis, o desinstalador e o instalador, recusa senha errada, certificado de outro
uso e a falta de certificado no modo `required`, e detecta um instalador alterado. Não usou carimbo de
tempo nem certificado reconhecido pelo Windows.

`cargo xtask signing setup` foi usado em um terminal, em uma cópia do repositório com chave
descartável: cria, reaproveita, não substitui e recusa a pasta do repositório e ambiente temporário.
Em 28/12/2026 o mantenedor criou a chave real no Windows e
cadastrou os secrets com `--configure-github`.

A página `site/` foi conferida no Chromium com respostas simuladas da API: Windows, celular e versão
sem instaladores. O comando
`cargo xtask release minor --publish` foi executado contra um repositório local. 

### Primeira publicação oficial

A 0.2.1 saiu em 28/12/2026 pelo botão **Nova versão**
([publicação 52327416119](https://github.com/FreezaMotoqueiro/RustClipper/actions/runs/52327416119)).
Os 17 arquivos foram baixados pelos links permanentes. As somas batem, `cargo xtask verify` aceita a
assinatura com a chave de `release.pub`, e o AppImage baixado informa a versão 0.2.1.

A consulta de atualizações pelo programa no GitHub real e a atualização entre duas versões oficiais
ainda não foram testadas.

## Integração contínua

O resultado atual fica em
<https://github.com/FreezaMotoqueiro/RustClipper/actions/workflows/ci.yml>. Na
[execução 52223408649](https://github.com/FreezaMotoqueiro/RustClipper/actions/runs/52223408649), em
28/12/2026, as 11 tarefas passaram:

| Tarefa | O que faz |
|---|---|
| Conferências | formatação, scripts, workflows, licenças, chaves privadas no repositório, publicação simulada |
| Instalador e assinaturas opcionais | `scripts/test-signing.sh` |
| Linux (testes) | clippy, todos os testes, `e2e.sh`, `e2e-sources.sh` |
| Linux (pacotes) | gera `.deb`, `.rpm`, `.tar.gz` e AppImage; `e2e.sh` e `e2e-menu.sh` com o AppImage |
| Arch Linux | gera, instala, atualiza e remove o pacote |
| Windows (instalador e portátil) | gera os dois |
| Versões de teste, Instalar atualizar e remover (três) | pacotes no Ubuntu, Debian e Fedora |
| Windows (instalar, gravar e atualizar) | veja abaixo |

No Windows, em silêncio: instala, confere a lista de programas e o atalho, testa codificadores, grava a
tela, instala por cima mantendo as escolhas e desinstala deixando um arquivo do usuário e as
configurações. Pelas telas, com cliques: boas-vindas, opções, progresso e conclusão; abre de novo,
escolhe desinstalar e remove. As imagens das telas, em inglês, foram vistas uma a uma. As telas em
português, a pergunta durante uma gravação e escalas de tela maiores não foram vistas no Windows.

O vídeo do Windows foi conferido pelo próprio programa ao salvar (o arquivo é
reaberto e validado) e pelo tamanho, não por outro decodificador. Esse Windows não
tem placa de vídeo nem dispositivo de som, e a interface gráfica não foi aberta
nele.

O teste no Windows encontrou uma falha real: o SVT-AV1 novo recusava a
configuração usada e derrubava o processo de captura ao iniciar. A configuração
foi corrigida e os testes de codificador passaram para um processo separado.

Duas execuções no Ubuntu falharam em `replay_and_recording_share_one_encoder`: o MP4
saiu 0,25 s mais longo que o MKV de origem. A causa era o primeiro pacote de áudio com
tempo de decodificação zero, que o MP4 contava duas vezes. A investigação achou uma
falha maior: a conversão descartava cerca de 30% dos quadros de áudio (de 105 para 71 a
77), porque o MKV arredonda os tempos para milissegundos. As duas foram corrigidas, e
`late_or_missing_audio_keeps_the_duration` reproduz ambas.

## Medições

[docs/performance.md](docs/performance.md).

## Cenários da especificação ainda não executados

- Replay de 5 e 15 minutos em tempo real e dez salvamentos seguidos na interface.
- Monitores físicos, com resoluções diferentes, e desconexão durante gravação.
- 1440p60, 2160p60, 120 fps e HDR.
- Troca de dispositivo de áudio, microfone removido.
- Disco cheio ou removido.
- Suspensão, reinício do computador e sessões de 30 minutos ou mais.
- Biblioteca com milhares de vídeos.
- Jogos nativos, Proton e Wine; mudança de resolução em jogo.
- Permissão revogada no Wayland.
- Mais de uma GPU.
- Comparações com outros gravadores.
