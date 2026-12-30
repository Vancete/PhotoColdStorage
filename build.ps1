#requires -Version 5.1
# Compila en dist la aplicación, la consola y los avisos de terceros. En Mac: packaging/macos/build-app.sh.
[CmdletBinding()]
param([switch]$Offline, [switch]$Tests)
$ErrorActionPreference = 'Stop'
$old = [Environment]::GetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS', 'Process')
Push-Location $PSScriptRoot
try {
    if ([Environment]::OSVersion.Platform -ne 'Win32NT' -or [IntPtr]::Size -ne 8) { throw 'Ejecuta este script en Windows x64.' }
    # Rust incluye rutas en los mensajes de diagnóstico: que no lleven la de quien compila.
    $sep = [string][char]31
    $flags = @()
    if ($old) { $flags += $old.Split($sep) } elseif ($env:RUSTFLAGS) { $flags += -split $env:RUSTFLAGS }
    $flags += "--remap-path-prefix=$HOME=/local"
    if ($env:CARGO_HOME) { $flags += "--remap-path-prefix=$env:CARGO_HOME=/cargo" }
    $flags += "--remap-path-prefix=$PSScriptRoot=/astra"
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join $sep
    $env:PCS_REQUIRE_EXTENSION = '1'
    $net = @('--locked')
    if ($Offline) { $net += '--offline' }

    & "$PSScriptRoot/tools/explorador.ps1" -Tests:$Tests
    if ($Tests) {
        cargo test @net --workspace
        if ($LASTEXITCODE) { throw 'Han fallado las pruebas.' }
    }
    cargo build @net --release --workspace
    if ($LASTEXITCODE) { throw 'No se pudo compilar.' }
    [void](New-Item -ItemType Directory -Force dist)
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
    Copy-Item -LiteralPath "$target/release/PhotoColdStorage.exe", "$target/release/pcs-cli.exe" -Destination dist -Force
    python -X utf8 tools/notices.py dist/THIRD-PARTY.txt x86_64-pc-windows-msvc
    if ($LASTEXITCODE) { throw 'No se pudieron reunir los avisos de terceros.' }
    if ($Tests) {
        $env:PCS_LANG = 'es'
        foreach ($test in 'verify', 'password') {
            python -X utf8 "tests/$test.py" dist/pcs-cli.exe
            if ($LASTEXITCODE) { throw "Ha fallado $test.py." }
        }
    }
    Get-ChildItem dist -File | Select-Object Name, Length
} finally {
    [Environment]::SetEnvironmentVariable('CARGO_ENCODED_RUSTFLAGS', $old, 'Process')
    $env:PCS_REQUIRE_EXTENSION = $null
    Pop-Location
}
