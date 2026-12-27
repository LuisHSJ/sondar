#Requires -Version 7.4
# Põe em app\voz o motor que passa áudio para texto (transcribe.cpp, MIT). Só a parte que usa o processador.
# Adaptado do Entrelinhas (MIT, veja NOTICE).
$ErrorActionPreference = "Stop"
$PSNativeCommandUseErrorActionPreference = $true
$raiz = Split-Path -Parent $PSScriptRoot
$destino = Join-Path $raiz "app\voz"
$nome = "transcribe-native-0.6.0-windows-x86_64-cpu-vulkan.tar.gz"
$soma = "d30604227513b5b6545544940806379b5d4e2349efd47265d4db6611cdab453f"
$guardado = Join-Path $raiz "app\target\voz"
$pacote = Join-Path $guardado $nome
$marca = Join-Path $destino "pronto.txt"

if ((Test-Path $marca) -and (Get-Content $marca -Raw).Trim() -eq $soma) { return }

New-Item -ItemType Directory -Force $guardado | Out-Null
if (-not (Test-Path $pacote)) {
    Invoke-WebRequest "https://github.com/handy-computer/transcribe.cpp/releases/download/v0.6.0/$nome" -OutFile $pacote
}
if ((Get-FileHash $pacote -Algorithm SHA256).Hash -ne $soma) {
    Remove-Item $pacote
    throw "O pacote do transcribe.cpp veio diferente do esperado. Rode de novo."
}
& "$env:SystemRoot\System32\tar.exe" -xzf $pacote -C $guardado
$aberto = Join-Path $guardado "transcribe-native-windows-x86_64-cpu-vulkan"

# As bibliotecas do Visual C++ vão junto: nem todo Windows tem.
$vc = Get-ChildItem "$env:ProgramFiles\Microsoft Visual Studio", "${env:ProgramFiles(x86)}\Microsoft Visual Studio" -Recurse -Filter vcruntime140.dll -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match "\\x64\\Microsoft\.VC14\d\.CRT\\" -and $_.FullName -notmatch "\\onecore\\" } |
    Sort-Object FullName -Descending | Select-Object -First 1
if (-not $vc) { throw "Não achei as bibliotecas do Visual C++ (x64\Microsoft.VC14x.CRT) no Visual Studio." }

if (Test-Path $destino) { Remove-Item $destino -Recurse }
New-Item -ItemType Directory $destino | Out-Null
Copy-Item (Join-Path $aberto "transcribe.dll"), (Join-Path $aberto "ggml.dll"), (Join-Path $aberto "ggml-base.dll"), (Join-Path $aberto "ggml-cpu-*.dll") $destino
Copy-Item (Join-Path $aberto "licenses") $destino -Recurse
foreach ($dll in "vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll") { Copy-Item (Join-Path $vc.DirectoryName $dll) $destino }
Set-Content $marca $soma
