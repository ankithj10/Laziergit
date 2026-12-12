<#
.SYNOPSIS
  Developer menu for LazierGit: build and run the dev build.
.EXAMPLE
  .\dev.ps1              # interactive menu
  .\dev.ps1 build        # build only
  .\dev.ps1 buildrun     # build, then launch
#>
param(
    [ValidateSet('menu', 'dev', 'build', 'run', 'buildrun')]
    [string]$Action = 'menu'
)

$ErrorActionPreference = 'Stop'
$Root = $PSScriptRoot
$BuiltExe = Join-Path $Root 'src-tauri\target\debug\lazier-git.exe'
# The build is copied here because `tauri dev` overwrites target\debug\lazier-git.exe with a
# binary that only works while the Vite server is running.
$DevExe = Join-Path $Root 'src-tauri\target\dev-build\lazier-git.exe'

function Import-VsEnvironment {
    if (Get-Command cl.exe -ErrorAction SilentlyContinue) { return }

    $vcvars = $null
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        $install = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
        if ($install) { $vcvars = Join-Path $install 'VC\Auxiliary\Build\vcvars64.bat' }
    }
    if (-not $vcvars -or -not (Test-Path $vcvars)) {
        throw 'MSVC build tools not found. Install Visual Studio Build Tools with the C++ workload.'
    }

    Write-Host 'Loading MSVC environment...' -ForegroundColor DarkGray
    foreach ($line in (cmd /c "`"$vcvars`" >nul 2>&1 && set")) {
        if ($line -match '^([^=]+)=(.*)$') {
            [Environment]::SetEnvironmentVariable($Matches[1], $Matches[2], 'Process')
        }
    }
}

function Initialize-Toolchain {
    foreach ($tool in 'pnpm', 'cargo') {
        if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) { throw "$tool is not on PATH." }
    }
    Import-VsEnvironment
    if (-not (Test-Path (Join-Path $Root 'node_modules'))) {
        Invoke-Pnpm install --frozen-lockfile
    }
}

function Invoke-Pnpm {
    & pnpm @args
    if ($LASTEXITCODE -ne 0) { throw "pnpm $args failed (exit code $LASTEXITCODE)." }
}

# `tauri dev` needs port 1420, and a Vite server left over from an earlier session keeps holding it.
function Clear-DevPort {
    $listener = Get-NetTCPConnection -LocalPort 1420 -State Listen -ErrorAction SilentlyContinue | Select-Object -First 1
    if (-not $listener) { return }

    $owner = Get-CimInstance Win32_Process -Filter "ProcessId=$($listener.OwningProcess)"
    Write-Host "Port 1420 is in use by $($owner.Name) (PID $($owner.ProcessId)):" -ForegroundColor Yellow
    Write-Host "  $($owner.CommandLine)" -ForegroundColor DarkGray
    if ("$(Read-Host 'Stop it? (y/N)')".Trim() -ne 'y') { throw 'Port 1420 is still in use.' }

    Stop-Process -Id $owner.ProcessId -Force
    Wait-Process -Id $owner.ProcessId -Timeout 5 -ErrorAction SilentlyContinue
}

function Start-DevServer {
    Initialize-Toolchain
    Clear-DevPort
    Write-Host 'Starting with hot reload. Close the app window or press Ctrl+C to stop.' -ForegroundColor Cyan
    Invoke-Pnpm tauri dev
}

function Build-DevApp {
    Initialize-Toolchain
    $timer = [Diagnostics.Stopwatch]::StartNew()
    Invoke-Pnpm tauri build --debug --no-bundle
    New-Item -ItemType Directory -Force (Split-Path $DevExe) | Out-Null
    try { Copy-Item $BuiltExe $DevExe -Force }
    catch { throw "Could not replace $DevExe. Close the running dev build and try again." }
    Write-Host ("Built in {0:mm\:ss}: {1}" -f $timer.Elapsed, $DevExe) -ForegroundColor Green
}

function Start-DevApp {
    if (-not (Test-Path $DevExe)) { throw 'No dev build yet. Build it first.' }
    $built = (Get-Item $DevExe).LastWriteTime
    Start-Process $DevExe -WorkingDirectory $Root
    Write-Host "Launched dev build from $built." -ForegroundColor Green
}

function Invoke-Action([string]$Name) {
    switch ($Name) {
        'dev'      { Start-DevServer }
        'build'    { Build-DevApp }
        'run'      { Start-DevApp }
        'buildrun' { Build-DevApp; Start-DevApp }
    }
}

Push-Location $Root
try {
    if ($Action -ne 'menu') {
        Invoke-Action $Action
        return
    }

    while ($true) {
        Write-Host ''
        Write-Host 'LazierGit dev menu' -ForegroundColor Cyan
        Write-Host '  1) Build and run dev build'
        Write-Host '  2) Build dev build'
        Write-Host '  3) Run last dev build'
        Write-Host '  4) Run with hot reload (tauri dev)'
        Write-Host '  Q) Quit'
        $choice = "$(Read-Host 'Choose')".Trim().ToLower()

        $selected = switch ($choice) {
            '1' { 'buildrun' }
            '2' { 'build' }
            '3' { 'run' }
            '4' { 'dev' }
        }
        if ($choice -eq 'q') { break }
        if (-not $selected) {
            Write-Host 'Unknown option.' -ForegroundColor Yellow
            continue
        }

        # A failed action returns to the menu instead of closing it.
        try { Invoke-Action $selected }
        catch { Write-Host $_.Exception.Message -ForegroundColor Red }
    }
}
finally {
    Pop-Location
}
