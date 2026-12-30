; Inno Setup script for the Windows installer. Built by the release workflow, after build.ps1:
;   iscc /DAppVersion=0.7.0 /DOutputName=photocoldstorage-v0.7.0-windows-x86_64-setup packaging\windows\photocoldstorage.iss
; Installs per user (no administrator rights needed) unless the user picks "all users".

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef OutputName
  #define OutputName "photocoldstorage-setup"
#endif
#define Root "..\.."
#define Exe "PhotoColdStorage.exe"
#define Kind "PhotoColdStorage.Archive"

[Setup]
AppId={{B0C5B4D7-6C0E-4C0E-9B37-0F5D3C1B7A52}
AppName=Photo Cold Storage
AppVersion={#AppVersion}
AppVerName=Photo Cold Storage {#AppVersion}
AppPublisher=Vancete
AppPublisherURL=https://github.com/Vancete/PhotoColdStorage
AppSupportURL=https://github.com/Vancete/PhotoColdStorage/issues
AppUpdatesURL=https://github.com/Vancete/PhotoColdStorage/releases
DefaultDirName={autopf}\Photo Cold Storage
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#Root}\dist
OutputBaseFilename={#OutputName}
SetupIconFile={#Root}\app\assets\images\app.ico
UninstallDisplayIcon={app}\{#Exe}
UninstallDisplayName=Photo Cold Storage
Compression=lzma2/max
SolidCompression=yes
; Both programs include the same networks (67 MB): the dictionary is large enough to store them once.
LZMADictionarySize=131072
LZMAUseSeparateProcess=yes
WizardStyle=modern
ChangesAssociations=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"

[CustomMessages]
en.OpenArchives=Open .pcs archives with a double-click
de.OpenArchives=.pcs-Archive mit einem Doppelklick öffnen
fr.OpenArchives=Ouvrir les archives .pcs d’un double-clic
it.OpenArchives=Apri gli archivi .pcs con un doppio clic
es.OpenArchives=Abrir los archivos .pcs con doble clic
en.ExplorerMenu=Add to the right-click menu of folders and photos
de.ExplorerMenu=Zum Kontextmenü von Ordnern und Fotos hinzufügen
fr.ExplorerMenu=Ajouter au menu contextuel des dossiers et des photos
it.ExplorerMenu=Aggiungi al menu contestuale di cartelle e foto
es.ExplorerMenu=Añadir al menú contextual de las carpetas y las fotos
en.Kind=Photo Cold Storage archive
de.Kind=Photo Cold Storage-Archiv
fr.Kind=Archive Photo Cold Storage
it.Kind=Archivio Photo Cold Storage
es.Kind=Archivo de Photo Cold Storage

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "archives"; Description: "{cm:OpenArchives}"; GroupDescription: "Explorer:"
Name: "menu"; Description: "{cm:ExplorerMenu}"; GroupDescription: "Explorer:"

[Files]
Source: "{#Root}\dist\{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\dist\pcs-cli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\dist\THIRD-PARTY.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Root}\NOTICE"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Photo Cold Storage"; Filename: "{app}\{#Exe}"
Name: "{autodesktop}\Photo Cold Storage"; Filename: "{app}\{#Exe}"; Tasks: desktopicon

[Registry]
; HKCU or HKLM, per install mode. The app itself writes the icon and the right-click menu.
Root: HKA; Subkey: "Software\Classes\.pcs"; ValueType: string; ValueName: ""; ValueData: "{#Kind}"; Tasks: archives; Flags: uninsdeletevalue uninsdeletekeyifempty
Root: HKA; Subkey: "Software\Classes\{#Kind}"; ValueType: string; ValueName: ""; ValueData: "{cm:Kind}"; Tasks: archives; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\{#Kind}\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#Exe}"" ""%1"""; Tasks: archives

[Run]
Filename: "{app}\{#Exe}"; Parameters: "--add-icon"; Tasks: archives; Flags: runasoriginaluser runhidden
Filename: "{app}\{#Exe}"; Parameters: "--add-menu"; Tasks: menu; Flags: runasoriginaluser runhidden
Filename: "{app}\{#Exe}"; Description: "{cm:LaunchProgram,Photo Cold Storage}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\{#Exe}"; Parameters: "--remove-explorer"; RunOnceId: "Explorer"; Flags: runhidden
; The optional menu of Windows 11 is a package of its own, which the app installs from its settings.
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoLogo -NoProfile -NonInteractive -Command ""Get-AppxPackage PhotoColdStorage.Explorer | Remove-AppxPackage"""; RunOnceId: "Windows11"; Flags: runhidden
