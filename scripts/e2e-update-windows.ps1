# Atualização real no Windows, da versão 1.0.0-test.1 para a test.2, com um
# servidor local no lugar do GitHub e uma chave de teste.
# -Versions é a saída de scripts/test-versions.sh com o formato windows.
param(
    [Parameter(Mandatory)][string]$Versions,
    [Parameter(Mandatory)][ValidateSet('installer', 'portable')][string]$Format
)
$ErrorActionPreference = 'Stop'
$Versions = Resolve-Path $Versions
$work = Join-Path $env:TEMP "rustclipper atualização $Format"
if (Test-Path $work) { throw "$work já existe" }
$web = Join-Path $work 'web'; New-Item -ItemType Directory $web | Out-Null
# Acentos e espaços no caminho fazem parte do teste.
$dir = Join-Path $work 'Programa'
$exe = Join-Path $dir 'RustClipper.exe'
$port = 8791
$env:RUSTCLIPPER_HOME = Join-Path $work 'dados'
$env:RUSTCLIPPER_TEST_UPDATE_SERVER = "http://127.0.0.1:$port"
$env:RUSTCLIPPER_TEST_UPDATE_KEY = Get-Content (Join-Path $Versions 'teste.pub') -Raw
$pattern = if ($Format -eq 'installer') { '*-setup.exe' } else { '*-portable.zip' }

function Rc([string[]]$Arguments, [switch]$Try) {
    $out = New-TemporaryFile; $err = New-TemporaryFile
    $p = Start-Process $exe $Arguments -PassThru -NoNewWindow -RedirectStandardOutput $out -RedirectStandardError $err
    $null = $p.Handle
    if (-not $p.WaitForExit(60000)) { $p.Kill(); throw "tempo esgotado: $Arguments" }
    if ($p.ExitCode -ne 0) {
        if ($Try) { return $null }
        throw "$Arguments terminou com $($p.ExitCode): $(Get-Content $err -Raw)"
    }
    # Um arquivo vazio vira $null; aqui $null quer dizer que o comando falhou.
    "$(Get-Content $out -Raw)"
}
function Status {
    if (-not (Test-Path $exe)) { return $null }
    $t = try { Rc @('status', '--json') -Try } catch { $null }
    if ($t) { $t | ConvertFrom-Json }
}
function WaitFor([string]$What, [scriptblock]$Test, [int]$Seconds = 60) {
    $end = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $end) {
        $s = Status
        if ($s -and (& $Test $s)) { return $s }
        Start-Sleep -Milliseconds 400
    }
    Write-Host ((Status).updates | ConvertTo-Json -Depth 5)
    throw "não aconteceu: $What"
}
function Publish([string]$Version) {
    Copy-Item -Recurse (Join-Path $Versions "v$Version") (Join-Path $web "v$Version")
    (Get-Item (Join-Path $web "v$Version")).LastWriteTime = Get-Date
}
function Package([string]$Folder) { (Get-ChildItem $Folder -Filter $pattern | Select-Object -First 1).FullName }

Write-Host '== instalar a versão 1'
Publish '1.0.0-test.1'
$first = Package (Join-Path $web 'v1.0.0-test.1')
if ($Format -eq 'installer') {
    Start-Process $first "/S /D=$dir" -Wait
} else {
    Expand-Archive $first (Join-Path $work 'zip')
    Move-Item (Join-Path $work 'zip/RustClipper') $dir
}
Set-Content (Join-Path $dir 'arquivo do usuário.txt') 'meu'
New-Item -ItemType Directory -Force (Join-Path $env:RUSTCLIPPER_HOME 'config') | Out-Null
@'
schema = 1
first_run_done = true
detect_games = false
[video]
fps = 30
[replay]
seconds = 42
[startup]
with_system = false
replay_on_start = false
[updates]
enabled = false
channel = "beta"
'@ | Set-Content -Encoding utf8NoBOM (Join-Path $env:RUSTCLIPPER_HOME 'config/settings.toml')
$videos = Join-Path $env:RUSTCLIPPER_HOME 'videos'
New-Item -ItemType Directory -Force $videos | Out-Null
Set-Content (Join-Path $videos 'antigo.mp4') 'vídeo do usuário'

