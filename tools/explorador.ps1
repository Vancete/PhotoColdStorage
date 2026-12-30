#requires -Version 5.1
param([switch]$Tests)
$ErrorActionPreference='Stop'
$root = (Get-Item -LiteralPath "$PSScriptRoot/..").FullName
$vs = & 'C:\Program Files (x86)\Microsoft Visual Studio\Installer\vswhere.exe' -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (!$vs) { throw 'Instala las herramientas MSVC de Visual Studio para x64.' }
$vc = (Get-ChildItem "$vs\VC\Tools\MSVC" -Directory | Sort-Object Name -Descending | Select-Object -First 1).FullName
$kits = 'C:\Program Files (x86)\Windows Kits\10'
$sdk = (Get-ChildItem "$kits\bin" -Directory | Where-Object { Test-Path "$($_.FullName)\x64\makeappx.exe" } | Sort-Object Name -Descending | Select-Object -First 1).Name
if (!$sdk) { throw 'Instala el SDK de Windows 11 para x64.' }
$cl = "$vc\bin\Hostx64\x64\cl.exe"
$flags = @('/nologo','/std:c++17','/W4','/utf-8','/EHsc','/MT','/O2','/guard:cf','/DUNICODE','/D_UNICODE',"/I$vc\include")
foreach($dir in 'um','ucrt','shared','winrt') { $flags += "/I$kits\Include\$sdk\$dir" }
$link = @('/link','/GUARD:CF','/DYNAMICBASE','/NXCOMPAT','/OPT:REF',"/LIBPATH:$vc\lib\x64","/LIBPATH:$kits\Lib\$sdk\um\x64","/LIBPATH:$kits\Lib\$sdk\ucrt\x64",'user32.lib','ole32.lib','shell32.lib','shlwapi.lib','advapi32.lib','uuid.lib')
$out = "$root\work\win11"
$package = "$out\PhotoColdStorage.Explorer.msix"
$stage = (New-Item -ItemType Directory -Force -Path "$out\layout").FullName
Push-Location $out
try {
    & $cl @flags /LD "$root\explorer\Command.cpp" "/Fe:$stage\ExplorerCommand.dll" @link '/IMPLIB:ExplorerCommand.lib' "/DEF:$root\explorer\Command.def" 'runtimeobject.lib' 
    if ($LASTEXITCODE) {throw 'Error al compilar la extensión.'}
    & $cl @flags "$root\explorer\Launcher.cpp" "/Fe:$stage\Launcher.exe" @link '/SUBSYSTEM:WINDOWS'
    if ($LASTEXITCODE) {throw 'Error al compilar el lanzador.'}
    Copy-Item -LiteralPath "$root\app\assets\images\app.png" -Destination "$stage\Logo.png" -Force
    Copy-Item -LiteralPath "$root\explorer\AppxManifest.xml" -Destination $stage -Force
    $expected=@('Launcher.exe','ExplorerCommand.dll','Logo.png','AppxManifest.xml')
    foreach($item in Get-ChildItem $stage -Force){
        if($item.Name -notin $expected -or $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)){throw "Archivo imprevisto: $item"}
    }
    & "$kits\bin\$sdk\x64\makeappx.exe" pack /o /d $stage /p $package
    if ($LASTEXITCODE) {throw 'Error al generar el paquete de Windows 11.'}
    if ($Tests) {
        & $cl @flags "$root\tests\explorador.cpp" '/Fe:Prueba.exe' @link
        if ($LASTEXITCODE) {throw 'Error al compilar la prueba de la extensión.'}
        & "$out\Prueba.exe" "$stage\ExplorerCommand.dll"
        if ($LASTEXITCODE) {throw 'Falló la prueba de la extensión.'}
    }
} finally { Pop-Location }