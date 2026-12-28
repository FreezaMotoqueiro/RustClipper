# Assinaturas

O RustClipper só instala uma atualização assinada pela chave do projeto. A assinatura cobre
`update-manifest.json`, que traz o tamanho e o SHA-256 de cada pacote. Não existe opção para
pular a verificação.

| Assinatura | Para quê | Obrigatória |
|---|---|---|
| minisign (Ed25519) | o atualizador confiar no arquivo | sim |
| Authenticode | o Windows mostrar o autor | não; exige certificado |
| GPG | o `pacman` conferir o pacote do Arch | não |

O formato é o do [minisign](https://jedisct1.github.io/minisign/), pelas bibliotecas `minisign`
e `minisign-verify`. Nada de criptografia foi escrito aqui.

- **Chave pública**: `crates/rustclipper-updater/keys/release.pub`, embutida no programa. Pode
  ter mais de uma, uma por linha.
- **Chave privada**: fica só com o mantenedor e nos secrets do GitHub.

Enquanto `release.pub` não tiver nenhuma chave, o atualizador recusa tudo e nenhuma versão é
publicada.

## CONFIGURAÇÃO INICIAL DO DESENVOLVEDOR

Uma vez só, **no seu computador**, com o repositório clonado e o Rust instalado. Os comandos são
iguais no Linux e no PowerShell.

### 1. Gerar a chave

```sh
cargo xtask signing setup
```

Ele pergunta onde guardar, pede uma senha, cria a chave, grava a parte pública em `release.pub` e
testa as duas. Se já houver uma chave, ele a aproveita e nunca a substitui. A pasta padrão é
`~/.local/share/rustclipper-signing/` no Linux e `%LOCALAPPDATA%\RustClipperSigning\` no Windows. O
comando recusa pastas do repositório, pastas sincronizadas e ambientes temporários na nuvem.

### 2. Fazer cópia de segurança

Copie o arquivo `rustclipper.key` e a senha para lugares diferentes, fora deste computador: por
exemplo, o arquivo em um pendrive e a senha em um gerenciador. O GitHub não mostra um secret de
volta. **Sem a chave, quem já instalou não recebe mais atualizações automáticas** e precisa
instalar a próxima versão à mão.

**Nunca** envie a chave privada ou a senha por mensagem, chat ou e-mail.

### 3. Cadastrar os secrets

Com o [GitHub CLI](https://cli.github.com) instalado e depois de `gh auth login`:

```sh
cargo xtask signing setup --configure-github
```

Se a chave não estiver na pasta padrão, acrescente `--key` e o caminho do arquivo.

Se aparecer *HTTP 403: Resource not accessible by personal access token*, o `gh` está usando um token
sem permissão. Entre pelo navegador e repita o comando. No PowerShell:

```powershell
Remove-Item Env:GH_TOKEN, Env:GITHUB_TOKEN -ErrorAction SilentlyContinue
gh auth login --web --hostname github.com --git-protocol https
gh auth setup-git
```

Ele mostra o que vai gravar, pede confirmação e cria o environment `release` se faltar. Regras de
proteção que já existam não são alteradas.

Pelo site, em **Settings > Environments**, crie `release` e, em *Environment secrets*:

| Nome | Conteúdo |
|---|---|
| `RUSTCLIPPER_UPDATE_SIGNING_KEY` | o conteúdo inteiro do arquivo `rustclipper.key` |
| `RUSTCLIPPER_UPDATE_SIGNING_PASSWORD` | a senha escolhida |

Use os do *environment*, e não os do repositório: assim nenhum pull request consegue lê-los.

### 4. Verificar e enviar a chave pública

```sh
cargo xtask signing status
git add crates/rustclipper-updater/keys/release.pub
git commit -m "Chave pública das atualizações"
git push
```

`signing status` mostra a chave pública e quais secrets existem, nunca os valores.

### 5. Proteger o environment `release`

Em **Settings > Environments > release > Deployment branches and tags**, escolha *Selected* e
aceite a branch `main` e as tags `v*` e `[0-9]*`. Isso impede que outra branch use a chave.

*Required reviewers* é opcional. Sem ele, o botão faz tudo sozinho. Com ele, cada lançamento pede
duas aprovações: uma antes de criar a tag e outra antes de assinar.

### 6. Habilitar a publicação

Em **Settings > Actions > General**, deixe *Workflow permissions* em *Read repository contents*.
Cada etapa pede só o que precisa. Se a `main` ou as tags tiverem regras de proteção, libere o
*GitHub Actions* nelas ou publique pelo terminal.

### 7. Authenticode, opcional

Veja [abaixo](#assinatura-do-windows-authenticode).

### 8. GPG, opcional

Veja [abaixo](#assinatura-gpg-do-pacote-do-arch).

### 9. Diagnóstico

```sh
cargo xtask release doctor
```

`[ERRO]` e `[PENDENTE]` impedem a publicação. `[AVISO]` é opcional ou só interessa a quem empacota
no próprio computador.

### 10. Publicar

**Actions > Nova versão > Run workflow**. Detalhes em [RELEASE.md](RELEASE.md).

### 11. Recuperar uma publicação interrompida

**Re-run failed jobs** na execução que falhou. Os outros casos estão em
[RELEASE.md](RELEASE.md#quando-algo-dá-errado).

### 12. Atualizar as assinaturas no futuro

A chave não vence. Para trocá-la, siga a próxima seção. Um certificado do Windows vence: ao
renovar, troque os dois secrets dele.

## Trocar a chave

1. Rode `cargo xtask keys generate --output OUTRO_ARQUIVO`. As duas chaves públicas ficam em
   `release.pub`.
2. Publique uma versão ainda assinada com a chave **antiga**. Quem atualizar passa a confiar nas
   duas.
3. Troque os secrets com `cargo xtask signing setup --key OUTRO_ARQUIVO --configure-github`. As
   versões seguintes são assinadas com a nova.
4. Depois de algumas versões, retire a linha da antiga. Quem ficou numa versão anterior ao passo 2
   terá de atualizar à mão.

## Se a chave vazar

1. Apague os secrets do environment `release` e desative o workflow **Publicação**.
2. Veja em Releases e no registro de atividades se algo foi publicado. O programa só baixa do
   repositório oficial, então quem tem a chave ainda precisa conseguir publicar nele. Troque a
   senha da conta e revise tokens e colaboradores.
3. Gere uma chave nova, **apague** a antiga de `release.pub` e publique uma versão.
4. Avise nas notas e no README que essa versão precisa ser instalada à mão. Não use a chave
   vazada para facilitar a passagem.

Não há revogação à distância: uma cópia instalada confia nas chaves com que foi compilada até ser
atualizada.

## Versões antigas

A 0.1.0 e a 0.2.0 não têm chave pública embutida. Elas não têm como confiar em uma chave baixada
depois, então a passagem para a 0.2.1 é manual, por cima da instalação, e mantém vídeos e
configurações. A 0.2.1 é a primeira que se atualiza sozinha.

## Chaves de teste

`keys generate --test` cria uma chave sem senha, marcada como teste. `sign` e `keys check` a
recusam, exceto com `--test-key`, que nenhuma publicação usa. Só executáveis compilados com o
recurso `test-server` aceitam uma chave de fora, e esses não podem ser empacotados.

## Assinatura do Windows (Authenticode)

Serve para o Windows mostrar o autor e o SmartScreen avisar menos. O projeto **não tem** certificado,
e os instaladores saem sem essa assinatura até haver um. Opções verificadas em 28/12/2026:

| Opção | Custo | Situação |
|---|---|---|
| [SignPath Foundation](https://signpath.org/terms) | gratuita para código aberto | exige versões já publicadas, autenticação em dois fatores, página com a política de assinatura e aprovação manual a cada versão. O autor mostrado é a SignPath Foundation. Pode ser pedida depois da 0.2.1 |
| Certificado OV em arquivo ou em serviço | pago | quem emite define se há um `.pfx` ou só assinatura remota |
| [Microsoft Artifact Signing](https://learn.microsoft.com/azure/trusted-signing/quickstart) | pago | pessoas físicas só dos EUA e do Canadá |
| Certificado autoassinado | nenhum | **não** é reconhecido pelo Windows; serve só para testes |

Com um arquivo `.pfx`, cadastre no environment `release`:

| Nome | Tipo | Conteúdo |
|---|---|---|
| `WINDOWS_CERTIFICATE_BASE64` | secret | o `.pfx` em base64 (`base64 -w0 arquivo.pfx`) |
| `WINDOWS_CERTIFICATE_PASSWORD` | secret | a senha do `.pfx` |
| `WINDOWS_SIGNING_MODE` | variable | `optional` ou `required` |

O workflow assina e confere `RustClipper.exe`, `RustClipperUpdater.exe`, o desinstalador e o
instalador, antes de calcular os resumos. Com um certificado cadastrado, qualquer falha impede a
publicação. `required` impede também publicar sem certificado. SignPath e outros serviços remotos
precisariam de uma etapa própria no `release.yml`, ainda não escrita.

## Assinatura GPG do pacote do Arch

Opcional. Cadastre `RUSTCLIPPER_GPG_KEY` (a saída de `gpg --armor --export-secret-keys ID`) e
`RUSTCLIPPER_GPG_PASSWORD` no environment `release`. A publicação passa a ter também o arquivo
`.pkg.tar.zst.sig`.

Quem quiser conferir baixa o pacote e a assinatura, obtém a sua chave pública por um caminho em que
confie e roda `gpg --verify`. O programa não importa chaves no `pacman` nem muda o `SigLevel`. Com o
`.sig` ao lado do pacote, `pacman -U` só aceita se a chave já for de confiança; sem ele, instala
normalmente.