$server = Start-Process python @("`"$PSScriptRoot/update-server.py`"", "`"$web`"", $port, 'FreezaMotoqueiro/RustClipper') `
    -PassThru -NoNewWindow -RedirectStandardError (Join-Path $work 'web.log')
$ok = $false
try {
    if (-not ((Rc '--version') -match '1\.0\.0-test\.1')) { throw 'versão instalada' }
    $null = Start-Process $exe 'daemon' -PassThru
    $s = WaitFor 'início' { param($s) $s.encoders_ready } 90
    if ($s.updates.kind -ne $Format) { throw "instalação reconhecida como $($s.updates.kind)" }
    $recorded = $null -ne (Rc @('recording', 'start') -Try)
    if ($recorded) { Start-Sleep 4; $null = Rc @('recording', 'stop'); Start-Sleep 2 }
    else { Write-Warning 'este computador não grava a tela; segue só com arquivos' }
    $before = Get-ChildItem -Recurse -File $env:RUSTCLIPPER_HOME -Filter *.mp4 | Get-FileHash

    Write-Host '== pacote adulterado é recusado'
    Publish '1.0.0-test.2'
    $new = Package (Join-Path $web 'v1.0.0-test.2')
    Copy-Item $new (Join-Path $work 'original')
    $f = [IO.File]::OpenWrite($new); $null = $f.Seek(500000, 'Begin'); $f.WriteByte(120); $f.WriteByte(121); $f.Close()
    $null = Rc @('update', 'check'); $null = WaitFor 'oferta' { param($s) $s.updates.phase -eq 'UpdateAvailable' }
    $null = Rc @('update', 'download'); $s = WaitFor 'recusa' { param($s) $s.updates.phase -eq 'Failed' }
    Write-Host $s.updates.message
    Copy-Item -Force (Join-Path $work 'original') $new

    Write-Host '== atualizar'
    $null = Rc @('update', 'check'); $null = WaitFor 'oferta' { param($s) $s.updates.phase -eq 'UpdateAvailable' }
    $null = Rc @('update', 'download'); $null = WaitFor 'pronta' { param($s) $s.updates.phase -eq 'ReadyToInstall' }
    # Quem abre o programa bem na hora da troca não pode impedi-la.
    $opener = Start-Job -ArgumentList $exe {
        param($exe)
        while ($true) { try { & $exe --version | Out-Null } catch {}; Start-Sleep -Milliseconds 20 }
    }
    $null = Rc @('update', 'install')
    $null = WaitFor 'versão nova' { param($s) $s.version -eq '1.0.0-test.2' -and $s.updates.phase -eq 'Completed' } 240
    Stop-Job $opener
    if (-not ((Rc '--version') -match '1\.0\.0-test\.2')) { throw 'versão depois da atualização' }
    if ((Get-Item $exe).VersionInfo.ProductVersion -notmatch '^1\.0\.0') { throw 'propriedades do executável' }
    if (-not (Select-String -Quiet 'seconds = 42' (Join-Path $env:RUSTCLIPPER_HOME 'config/settings.toml'))) { throw 'configurações perdidas' }
    if ((Get-Content (Join-Path $dir 'arquivo do usuário.txt')) -ne 'meu') { throw 'arquivo do usuário perdido' }
    foreach ($h in $before) { if ((Get-FileHash $h.Path).Hash -ne $h.Hash) { throw "vídeo alterado: $($h.Path)" } }
    if (Test-Path (Join-Path $dir '.rustclipper-update')) { throw 'sobrou a pasta temporária' }
    if ($Format -eq 'installer') {
        $r = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustClipper'
        if ($r.DisplayVersion -ne '1.0.0-test.2') { throw "lista de programas: $($r.DisplayVersion)" }
    }
    if ($recorded) { $null = Rc @('recording', 'start'); Start-Sleep 3; $null = Rc @('recording', 'stop') }

    if (Select-String -Quiet 'notificação não exibida' (Join-Path $env:RUSTCLIPPER_HOME 'state/logs/captura.log')) {
        throw 'uma notificação falhou'
    }

    Write-Host '== a mesma versão não é oferecida de novo'
    $null = Rc @('update', 'check'); $null = WaitFor 'atualizado' { param($s) $s.updates.phase -eq 'UpToDate' }
    $ok = $true
} finally {
    if ($opener) { Remove-Job -Force $opener }
    if (Test-Path $exe) { try { $null = Rc 'quit' -Try } catch { Write-Warning $_ } }
    if (-not $server.HasExited) { $server.Kill() }
    if (-not $ok) {
        Get-ChildItem (Join-Path $env:RUSTCLIPPER_HOME 'state/logs') -Filter *.log -ErrorAction Ignore |
            ForEach-Object { Write-Host "== $($_.Name)"; Get-Content $_ -Tail 40 }
        Get-Content (Join-Path $work 'web.log') -Tail 20
    }
}
Start-Sleep 3
if ($Format -eq 'installer') {
    Start-Process (Join-Path $dir 'Uninstall.exe') '/S' -Wait
    for ($i = 0; $i -lt 40 -and (Test-Path $exe); $i++) { Start-Sleep -Milliseconds 500 }
    if (Test-Path $exe) { throw 'o desinstalador deixou o executável' }
    if (-not (Test-Path (Join-Path $videos 'antigo.mp4'))) { throw 'a desinstalação apagou vídeos' }
}
Write-Host "TUDO CERTO ($Format)"
