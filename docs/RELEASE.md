# Publicar uma versão

**Actions > Nova versão > Run workflow.** O GitHub muda o número, cria a tag, testa, compila,
assina, confere e publica, com todos os instaladores.

No terminal, o equivalente é:

```sh
cargo xtask release patch --publish
```

## Antes da primeira publicação

Uma vez só: [CONFIGURAÇÃO INICIAL DO DESENVOLVEDOR](SIGNING.md#configuração-inicial-do-desenvolvedor).
Para saber o que falta, `cargo xtask release doctor`.

Recomendado em **Settings > Rules > Rulesets**: proteja as tags `v*` contra alteração e exclusão e a
`main` contra force push. *Release immutability*, em **Settings > General**, é compatível com o
botão, porque ele só publica depois de enviar tudo.

## Números de versão

A versão vem de um lugar só: `version` em `[workspace.package]` no `Cargo.toml`.
O comando atualiza as cópias que outros formatos exigem, e o CI recusa
diferenças (`cargo xtask check-versions`).

| Mudança | Comando | De 1.2.3 para |
|---|---|---|
| correção | `cargo xtask release patch` | 1.2.4 |
| novidade compatível | `cargo xtask release minor` | 1.3.0 |
| mudança que quebra algo | `cargo xtask release major` | 2.0.0 |
| versão de testes | `cargo xtask release beta` | 1.3.0-beta.1 |
| candidata a final | `cargo xtask release rc` | 1.3.0-rc.1 |
| número escolhido | `cargo xtask release --version 1.5.0` | 1.5.0 |

`beta` e `rc` saem como *pre-release* e só são oferecidas a quem escolheu o canal Beta. Repetir o
comando aumenta o último número, e `patch` ou `minor` chega à final. A final reúne sozinha as
mudanças das versões de teste desde a última final, mesmo com "Não lançado" vazio.

Não transforme uma versão de teste em final editando a página dela: a troca da tag quebra os links e
os arquivos continuam sendo os da versão de teste. Rode **Nova versão** de novo.

A tag oficial tem `v`, como `v0.2.1`. As tags `0.1.0` e `0.2.0`, criadas à mão, contam como as
versões 0.1.0 e 0.2.0 e podem continuar ali. Publicar a mesma versão com e sem `v` é recusado,
assim como um número menor que o maior já publicado. A exceção, para corrigir uma linha antiga de
propósito, é `--version 1.2.5 --old-line`.

## Publicar pelo site

1. Descreva as mudanças em `## Não lançado`, no `CHANGELOG.md` da `main`. O arquivo pode ser editado
   no próprio site.
2. Abra
   [Actions > Nova versão](https://github.com/FreezaMotoqueiro/RustClipper/actions/workflows/new-version.yml)
   **> Run workflow**, escolha o tipo e confirme.

Se faltar a chave ou o CHANGELOG estiver vazio, ele para antes de criar o commit e a tag.

### E o botão "Draft a new release"?

Evite. Ele publica a página na hora, antes de existir qualquer instalador, e a tag criada ali não
muda o número da versão no código. Foi o que aconteceu com a 0.1.0 e a 0.2.0. O workflow
**Publicação** trata o caso assim:

| Situação da página | O que acontece |
|---|---|
| Tag igual à versão do código, sem arquivos | os instaladores são compilados e anexados. A página fica pública e incompleta enquanto isso |
| Todos os arquivos presentes e válidos | termina sem compilar |
| Tag diferente da versão do código | para, sem mudar a página. Use o botão **Nova versão** |
| Imutável e incompleta, ou com arquivos anexados à mão | para, sem mudar a página. Use o botão **Nova versão** |

Um arquivo que já está público nunca é trocado.

## Publicar pelo terminal

1. Descreva as mudanças em `## Não lançado`, no `CHANGELOG.md`. Esse texto vira as
   notas da versão. Escreva só o que mudou de fato.
2. Com tudo na `main` e o CI verde, veja o que aconteceria:

   ```sh
   cargo xtask release minor --dry-run
   ```
3. Publique:

   ```sh
   cargo xtask release minor --publish
   ```

   O comando confere o repositório, muda a versão, roda formatação, clippy e
   testes, mostra as mudanças e pergunta antes de criar o commit e a tag. Commit e
   tag são enviados juntos. Se algo falhar ou você responder não, os arquivos
   voltam ao que eram.

   Sem `--publish`, ele cria o commit e a tag só no seu computador e mostra os
   comandos para enviar ou desfazer.
4. Acompanhe em
   [Actions > Publicação](https://github.com/FreezaMotoqueiro/RustClipper/actions/workflows/release.yml).

## O que o GitHub faz

1. Confere a tag: formato, igual ao `Cargo.toml`, commit da `main`, seção no histórico, número maior
   que os anteriores e chave pública no código.
2. Vê o que já existe daquela versão. Se está tudo publicado, termina aqui.
3. Roda o [mesmo CI](../.github/workflows/ci.yml) dos pull requests, sem cache: testes, pacotes,
   instalação e atualização de teste em cada sistema.
4. No único job com acesso às chaves: confere a chave, assina os executáveis do Windows e o pacote
   do Arch se houver certificado e chave GPG, calcula os resumos, gera `update-manifest.json` e
   `SHA256SUMS` e assina os dois.
5. Cria um rascunho, envia os arquivos, **baixa tudo de novo** e confere nomes, tamanhos, resumos e
   assinaturas.
6. Só então publica, e confere os links permanentes de download.

A mesma versão nunca é publicada por duas execuções ao mesmo tempo: a segunda espera e encontra o
trabalho pronto.

Um commit comum nunca publica nada.

## Conferir uma versão publicada

Uma versão final tem 17 arquivos: sete pacotes, seis cópias com nome fixo,
`update-manifest.json`, `SHA256SUMS` e as duas assinaturas. Uma beta ou rc tem 11, sem as
cópias. `cargo xtask assets` lista os nomes, e o pacote do Arch pode ter mais uma assinatura GPG. Para conferir à mão, no código da mesma versão, com os
arquivos em `baixados`:

```sh
git checkout v1.3.0
cargo xtask verify --dir baixados
```

Conferir um arquivo sem o código, no Bash:

```sh
sha256sum -c --ignore-missing SHA256SUMS
```

No PowerShell:

```powershell
$f = 'RustClipper-1.3.0-windows-x86_64-setup.exe'
(Get-FileHash $f).Hash.ToLower() -eq ((Select-String $f SHA256SUMS).Line -split ' ')[0]
```

## Links permanentes

Estes endereços sempre baixam a versão final mais recente:

```
https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/RustClipper-Setup.exe
https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/RustClipper-Windows-Portable.zip
https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/RustClipper-x86_64.AppImage
https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/rustclipper-x86_64.pkg.tar.zst
https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/rustclipper_amd64.deb
https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/rustclipper-x86_64.rpm
```

São cópias idênticas dos pacotes com número. O atualizador não as usa. Os botões do README apontam
para elas a partir da 0.2.1, que é a primeira a tê-las; `set-version` cuida disso.

## Página de download

`site/` é uma página simples que sugere o arquivo certo. Para ligá-la, em **Settings > Pages**,
escolha *GitHub Actions* como origem e rode **Actions > Página de download**. Ela fica em
<https://freezamotoqueiro.github.io/RustClipper/>. Enquanto o Pages estiver desligado, o workflow
termina sem fazer nada.

## Quando algo dá errado

| Situação | O que fazer |
|---|---|
| **Nova versão** falhou | Nada foi criado. Leia o motivo, corrija e rode de novo |
| **Nova versão** criou a tag, mas **Publicação** não começou | Rode **Publicação** à mão com a tag |
| Falhou antes do rascunho | Em Actions, **Re-run failed jobs**. Se a falha está no código, veja abaixo |
| Falhou com o rascunho incompleto | **Re-run failed jobs**, ou rode **Publicação** à mão com a tag. O rascunho do mesmo commit é reaproveitado |
| "o rascunho é de outro commit" | Apague o rascunho em Releases e rode de novo |
| Falha no código, versão não publicada | Corrija e publique o número seguinte. Não mova a tag |
| Versão publicada com defeito | Veja abaixo. Nunca troque os arquivos |
| "já está público com outro conteúdo" ou "imutável" | Publique o número seguinte. A página fica como está |
| Chave comprometida | [SIGNING.md](SIGNING.md) |

**Versão publicada com defeito.** Publique logo uma correção com `release patch`.
Enquanto ela não sai, edite a versão no GitHub e marque *Set as a pre-release*:
quem está no canal Estável deixa de recebê-la. Quem já instalou não volta sozinho,
porque o atualizador nunca instala uma versão menor. Oriente com
[RECOVERY.md](RECOVERY.md).

## Testar a atualização antes de publicar

`scripts/test-versions.sh` compila duas versões de teste, assinadas com uma chave
descartável, e `scripts/e2e-update.sh` atualiza de uma para a outra com um
servidor local:

```sh
scripts/test-versions.sh /tmp/versoes appimage
scripts/e2e-update.sh /tmp/versoes appimage
```

O CI faz isso para AppImage, Arch, Debian, Ubuntu, Fedora e, com
`scripts/e2e-update-windows.ps1`, para o instalador e o portátil do Windows. Os
executáveis publicados não aceitam o servidor nem a chave de teste, e os scripts
de empacotamento recusam um que aceite.
