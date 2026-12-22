#!/usr/bin/env pwsh
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

$repoRoot = Split-Path -Parent $PSScriptRoot
$backendDir = Join-Path $repoRoot 'backend'
$frontendDir = Join-Path $repoRoot 'frontend'
$backendEnv = Join-Path $backendDir '.env'
$frontendEnv = Join-Path $frontendDir '.env'

function Read-DotEnv {
    param([Parameter(Mandatory)][string]$Path)

    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) {
        throw "Missing $Path. Run scripts/setup-env.ps1 first."
    }

    $values = @{}
    foreach ($line in Get-Content -LiteralPath $Path) {
        $trimmed = $line.Trim()
        if ([string]::IsNullOrWhiteSpace($trimmed) -or $trimmed.StartsWith('#')) { continue }
        $index = $trimmed.IndexOf('=')
        if ($index -lt 1) { continue }

        $key = $trimmed.Substring(0, $index).Trim()
        $raw = $trimmed.Substring($index + 1).Trim()
        $value = ''

        if ($raw.StartsWith('"')) {
            $builder = [System.Text.StringBuilder]::new()
            $closed = $false
            $i = 1
            while ($i -lt $raw.Length) {
                $ch = $raw[$i]
                if ($ch -eq '\' -and ($i + 1) -lt $raw.Length) {
                    $next = $raw[$i + 1]
                    switch ($next) {
                        'n' { [void]$builder.Append("`n") }
                        'r' { [void]$builder.Append("`r") }
                        't' { [void]$builder.Append("`t") }
                        '"' { [void]$builder.Append('"') }
                        '\' { [void]$builder.Append('\') }
                        default { [void]$builder.Append($next) }
                    }
                    $i += 2
                    continue
                }
                if ($ch -eq '"') { $closed = $true; break }
                [void]$builder.Append($ch)
                $i++
            }
            if (-not $closed) { throw "Unterminated double-quoted value for $key in $Path" }
            $value = $builder.ToString()
        }
        elseif ($raw.StartsWith("'")) {
            $end = $raw.IndexOf("'", 1)
            if ($end -lt 0) { throw "Unterminated single-quoted value for $key in $Path" }
            $value = $raw.Substring(1, $end - 1)
        }
        else {
            $comment = $raw.IndexOf(' #')
            if ($comment -ge 0) { $raw = $raw.Substring(0, $comment).TrimEnd() }
            $value = $raw
        }

        $values[$key] = $value
    }
    return $values
}

function Get-RequiredValue {
    param([hashtable]$Map, [string]$Name, [string]$Source)
    if (-not $Map.ContainsKey($Name) -or [string]::IsNullOrWhiteSpace([string]$Map[$Name])) {
        throw "Missing $Name in $Source"
    }
    return [string]$Map[$Name]
}

function Build-DatabaseUrl {
    param([hashtable]$Map, [string]$Source)

    $dbHost = Get-RequiredValue $Map 'DATABASE_HOST' $Source
    $dbPortText = Get-RequiredValue $Map 'DATABASE_PORT' $Source
    $dbPort = 0
    if (-not [int]::TryParse($dbPortText, [ref]$dbPort) -or $dbPort -lt 1 -or $dbPort -gt 65535) {
        throw "DATABASE_PORT in $Source must be an integer 1..65535"
    }
    $dbName = Get-RequiredValue $Map 'DATABASE_NAME' $Source
    $dbUser = Get-RequiredValue $Map 'DATABASE_USER' $Source
    $dbPassword = Get-RequiredValue $Map 'DATABASE_PASSWORD' $Source
    $sslMode = 'prefer'
    if ($Map.ContainsKey('DATABASE_SSL_MODE') -and -not [string]::IsNullOrWhiteSpace([string]$Map['DATABASE_SSL_MODE'])) {
        $sslMode = [string]$Map['DATABASE_SSL_MODE']
    }
    $allowedSsl = @('disable', 'prefer', 'require', 'verify-ca', 'verify-full')
    if ($allowedSsl -notcontains $sslMode) {
        throw "DATABASE_SSL_MODE in $Source must be one of: $($allowedSsl -join ', ')"
    }

    $hostForUrl = $dbHost
    if ($hostForUrl.Contains(':') -and -not $hostForUrl.StartsWith('[')) {
        $hostForUrl = "[$hostForUrl]"
    }
    $user = [uri]::EscapeDataString($dbUser)
    $password = [uri]::EscapeDataString($dbPassword)
    $database = [uri]::EscapeDataString($dbName)
    $ssl = [uri]::EscapeDataString($sslMode)
    return "postgres://${user}:${password}@${hostForUrl}:${dbPort}/${database}?sslmode=${ssl}"
}

