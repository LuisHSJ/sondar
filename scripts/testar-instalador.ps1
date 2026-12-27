#Requires -Version 7.4
# Instala, abre, fecha e desinstala, como quem acabou de baixar. Só para um Windows sem o Sondar: não toca em uma instalação de verdade.
param([Parameter(Mandatory)][string]$Instalador, [Parameter(Mandatory)][string]$Saida)

$ErrorActionPreference = "Stop"
$pasta = "$env:LOCALAPPDATA\Programs\Sondar"
$dados = "$env:LOCALAPPDATA\MeuCRM"
$exe = "$pasta\meu-crm.exe"
if ((Test-Path $dados) -or (Test-Path $pasta) -or (Test-Path "$env:LOCALAPPDATA\Programs\Meu CRM")) { throw "o Sondar já esteve neste computador. Este teste é só para um Windows limpo" }

function Esperar([string]$oque, [scriptblock]$ate, [int]$segundos = 60) {
    $fim = (Get-Date).AddSeconds($segundos)
    while (-not (& $ate)) {
        if ((Get-Date) -gt $fim) { throw "não aconteceu em $segundos s: $oque" }
        Start-Sleep -Milliseconds 500
    }
    Write-Host "certo: $oque"
}
function Fotografar([string]$nome) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $tela = [Windows.Forms.Screen]::PrimaryScreen.Bounds
    $foto = [Drawing.Bitmap]::new($tela.Width, $tela.Height)
    [Drawing.Graphics]::FromImage($foto).CopyFromScreen($tela.Location, [Drawing.Point]::Empty, $tela.Size)
    $foto.Save("$Saida\$nome.png")
}

New-Item -ItemType Directory -Force $Saida | Out-Null
$Saida = (Resolve-Path $Saida).Path
$arquivo = Get-Item $Instalador
$publicado = (Get-Content "$arquivo.sha256" -Raw).Split(" ")[0]
if ((Get-FileHash $arquivo -Algorithm SHA256).Hash -ne $publicado) { throw "o SHA-256 não é o publicado" }
Write-Host "certo: o SHA-256 confere"

$p = Start-Process $arquivo "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=`"$Saida\instalar.log`"" -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "o instalador saiu com $($p.ExitCode)" }
$versao = $arquivo.Name -replace '^Sondar-(.+)-instalador\.exe$', '$1'
foreach ($f in $exe, "$pasta\LICENSE.txt", "$pasta\NOTICE.txt", "$([Environment]::GetFolderPath('Programs'))\Sondar.lnk") { if (-not (Test-Path $f)) { throw "faltou $f" } }
Write-Host "certo: instalado"

try {
    $app = Start-Process $exe -PassThru
    Esperar "a janela abriu" { $app.Refresh(); $app.HasExited -or $app.MainWindowTitle -eq "Sondar" }
    if ($app.HasExited) { throw "o app fechou sozinho com $($app.ExitCode)" }
    Start-Sleep 12
    Fotografar "aberto"
    if (-not (Test-Path "$dados\crm.db")) { throw "o banco não foi criado" }
    $registro = Get-Content "$dados\registros\app.log" -Raw
    if ($registro -notmatch "abrindo versao=`"$([regex]::Escape($versao))`"") { throw "o registro não mostra a versão $versao" }
    if ($registro -match " ERROR ") { throw "há erro no registro" }
    Write-Host "certo: banco e registro"
} finally {
    if (Test-Path "$dados\registros\app.log") { Copy-Item "$dados\registros\app.log" $Saida }
}

# Com o app aberto: o desinstalador é que precisa fechar.
$p = Start-Process "$pasta\unins000.exe" "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" -Wait -PassThru
if ($p.ExitCode -ne 0) { throw "o desinstalador saiu com $($p.ExitCode)" }
Esperar "o app fechou e saiu do computador" { $app.HasExited -and -not (Test-Path $exe) }
if (-not (Test-Path "$dados\crm.db")) { throw "a desinstalação apagou os dados da pessoa" }
Write-Host "certo: os dados ficaram"
