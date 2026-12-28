# Usa o instalador do Windows como uma pessoa: instala pelas telas, com as opções
# padrão, abre de novo e desinstala. Guarda uma imagem de cada tela.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Screens)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing, System.Windows.Forms
$ui = [System.Windows.Automation.AutomationElement]
Add-Type -Namespace Teste -Name Win32 -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr window);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, uint message, IntPtr w, IntPtr l);
'@
$New = { param($p, $v) New-Object System.Windows.Automation.PropertyCondition($p, $v) }
$dir = Join-Path $env:LOCALAPPDATA 'Programs\RustClipper'
$exe = Join-Path $dir 'RustClipper.exe'
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'RustClipper.lnk'
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'RustClipper.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
function Startup { (Get-ItemProperty $run -ErrorAction Ignore).RustClipper }
if (Test-Path $exe) { throw "$dir já tem uma instalação" }
New-Item -ItemType Directory -Force $Screens | Out-Null
$Screens = (Resolve-Path $Screens).Path
$script:count = 0

function WaitFor([string]$What, [scriptblock]$Test, [int]$Seconds = 60) {
    $end = (Get-Date).AddSeconds($Seconds)
    while ((Get-Date) -lt $end) {
        $r = & $Test
        if ($r) { return $r }
        Start-Sleep -Milliseconds 300
    }
    Shot 'erro'
    throw "não apareceu: $What"
}
function Shot([string]$Name) {
    $script:count++
    $b = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds
    $image = New-Object System.Drawing.Bitmap $b.Width, $b.Height
    $g = [System.Drawing.Graphics]::FromImage($image)
    $g.CopyFromScreen(0, 0, 0, 0, $image.Size)
    $image.Save((Join-Path $Screens ('{0:d2}-{1}.png' -f $script:count, $Name)))
    # TEMPORÁRIO
    $r = (Window).Current.BoundingRectangle
    if ($r.Width -gt 0) {
        $crop = $image.Clone((New-Object System.Drawing.Rectangle ([int]$r.X), ([int]$r.Y), ([int]$r.Width), ([int]$r.Height)), $image.PixelFormat)
        $m = New-Object IO.MemoryStream; $crop.Save($m, [System.Drawing.Imaging.ImageFormat]::Jpeg)
        Write-Host "IMG $Name $([Convert]::ToBase64String($m.ToArray()))"
    }
    $g.Dispose(); $image.Dispose()
}
# Janela de instalador aberta agora: o desinstalador é outro processo.
function Window {
    $ui::RootElement.FindAll('Children', (& $New ($ui::ClassNameProperty) '#32770')) |
        Where-Object { $_.Current.Name -match 'RustClipper' } | Select-Object -First 1
}
function Find([string]$Pattern) {
    $w = Window
    if (-not $w) { return }
    $w.FindAll('Descendants', [System.Windows.Automation.Condition]::TrueCondition) |
        Where-Object { ($_.Current.Name -replace '&') -match $Pattern -and $_.Current.ClassName -eq 'Button' -and $_.Current.IsEnabled } | Select-Object -First 1
}
function Click([string]$Pattern) {
    $e = WaitFor $Pattern { Find $Pattern }
    $handle = [IntPtr]$e.Current.NativeWindowHandle
    if ($handle -eq [IntPtr]::Zero) { throw "$Pattern não é um controle do Windows" }
    # BM_CLICK, o mesmo que clicar; só funciona com a janela ativa.
    $null = [Teste.Win32]::SetForegroundWindow([IntPtr](Window).Current.NativeWindowHandle)
    Start-Sleep -Milliseconds 300
    $null = [Teste.Win32]::PostMessage($handle, 0xF5, [IntPtr]::Zero, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 300
}

Write-Host '== instalar pelas telas'
$p = Start-Process (Resolve-Path $Setup) -PassThru
$null = WaitFor 'boas-vindas' { Find '^(Next|Próximo|Próxima)' }; Start-Sleep 1; Shot 'boas-vindas'
Click '^(Next|Próximo|Próxima)'
$null = WaitFor 'opções' { Find '(Desktop shortcut|Atalho na área)' }; Start-Sleep 1; Shot 'opcoes'
Click '^(Install|Instalar)$'
Start-Sleep 1; Shot 'progresso'
$null = WaitFor 'conclusão' { Find '^(Finish|Concluir|Terminar)' } 180; Start-Sleep 1; Shot 'conclusao'
Click '^(Open RustClipper|Abrir o RustClipper)'
Click '^(Finish|Concluir|Terminar)'
if (-not $p.WaitForExit(30000)) { throw 'o instalador não fechou' }
foreach ($f in $exe, $menu, $desktop) { if (-not (Test-Path $f)) { throw "faltou $f" } }
if ((Startup) -ne "`"$exe`" daemon --autostart") { throw "início com o Windows: $(Startup)" }

Write-Host '== abrir de novo oferece reparar e desinstalar'
$p = Start-Process (Resolve-Path $Setup) -PassThru
$null = WaitFor 'instalação existente' { Find '^(Repair|Reparar)' }; Start-Sleep 1; Shot 'existente'
Click '^(Uninstall RustClipper|Desinstalar o RustClipper)'
Click '^(Next|Próximo|Próxima)'
if (-not $p.WaitForExit(30000)) { throw 'o instalador não deu lugar ao desinstalador' }
$null = WaitFor 'desinstalador' { Find '^(Uninstall|Desinstalar)$' }; Start-Sleep 1; Shot 'desinstalar'
Click '^(Uninstall|Desinstalar)$'
$null = WaitFor 'fim' { -not (Test-Path $exe) }; Start-Sleep 2; Shot 'removido'
Click '^(Close|Fechar)$'
if ((Test-Path $menu) -or (Test-Path $desktop) -or (Startup)) { throw 'sobrou atalho ou início automático' }
Write-Host 'TUDO CERTO'
