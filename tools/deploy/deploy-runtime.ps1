# Installs or removes the AIKA Runtime in a client directory (reversible).
#
#   .\deploy-runtime.ps1 -Action install  -ClientDir "C:\path\to\Client"
#   .\deploy-runtime.ps1 -Action uninstall -ClientDir "C:\path\to\Client"
#   .\deploy-runtime.ps1 -Action verify   -ClientDir "C:\path\to\Client"
#
# Artifacts are taken from target\i686-pc-windows-msvc\runtime (build first:
#   cargo build --target i686-pc-windows-msvc -p aika-runtime -p aika-runtime-proxy --profile runtime --lib
# ). Every overwritten file is backed up and the installation is recorded in
# aika-runtime-install.json so that -Action uninstall restores the original
# state exactly.

param(
    [Parameter(Mandatory = $true)][ValidateSet("install", "uninstall", "verify")][string]$Action,
    [Parameter(Mandatory = $true)][string]$ClientDir,
    [string]$ExeName = "",
    [string]$BuiltDir = "",
    [string]$ScriptsDir = ""
)

$ErrorActionPreference = "Stop"
$toolkitRoot = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $BuiltDir) { $BuiltDir = Join-Path $toolkitRoot "target\i686-pc-windows-msvc\runtime" }
if (-not $ScriptsDir) { $ScriptsDir = Join-Path $toolkitRoot "scripts" }
$manifestPath = Join-Path $ClientDir "aika-runtime-install.json"

function Get-PeMachine([string]$Path) {
    $bytes = [System.IO.File]::ReadAllBytes($Path)
    $peOff = [BitConverter]::ToInt32($bytes, 0x3C)
    return [BitConverter]::ToUInt16($bytes, $peOff + 4)
}

function Assert-X86([string]$Path) {
    $machine = Get-PeMachine $Path
    if ($machine -ne 0x014C) { throw "$Path is not x86 (machine 0x$('{0:X4}' -f $machine)); the AIKA client is 32-bit" }
}

switch ($Action) {
    "install" {
        if (-not (Test-Path -LiteralPath $ClientDir)) { throw "client dir not found: $ClientDir" }
        $dinput8 = Join-Path $BuiltDir "dinput8.dll"
        $runtimeDll = Join-Path $BuiltDir "aika_runtime.dll"
        foreach ($artifact in @($dinput8, $runtimeDll)) {
            if (-not (Test-Path -LiteralPath $artifact)) { throw "missing build artifact: $artifact (build the runtime first)" }
            Assert-X86 $artifact
        }
        if ($ExeName) {
            $exe = Join-Path $ClientDir $ExeName
            if (-not (Test-Path -LiteralPath $exe)) { throw "$ExeName not found in $ClientDir" }
        } else {
            $foundExe = @("AIKA.exe", "AIKABR.exe") | Where-Object { Test-Path -LiteralPath (Join-Path $ClientDir $_) } | Select-Object -First 1
            if (-not $foundExe) { throw "AIKA.exe or AIKABR.exe not found in $ClientDir (pass -ExeName to override)" }
        }

        $timestamp = Get-Date -Format "yyyyMMdd-HHmmss"
        $backupDir = Join-Path $ClientDir "aika-runtime-backup-$timestamp"
        $installed = New-Object System.Collections.Generic.List[object]
        $toDeploy = @(
            @{ Source = $dinput8; Name = "dinput8.dll" },
            @{ Source = $runtimeDll; Name = "aika_runtime.dll" },
            @{ Source = (Join-Path $PSScriptRoot "aika-runtime.toml"); Name = "aika-runtime.toml" }
        )
        New-Item -ItemType Directory -Force -Path $backupDir | Out-Null
        foreach ($item in $toDeploy) {
            $dest = Join-Path $ClientDir $item.Name
            $backup = $null
            if (Test-Path -LiteralPath $dest) {
                $backup = Join-Path $backupDir $item.Name
                Copy-Item -LiteralPath $dest -Destination $backup
            }
            Copy-Item -LiteralPath $item.Source -Destination $dest -Force
            $installed.Add([pscustomobject]@{ name = $item.Name; backup = $backup })
        }
        # Script modules (each its own directory directly under <ClientDir>\scripts\<id>).
        $scriptsTarget = Join-Path $ClientDir "scripts"
        if (Test-Path -LiteralPath $ScriptsDir) {
            New-Item -ItemType Directory -Force -Path $scriptsTarget | Out-Null
            foreach ($moduleDir in (Get-ChildItem -LiteralPath $ScriptsDir -Directory -Recurse | Where-Object { Test-Path (Join-Path $_.FullName "manifest.toml") })) {
                $modName = $moduleDir.Name
                $destDir = Join-Path $scriptsTarget $modName
                $backupPath = $null
                if (Test-Path -LiteralPath $destDir) {
                    $scriptsBackupRoot = Join-Path $backupDir "scripts"
                    New-Item -ItemType Directory -Force -Path $scriptsBackupRoot | Out-Null
                    $backupPath = Join-Path $scriptsBackupRoot $modName
                    Copy-Item -LiteralPath $destDir -Destination $backupPath -Recurse
                }
                Copy-Item -LiteralPath $moduleDir.FullName -Destination $scriptsTarget -Recurse -Force
                $installed.Add([pscustomobject]@{ name = "scripts\$modName"; backup = $backupPath })
            }
        }
        [pscustomobject]@{
            installed_at = (Get-Date).ToString("o")
            client_dir = (Resolve-Path $ClientDir).Path
            backup_dir = $backupDir
            files = $installed
        } | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $manifestPath -Encoding UTF8
        Write-Output "installed $($installed.Count) item(s); manifest: $manifestPath"
    }
    "uninstall" {
        if (-not (Test-Path -LiteralPath $manifestPath)) { throw "no installation manifest at $manifestPath" }
        $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
        foreach ($entry in $manifest.files) {
            $dest = Join-Path $ClientDir $entry.name
            if (Test-Path -LiteralPath $dest) { Remove-Item -LiteralPath $dest -Recurse -Force }
            if ($entry.backup -and (Test-Path -LiteralPath $entry.backup)) {
                $parent = Split-Path -Parent $dest
                New-Item -ItemType Directory -Force -Path $parent | Out-Null
                Copy-Item -LiteralPath $entry.backup -Destination $dest -Recurse
            }
        }
        Remove-Item -LiteralPath $manifestPath -Force
        Write-Output "uninstalled; backups restored from $($manifest.backup_dir)"
    }
    "verify" {
        foreach ($name in @("dinput8.dll", "aika_runtime.dll")) {
            $path = Join-Path $ClientDir $name
            if (Test-Path -LiteralPath $path) {
                $machine = Get-PeMachine $path
                Write-Output ("{0}: present, machine 0x{1:X4} {2}" -f $name, $machine, $(if ($machine -eq 0x014C) { "(x86 OK)" } else { "(NOT x86)" }))
            } else {
                Write-Output "$name : absent"
            }
        }
        Write-Output "aika-runtime.toml: $(if (Test-Path -LiteralPath (Join-Path $ClientDir 'aika-runtime.toml')) { 'present' } else { 'absent' })"
        Write-Output "scripts: $(if (Test-Path -LiteralPath (Join-Path $ClientDir 'scripts')) { 'present' } else { 'absent' })"
        Write-Output "manifest: $(if (Test-Path -LiteralPath $manifestPath) { 'present' } else { 'absent' })"
    }
}
