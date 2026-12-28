# Atualizador

Código em `crates/rustclipper-updater`, com um pequeno executável auxiliar em
`crates/rustclipper-update-helper`.

## Fluxo

```
consulta ─► manifesto + assinatura ─► download ─► conferência ─► espera ─► troca ─► teste ─► concluída
                                                                             └─ falha ─► versão anterior
```

1. O processo de captura consulta a API do GitHub ao iniciar, com um pequeno atraso
   ao acaso, e no intervalo escolhido. Usa ETag e não envia nenhum identificador.
2. Baixa `update-manifest.json` e a assinatura e confere a assinatura **sobre os
   bytes recebidos**, antes de ler qualquer campo.
3. Só oferece uma versão maior que a instalada, do canal escolhido, com pacote para
   este sistema e este tipo de instalação.
4. O download continua de onde parou. Depois são conferidos tamanho, SHA-256 e tipo
   do arquivo.
5. A instalação espera gravação, salvamento de replay e exportação terminarem. O
   replay ligado volta ligado na versão nova.
6. O processo auxiliar, copiado para fora da instalação, espera o programa fechar,
   confere tudo outra vez, guarda uma cópia e troca os arquivos.
7. A versão nova precisa abrir as configurações e a biblioteca e responder. Se não
   conseguir, a anterior é restaurada.

Os estados ficam em `phase.rs`. As passagens permitidas entre eles são testadas:
não há caminho até a instalação que não passe pela conferência.

## Manifesto

```json
{
  "schema_version": 1,
  "application": "RustClipper",
  "version": "1.3.0",
  "tag": "v1.3.0",
  "channel": "stable",
  "published_at": "2027-01-10T12:00:00Z",
  "repository": "FreezaMotoqueiro/RustClipper",
  "minimum_updater_version": "0.2.1",
  "artifacts": [{
    "platform": "linux",
    "architecture": "x86_64",
    "installation_type": "appimage",
    "filename": "RustClipper-1.3.0-linux-x86_64.AppImage",
    "url": "https://github.com/FreezaMotoqueiro/RustClipper/releases/download/v1.3.0/…",
    "sha256": "…",
    "size_bytes": 32209400
  }]
}
```

É gerado por `cargo xtask manifest` a partir dos arquivos reais. O endereço precisa
ser exatamente o do arquivo naquela versão do repositório oficial. As notas vêm do
GitHub, não são assinadas e aparecem como texto formatado, sem HTML nem imagens.

`minimum_updater_version` impede que uma versão antiga tente aplicar um formato que
não entende; ela mostra o endereço para baixar à mão.

## Tipos de instalação

Cada pacote leva um `distribution.json`. Nos pacotes do sistema, o gerenciador
também precisa confirmar que o executável é dele.

| Tipo | Como atualiza | Se a versão nova falhar |
|---|---|---|
| Instalador do Windows | roda o instalador novo em silêncio, na mesma pasta | restaura a cópia da pasta |
| Portátil do Windows | troca só os itens listados em `distribution.json` | devolve os arquivos antigos |
| AppImage | troca o arquivo de uma vez | devolve o arquivo antigo |
| Arch, Debian/Ubuntu, Fedora | `pacman -U`, `apt-get install` ou `dnf install` do arquivo conferido, com a senha pedida pelo sistema | mostra o comando para voltar |
| AUR, Flatpak, sistema imutável | só avisa; quem atualiza é o gerenciador | |
| `.tar.gz` ou compilado | só avisa e abre a página | |

**Linux com pacote.** O `pkexec` executa o auxiliar instalado em
`/usr/lib/rustclipper`, que copia os arquivos para uma pasta do root e refaz todas
as verificações nessa cópia. Um programa do usuário não consegue trocar o pacote
entre a conferência e a instalação. O atualizador nunca roda `pacman -Sy`.

## Regras de segurança

- Só HTTPS, só `api.github.com`, `github.com` e os servidores de arquivos do GitHub,
  inclusive nos redirecionamentos.
- Sem chave pública embutida, tudo é recusado.
- Nunca instala versão menor ou igual.
- Pacote portátil: recusa caminhos para fora da pasta, links e conteúdo grande demais.
- Falha em qualquer conferência interrompe. Não existe "instalar mesmo assim".

## Canais

- **Estável**: só versões finais.
- **Beta**: também `-beta.N` e `-rc.N`. Quem volta para o Estável continua na versão
  que tem até sair uma final mais nova.

Não há compilações diárias. Elas não teriam assinatura de produção, e o canal Beta
já serve para testar antes. Os artefatos de cada execução do CI ficam em Actions.

## Arquivos

Em `state/update/`, dentro da pasta de dados:

| Arquivo | Conteúdo |
|---|---|
| `state.json` | última consulta, versão ignorada, adiamento |
| `download/` | pacote, manifesto e assinatura em uso; apagado ao concluir |
| `transaction.json` | etapa da instalação, para entender uma queda no meio |
| `backup/<id>/` | configurações e biblioteca antes da última atualização |

O auxiliar registra o que faz em `state/logs/atualizacao.log`.

## Linha de comando

```
rustclipper update status | check | download | install | install-on-exit | cancel | skip | later
```

## Limitações

- A transferência é do pacote inteiro, sem diferenças entre versões.
- Se a máquina desligar durante a troca dos arquivos, a restauração pode precisar
  ser manual: [RECOVERY.md](RECOVERY.md).
- Em pacotes do sistema a volta à versão anterior não é automática.
- O instalador do Windows não tem Authenticode, e o SmartScreen pode avisar na
  primeira instalação.
- A 0.2.1 é a primeira versão que se atualiza. As anteriores não têm chave pública
  embutida e precisam de uma instalação manual ([SIGNING.md](SIGNING.md)).
- Só x86_64.
