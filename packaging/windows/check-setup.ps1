# Installs the app silently, checks what it leaves on the system, and uninstalls it. For the release workflow:
# it changes the current user's file associations, so don't run it on a computer in use.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
if (!$env:CI) { throw 'Only for the release workflow.' }
$classes = 'HKCU:\Software\Classes'
$app = "$env:LOCALAPPDATA\Programs\Photo Cold Storage"
function Assert($ok, $what) { if (!$ok) { throw "Failed: $what" } else { "ok: $what" } }
function Get-Default($key) { (Get-ItemProperty -LiteralPath $key -ErrorAction SilentlyContinue).'(default)' }

$p = Start-Process $Setup '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CURRENTUSER /LANG=en' -Wait -PassThru
Assert ($p.ExitCode -eq 0) 'installs'
Assert (Test-Path "$app\PhotoColdStorage.exe") 'the app is in place'
Assert ((Get-Default "$classes\.pcs") -eq 'PhotoColdStorage.Archive') '.pcs is associated'
Assert ((Get-Default "$classes\PhotoColdStorage.Archive\shell\open\command") -eq "`"$app\PhotoColdStorage.exe`" `"%1`"") 'a double-click opens it'
$icon = (Get-Default "$classes\PhotoColdStorage.Archive\DefaultIcon")
Assert ($icon -match 'PCS-A3-Paisaje\.ico') "archives have their icon ($icon)"
$menu = "$classes\Directory\shell\PhotoColdStorage.Desktop"
Assert (Test-Path $menu) 'the right-click menu of folders'
"menu: $((Get-ItemProperty $menu).MUIVerb)"

& "$app\pcs-cli.exe" a "$env:TEMP\check.pcs" app\assets\images\cover.jpg -f
Assert ($LASTEXITCODE -eq 0) 'pcs-cli creates an archive'
$w = Start-Process "$app\PhotoColdStorage.exe" "`"$env:TEMP\check.pcs`"" -PassThru
Start-Sleep 8
Assert (!$w.HasExited) 'the app stays open'
Stop-Process -Id $w.Id
Start-Sleep 2

$u = Start-Process "$app\unins000.exe" '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART' -Wait -PassThru
Start-Sleep 5
Assert ($u.ExitCode -eq 0) 'uninstalls'
Assert (!(Test-Path "$app\PhotoColdStorage.exe")) 'the app is gone'
Assert (!(Test-Path $menu)) 'the menu is gone'
Assert (!(Test-Path "$classes\PhotoColdStorage.Archive")) 'the association is gone'
