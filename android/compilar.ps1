# Compila o nucleo em Rust para Android e gera o APK.
#   .\compilar.ps1            -> APK de teste (emulador + PC simulado)
#   .\compilar.ps1 -Release   -> APK assinado (precisa de SILLI_ANDROID_ASSINATURA)
# Arquivo so com ASCII: o PowerShell 5.1 le .ps1 sem BOM como ANSI.
param([switch]$Release)
$ErrorActionPreference = 'Stop'
(Get-Process -Id $PID).PriorityClass = 'BelowNormal'
$raiz = Split-Path -Parent $PSScriptRoot
$ndk = Join-Path $env:ANDROID_HOME 'ndk\27.1.12297006\toolchains\llvm\prebuilt\windows-x86_64\bin'
if (-not (Test-Path $ndk)) { throw "NDK 27.1.12297006 nao encontrado em $ndk" }
if ($Release -and -not ($env:SILLI_ANDROID_ASSINATURA -and (Test-Path -LiteralPath $env:SILLI_ANDROID_ASSINATURA))) {
    throw 'Defina SILLI_ANDROID_ASSINATURA com o caminho do arquivo .properties da chave.'
}
if (-not $env:CARGO_BUILD_JOBS) { $env:CARGO_BUILD_JOBS = '4' }

$alvos = @(
    @{ rust = 'aarch64-linux-android'; clang = 'aarch64-linux-android26-clang.cmd'; abi = 'arm64-v8a' },
    @{ rust = 'armv7-linux-androideabi'; clang = 'armv7a-linux-androideabi26-clang.cmd'; abi = 'armeabi-v7a' },
    @{ rust = 'x86_64-linux-android'; clang = 'x86_64-linux-android26-clang.cmd'; abi = 'x86_64' }
)
foreach ($a in $alvos) {
    $nome = $a.rust.ToUpper().Replace('-', '_')
    Set-Item "env:CARGO_TARGET_${nome}_LINKER" (Join-Path $ndk $a.clang)
    # Paginas de 16 KB (Android 15+) e sem simbolos, para o APK ficar pequeno.
    Set-Item "env:CARGO_TARGET_${nome}_RUSTFLAGS" '-C link-arg=-Wl,-z,max-page-size=16384 -C strip=symbols'
    Push-Location $raiz
    try { cmd /c "cargo build --locked --release -p silli-movel --lib --target $($a.rust) 2>&1" | Select-Object -Last 12 }
    finally { Pop-Location }
    if ($LASTEXITCODE -ne 0) { throw "Rust falhou em $($a.rust)" }
    $destino = Join-Path $PSScriptRoot "app\src\main\jniLibs\$($a.abi)"
    New-Item -ItemType Directory -Force $destino | Out-Null
    Copy-Item -LiteralPath (Join-Path $raiz "target\$($a.rust)\release\libsilli_movel.so") -Destination $destino -Force
}

$tarefa = if ($Release) { 'assembleRelease' } else { 'assembleDebug' }
Push-Location $PSScriptRoot
try { cmd /c ".\gradlew.bat --console=plain -q $tarefa 2>&1" | Select-Object -Last 40 }
finally { Pop-Location }
if ($LASTEXITCODE -ne 0) { throw 'Gradle falhou' }
Get-ChildItem (Join-Path $PSScriptRoot 'app\build\outputs\apk') -Recurse -Filter *.apk |
    Select-Object LastWriteTime, Length, FullName | Format-List
