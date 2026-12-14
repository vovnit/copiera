#!/usr/bin/env pwsh
# Builds the Rust core for Windows and generates its C# bindings:
#
#   scripts/build-windows.ps1 [-Configuration Debug|Release] [-Platforms x64,arm64]
#
# Output (both git-ignored):
#   apps/windows/Copiera.Core/Generated/copiera_api.cs          C# API (uniffi-bindgen-cs)
#   apps/windows/Copiera.Core/runtimes/win-<arch>/native/*.dll  native library per architecture
#
# Needs Rust (MSVC toolchain) and uniffi-bindgen-cs pinned to the UniFFI version of the core:
#   cargo install --locked uniffi-bindgen-cs --git https://github.com/NordSecurity/uniffi-bindgen-cs --tag v0.12.1+v0.32.2
param(
    [ValidateSet('Debug', 'Release')] [string] $Configuration = 'Debug',
    [string[]] $Platforms = @('x64', 'arm64')
)
$ErrorActionPreference = 'Stop'
$root = Resolve-Path (Join-Path $PSScriptRoot '..')
$core = Join-Path $root 'apps/windows/Copiera.Core'
Push-Location $root
try {
    $targets = @{ x64 = 'x86_64-pc-windows-msvc'; arm64 = 'aarch64-pc-windows-msvc' }
    $cargoProfile = if ($Configuration -eq 'Release') { 'release' } else { 'dev' }
    $profileDir = if ($Configuration -eq 'Release') { 'release' } else { 'debug' }

    foreach ($platform in $Platforms) {
        $target = $targets[$platform]
        rustup target add $target | Out-Null
        cargo build -p copiera-api --profile $cargoProfile --target $target
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed for $target" }
        $dest = Join-Path $core "runtimes/win-$platform/native"
        New-Item -ItemType Directory -Force -Path $dest | Out-Null
        Copy-Item "target/$target/$profileDir/copiera_api.dll" $dest -Force
    }

    # Bindings come from the library's metadata, so they always match the compiled Rust API.
    $first = $targets[$Platforms[0]]
    $generated = Join-Path $core 'Generated'
    Remove-Item -Recurse -Force $generated -ErrorAction SilentlyContinue
    uniffi-bindgen-cs --library "target/$first/$profileDir/copiera_api.dll" --out-dir $generated --no-format
    if ($LASTEXITCODE -ne 0) { throw 'uniffi-bindgen-cs failed' }
    Write-Host "Rust core ready in $core"
}
finally {
    Pop-Location
}
