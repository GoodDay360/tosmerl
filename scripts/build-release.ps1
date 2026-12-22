#!/usr/bin/env pwsh
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$frontendDir = Join-Path $repoRoot 'frontend'
$backendDir = Join-Path $repoRoot 'backend'

$cargoCommand = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $cargoCommand) { throw 'cargo was not found on PATH. Install the Rust stable toolchain.' }
$npmCommand = Get-Command npm.cmd -ErrorAction SilentlyContinue
if (-not $npmCommand) { $npmCommand = Get-Command npm -ErrorAction SilentlyContinue }
if (-not $npmCommand) { throw 'npm was not found on PATH. Install Node.js 22.12 or newer (22 LTS or 24 LTS).' }
$cargoPath = $cargoCommand.Source
$npmPath = $npmCommand.Source

if (-not (Test-Path -LiteralPath (Join-Path $frontendDir '.env') -PathType Leaf)) {
    throw 'Missing frontend/.env. Run scripts/setup-env.ps1 first.'
}

Push-Location $frontendDir
try {
    & $npmPath ci
    if ($LASTEXITCODE -ne 0) { throw 'npm ci failed' }
    & $npmPath run build
    if ($LASTEXITCODE -ne 0) { throw 'npm run build failed' }
    & $npmPath run verify:dist
    if ($LASTEXITCODE -ne 0) { throw 'npm run verify:dist failed' }
}
finally {
    Pop-Location
}

$previousSqlxOffline = [Environment]::GetEnvironmentVariable('SQLX_OFFLINE', 'Process')
$env:SQLX_OFFLINE = 'true'
Push-Location $backendDir
try {
    & $cargoPath build --release --locked
    if ($LASTEXITCODE -ne 0) { throw 'cargo build --release failed' }
}
finally {
    Pop-Location
    if ($null -eq $previousSqlxOffline) {
        Remove-Item Env:SQLX_OFFLINE -ErrorAction SilentlyContinue
    }
    else {
        $env:SQLX_OFFLINE = $previousSqlxOffline
    }
}

$backendBinary = Join-Path $backendDir 'target\release\tosmerl-server.exe'
$frontendIndex = Join-Path $frontendDir 'dist\index.html'
if (-not (Test-Path -LiteralPath $backendBinary -PathType Leaf)) {
    throw "Build finished but $backendBinary is missing"
}
if (-not (Test-Path -LiteralPath $frontendIndex -PathType Leaf)) {
    throw "Build finished but $frontendIndex is missing"
}

$versionOutput = & $backendBinary --version
if ($LASTEXITCODE -ne 0 -or [string]::IsNullOrWhiteSpace([string]$versionOutput)) {
    throw "Built backend failed --version"
}

Write-Host "Built backend: $backendBinary ($versionOutput)"
Write-Host "Built frontend: $(Join-Path $frontendDir 'dist')"
