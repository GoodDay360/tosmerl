#!/usr/bin/env pwsh
[CmdletBinding()]
param(
    [Parameter(Position = 0)]
    [ValidateSet('both', 'backend', 'frontend')]
    [string]$Folder = 'both'
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$targets = switch ($Folder) {
    'backend'  { @('backend') }
    'frontend' { @('frontend') }
    default    { @('frontend', 'backend') }
}

$failed = $false
foreach ($name in $targets) {
    $template = Join-Path (Join-Path $repoRoot $name) '.env.example'
    $destination = Join-Path (Join-Path $repoRoot $name) '.env'

    if (-not (Test-Path -LiteralPath $template -PathType Leaf)) {
        [Console]::Error.WriteLine("error: missing template $template")
        $failed = $true
        continue
    }
    if (Test-Path -LiteralPath $destination) {
        Write-Host "kept $destination"
        continue
    }

    Copy-Item -LiteralPath $template -Destination $destination
    if ($name -eq 'backend' -and -not $IsWindows) {
        & chmod 600 $destination
        if ($LASTEXITCODE -ne 0) {
            [Console]::Error.WriteLine("error: created $destination but chmod 600 failed")
            $failed = $true
            continue
        }
    }
    Write-Host "created $destination"
}

if ($failed) { exit 1 }
exit 0
