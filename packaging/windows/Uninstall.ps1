$ErrorActionPreference = 'Stop'
$directory = [IO.Path]::GetFullPath($PSScriptRoot).TrimEnd('\')
$manifestPath = Join-Path $directory 'package.json'
if (-not (Test-Path -LiteralPath $manifestPath)) {
    throw 'Use Uninstall.cmd from an installed Rutova folder'
}
$manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
if ($manifest.product -cne 'Rutova') {
    throw 'Use Uninstall.cmd from an installed Rutova folder'
}

. (Join-Path $directory 'StartupTask.ps1')
$uiExe = Join-Path $directory 'Rutova.exe'
if (Get-Process Rutova -ErrorAction SilentlyContinue | Where-Object { try { $_.Path -eq $uiExe } catch { $false } }) {
    throw 'Close the Rutova window before uninstalling'
}
# Search ends by itself shortly after the runtime. Wait for that; never force it.
function Wait-LiteSearchExit([string]$Folder, [int]$Seconds = 10) {
    $programs = @('Rutova.Search.exe', 'RutovaSearch.exe') | ForEach-Object { Join-Path $Folder $_ }
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ($true) {
        $running = @(Get-Process Rutova.Search, RutovaSearch -ErrorAction SilentlyContinue |
            Where-Object { try { $programs -contains $_.Path } catch { $false } })
        if (-not $running.Count) { return $true }
        if ([DateTime]::UtcNow -ge $deadline) { return $false }
        Start-Sleep -Milliseconds 200
    }
}

$engine = Join-Path $directory 'Rutova.Runtime.exe'
$owners = @(Get-Process Rutova.Runtime, RutovaRuntime -ErrorAction SilentlyContinue)
if ($owners.Count) {
    if (-not (Test-Path -LiteralPath $engine)) {
        throw 'Stop/restore wallpaper before uninstalling'
    }
    $client = Start-Process -FilePath $engine -ArgumentList '--restore' -PassThru
    if (-not $client.WaitForExit(15000) -or $client.ExitCode -ne 0) {
        throw 'Stop/restore wallpaper before uninstalling'
    }
    foreach ($owner in $owners) {
        if (-not $owner.WaitForExit(15000)) { throw 'Runtime still active' }
    }
}
if (-not (Wait-LiteSearchExit $directory)) {
    throw 'Rutova Search is still closing. Wait a moment, then uninstall again'
}
$journal = Join-Path $env:LOCALAPPDATA 'Rutova\static-restore.json'
if ((Test-Path $journal) -and @((Get-Content $journal -Raw | ConvertFrom-Json)).Count -ne 0) {
    throw 'Reconnect displays and complete Stop/restore before uninstalling'
}
Remove-LiteStartupTask $engine

$installKey = 'HKCU:\Software\Rutova'
$registeredPath = Get-ItemPropertyValue -LiteralPath $installKey -Name 'InstallPath' -ErrorAction SilentlyContinue
if ($registeredPath -and [IO.Path]::GetFullPath($registeredPath).TrimEnd('\') -eq $directory) {
    Remove-ItemProperty -LiteralPath $installKey -Name 'InstallPath'
}
foreach ($file in $manifest.files) {
    if ([IO.Path]::GetFileName($file.name) -ne $file.name) { throw 'Invalid installed file name' }
    $target = Join-Path $directory $file.name
    if ((Test-Path -LiteralPath $target) -and (Get-FileHash -LiteralPath $target -Algorithm SHA256).Hash -eq $file.sha256) {
        Remove-Item -LiteralPath $target
    }
}

$shell = New-Object -ComObject WScript.Shell
foreach ($shortcut in @(
    (Join-Path ([Environment]::GetFolderPath('Programs')) 'Rutova.lnk'),
    (Join-Path ([Environment]::GetFolderPath('Desktop')) 'Rutova.lnk')
)) {
    if (Test-Path -LiteralPath $shortcut) {
        if ($shell.CreateShortcut($shortcut).TargetPath -eq (Join-Path $directory 'Rutova.exe')) {
            Remove-Item -LiteralPath $shortcut
        }
    }
}

$uninstallKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Rutova'
$registered = Get-ItemProperty -LiteralPath $uninstallKey -ErrorAction SilentlyContinue
if ($registered) {
    $registeredLocation = $registered.PSObject.Properties['InstallLocation']
    $registeredPath = if ($registeredLocation) { $registeredLocation.Value } else { $null }
    if (-not $registeredPath -or [IO.Path]::GetFullPath($registeredPath).TrimEnd('\') -eq $directory) {
        Remove-Item -LiteralPath $uninstallKey -Recurse -Force
    }
}
Write-Host 'Rutova removed. Your videos, saved settings and static poster files were preserved.'
Write-Host 'You can remove the remaining installer/readme files from this folder yourself.'