if (-not (Test-Path -LiteralPath $backendEnv -PathType Leaf)) {
    throw "Missing $backendEnv. Run scripts/setup-env.ps1 first."
}
if (-not (Test-Path -LiteralPath $frontendEnv -PathType Leaf)) {
    throw "Missing $frontendEnv. Run scripts/setup-env.ps1 first."
}
if (-not (Test-Path -LiteralPath (Join-Path $frontendDir 'node_modules') -PathType Container)) {
    throw "Missing frontend/node_modules. Run 'npm ci' in frontend first."
}

$cargoCommand = Get-Command cargo -ErrorAction SilentlyContinue
if (-not $cargoCommand) { throw 'cargo was not found on PATH. Install the Rust stable toolchain.' }
$npmCommand = Get-Command npm.cmd -ErrorAction SilentlyContinue
if (-not $npmCommand) { $npmCommand = Get-Command npm -ErrorAction SilentlyContinue }
if (-not $npmCommand) { throw 'npm was not found on PATH. Install Node.js 22.12 or newer (22 LTS or 24 LTS).' }
$cargoPath = $cargoCommand.Source
$npmPath = $npmCommand.Source

$envValues = Read-DotEnv -Path $backendEnv
$databaseUrl = Build-DatabaseUrl -Map $envValues -Source $backendEnv

$previousDatabaseUrl = [Environment]::GetEnvironmentVariable('DATABASE_URL', 'Process')
$env:DATABASE_URL = $databaseUrl
$backendProcess = $null
$frontendProcess = $null
$exitCode = 0

try {
    Write-Host 'Starting TosMerl development servers (backend cargo run + frontend npm run dev).'
    Write-Host 'Built a temporary DATABASE_URL from backend/.env for child processes only; nothing was written to .env.'
    $backendProcess = Start-Process -FilePath $cargoPath -ArgumentList @('run') `
        -WorkingDirectory $backendDir -PassThru -NoNewWindow
    $frontendProcess = Start-Process -FilePath $npmPath -ArgumentList @('run', 'dev') `
        -WorkingDirectory $frontendDir -PassThru -NoNewWindow

    Write-Host "Backend PID $($backendProcess.Id); frontend PID $($frontendProcess.Id). Press Ctrl+C to stop both."

    while (-not $backendProcess.HasExited -and -not $frontendProcess.HasExited) {
        Start-Sleep -Milliseconds 500
    }
    if ($backendProcess.HasExited) { $exitCode = $backendProcess.ExitCode }
    if ($frontendProcess.HasExited) { $exitCode = $frontendProcess.ExitCode }
}
finally {
    foreach ($process in @($backendProcess, $frontendProcess)) {
        if ($null -ne $process -and -not $process.HasExited) {
            & taskkill.exe /PID $process.Id /T /F 2>$null | Out-Null
        }
    }
    if ($null -eq $previousDatabaseUrl) {
        Remove-Item Env:DATABASE_URL -ErrorAction SilentlyContinue
    }
    else {
        $env:DATABASE_URL = $previousDatabaseUrl
    }
}
exit $exitCode
