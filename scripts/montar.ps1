#Requires -Version 7.4
# Monta o app e o instalador em instalador\saida. Use -PularTestes só para repetir uma montagem já testada.
param([switch]$PularTestes)

$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
$raiz = Split-Path -Parent $PSScriptRoot
$app = Join-Path $raiz "app"
$interface = Join-Path $raiz "interface"

$iscc = @(
    "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe",
    "$env:ProgramFiles\Inno Setup 6\ISCC.exe",
    "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
) | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 não encontrado. Instale com: winget install --id JRSoftware.InnoSetup --exact" }

Push-Location $interface
try {
    npm ci
    if (-not $PularTestes) { npm run lint; npm test }
    npm run build
} finally { Pop-Location }

Push-Location $app
try {
    if (-not $PularTestes) { cargo test --locked }
    cargo build --release --locked
} finally { Pop-Location }

& (Join-Path $PSScriptRoot "voz.ps1")
node (Join-Path $PSScriptRoot "licencas.mjs") (Join-Path $app "target\licencas")

$versao = (Get-Content (Join-Path $app "Cargo.toml") | Select-String '^version = "(.+)"').Matches[0].Groups[1].Value
& $iscc /Qp "/DAppVersion=$versao" (Join-Path $raiz "instalador\meu-crm.iss")
$pronto = Get-Item (Join-Path $raiz "instalador\saida\Sondar-$versao-instalador.exe")
# Para publicar junto: quem baixa confere se o arquivo é este.
"$((Get-FileHash $pronto -Algorithm SHA256).Hash.ToLower())  $($pronto.Name)`n" | Set-Content "$pronto.sha256" -NoNewline
$pronto
