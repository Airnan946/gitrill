# Use only on a clean, disposable Windows runner.
$ErrorActionPreference = 'Stop'
$dest = Join-Path $env:LOCALAPPDATA 'Programs\GitRill'
$shortcut = Join-Path ([Environment]::GetFolderPath('Programs')) 'GitRill.lnk'
if ((Test-Path $dest) -or (Test-Path $shortcut) -or (Get-Process gitrill -ErrorAction SilentlyContinue)) {
    throw 'Existing GitRill installation or session'
}
$setup = Get-Item -LiteralPath (python -B scripts/package.py path windows $env:ARCH setup.exe)
$zip = Get-Item -LiteralPath (python -B scripts/package.py path windows $env:ARCH portable.zip)
$version = python -B scripts/package.py version
$work = Join-Path $env:RUNNER_TEMP ('gitrill-' + [guid]::NewGuid())
$portable = Join-Path $work 'portable'
Expand-Archive -LiteralPath $zip.FullName -DestinationPath $portable
if (!(Test-Path "$portable/gitrill.portable")) { throw 'Missing portable marker' }
foreach ($phase in 'clean', 'upgrade') {
    $options = if ($phase -eq 'upgrade') { "/S /GITRILLUPDATE /D=$dest" } else { '/S' }
    $proc = Start-Process $setup.FullName -ArgumentList $options -Wait -PassThru
    if ($proc.ExitCode -ne 0) { throw "$phase failed" }
    if (!(Test-Path $shortcut) -or (Test-Path "$dest/gitrill.portable")) { throw 'Invalid installation' }
    foreach ($file in 'gitrill.exe', 'resources/Notices.txt') {
        if ((Get-FileHash "$dest/$file").Hash -ne (Get-FileHash "$portable/$file").Hash) {
            throw "Payload mismatch in $file"
        }
    }
}
foreach ($file in $setup.FullName, "$dest/gitrill.exe", "$portable/gitrill.exe") {
    $info = (Get-Item -LiteralPath $file).VersionInfo
    if ($info.LegalCopyright -cne 'Copyright © 2026 GitRill contributors' -or $info.FileVersion -cne $version) {
        throw 'Invalid version resource'
    }
}
$env:GIT_CONFIG_NOSYSTEM = '1'
$env:GIT_CONFIG_GLOBAL = Join-Path $work 'gitconfig'
foreach ($dir in $portable, $dest) {
    $prefs = Join-Path $dir 'data'
    if ($dir -eq $portable) {
        $env:GITRILL_CONFIG_DIR = $null
    } else {
        $prefs = Join-Path $work 'installed preferences'
        $env:GITRILL_CONFIG_DIR = $prefs
    }
    New-Item -ItemType Directory -Path $prefs -Force | Out-Null
    Set-Content "$prefs/preferences.json" '{"auto_update_check":false}' -Encoding ASCII
    $repo = Join-Path $work '仓库 sample'
    git init -q $repo
    $proc = Start-Process "$dir/gitrill.exe" -ArgumentList ('"' + $repo + '"') -PassThru
    try {
        for ($i=0; $i -lt 60; $i++) {
            Start-Sleep -Milliseconds 500
            $proc.Refresh()
            if ($proc.HasExited) { throw 'GitRill exited early' }
            if ($proc.MainWindowHandle -and $proc.Responding -and (Test-Path "$prefs/preferences.json") -and
                ((Get-Content "$prefs/preferences.json" -Encoding UTF8 -Raw) -match '仓库 sample')) { break }
        }
        if ($i -eq 60) { throw 'Repository did not open' }
    } finally {
        if (!$proc.HasExited) { Stop-Process -Id $proc.Id; $proc.WaitForExit() }
    }
}
Start-Sleep -Seconds 2
$proc = Start-Process "$dest/Uninstall.exe" -ArgumentList '/S' -Wait -PassThru
if ($proc.ExitCode -ne 0 -or (Test-Path "$dest/gitrill.exe") -or (Test-Path $shortcut)) {
    throw 'Uninstall failed'
}
