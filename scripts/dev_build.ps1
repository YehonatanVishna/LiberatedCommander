# SPDX-License-Identifier: GPL-3.0-or-later
# Build Rust GDExtension and copy into godot/bin/ (with lock diagnostics).
param(
    [switch]$Release,
    [switch]$RunHeadless,
    [string]$GodotExe = "$env:LOCALAPPDATA\Programs\Godot\4.7.2-stable\Godot_v4.7.2-stable_win64.exe"
)

$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $repoRoot
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"

$profileDir = if ($Release) { "release" } else { "debug" }
$cargoArgs = @("build", "-p", "lc-gdext")
if ($Release) { $cargoArgs += "--release" }

& cargo @cargoArgs
if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }

$godotDir = Join-Path $repoRoot "godot"
$binDir = Join-Path $godotDir "bin"
New-Item -ItemType Directory -Force -Path $binDir | Out-Null

$srcDll = Join-Path $repoRoot "target\$profileDir\lc_gdext.dll"
$dstDll = Join-Path $binDir "lc_gdext.dll"

$copied = $false
for ($attempt = 1; $attempt -le 6; $attempt++) {
    try {
        Copy-Item -Force $srcDll $dstDll
        $copied = $true
        break
    } catch {
        Start-Sleep -Milliseconds 500
    }
}

if (-not $copied) {
    Write-Host "ERROR: could not replace $dstDll (locked by a running process)." -ForegroundColor Red
    Get-Process | ForEach-Object {
        try {
            if ($_.Modules.FileName -contains $dstDll) {
                Write-Host ("  locking process: {0} (PID {1}) - close it and re-run dev_build.ps1" -f $_.ProcessName, $_.Id)
            }
        } catch {}
    }
    exit 1
}

Write-Host "Copied $srcDll -> $dstDll"

if ($RunHeadless) {
    if (-not (Test-Path $GodotExe)) { throw "Godot executable not found at $GodotExe" }
    # Note: Godot's `--import` already quits after importing; combining it with `--quit`
    # forces exit mid-layout and crashes. Never pass `--quit` together with `--import`.
    $tmp = Join-Path $env:LOCALAPPDATA "Temp\opencode"
    New-Item -ItemType Directory -Force -Path $tmp | Out-Null
    $impOut = Join-Path $tmp "lc_godot_import_out.txt"
    $impErr = Join-Path $tmp "lc_godot_import_err.txt"
    & cmd /c "`"$GodotExe`" --headless --path `"$godotDir`" --import > `"$impOut`" 2> `"$impErr`""
    if ($LASTEXITCODE -ne 0) {
        Get-Content $impOut, $impErr | Write-Host
        throw "Godot --import failed with exit code $LASTEXITCODE"
    }
    $runOut = Join-Path $tmp "lc_godot_run_out.txt"
    $runErr = Join-Path $tmp "lc_godot_run_err.txt"
    & cmd /c "`"$GodotExe`" --headless --path `"$godotDir`" --quit-after 120 > `"$runOut`" 2> `"$runErr`""
    $runExit = $LASTEXITCODE
    $stdoutText = Get-Content $runOut -Raw -ErrorAction SilentlyContinue
    $stderrText = Get-Content $runErr -Raw -ErrorAction SilentlyContinue
    Write-Host $stdoutText
    if ($stderrText) { Write-Host $stderrText }
    if ($runExit -ne 0 -or $stdoutText -notmatch "LiberatedCommander sim core ready" -or $stderrText -match "ERROR") {
        throw "Godot headless run failed (exit=$runExit, marker found=$($stdoutText -match 'LiberatedCommander sim core ready'))"
    }
}
