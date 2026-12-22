; HorloSync - script Inno Setup 7.1
; (c) S.BAILLEUL - Dec 2026 - Freeware
#define Nom "HorloSync"
#define Version "1.0.6"
#define Auteur "S.BAILLEUL"
#define Exe "HorloSync.exe"

[Setup]
AppId={{8C1E6A52-3D0B-4F7E-9B64-2A7D51C0E9F3}
AppName={#Nom}
AppVersion={#Version}
AppVerName={#Nom} {#Version}
AppPublisher={#Auteur}
AppCopyright=© S.BAILLEUL - Dec 2026 - Freeware
VersionInfoVersion={#Version}
; 6.2 = Windows Server 2012. Couvre Windows 10, 11 et Server 2012 à 2025.
MinVersion=6.2
SetupArchitecture=x64
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
DefaultDirName={autopf}\{#Nom}
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
OutputDir=..\livraison
OutputBaseFilename=HorloSync-Setup
SetupIconFile=..\res\horlosync.ico
UninstallDisplayIcon={app}\{#Exe}
UninstallDisplayName={#Nom}
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
CloseApplications=no
RestartApplications=no

[Languages]
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"

[Files]
Source: "..\livraison\{#Exe}"; DestDir: "{app}"; Flags: ignoreversion
; Ecran de demarrage, en trois tailles selon l'echelle d'affichage
Source: "splash-100.bmp"; Flags: dontcopy
Source: "splash-150.bmp"; Flags: dontcopy
Source: "splash-200.bmp"; Flags: dontcopy

[Icons]
Name: "{autoprograms}\{#Nom}"; Filename: "{app}\{#Exe}"; Comment: "Synchronisation de l'heure du PC"

[Run]
Filename: "{app}\{#Exe}"; Description: "Ouvrir HorloSync"; Flags: nowait postinstall skipifsilent runasoriginaluser

[UninstallDelete]
Type: filesandordirs; Name: "{commonappdata}\{#Nom}"

[Code]
// Écran de démarrage : 2,5 secondes, jamais en installation silencieuse.
procedure MontrerSplash;
var
  F: TSetupForm;
  Image: TBitmapImage;
  Version: TLabel;
  Rail, Barre: TPanel;
  Nom: String;
  I: Integer;
begin
#if Ver >= EncodeVer(6, 6, 0)
  F := CreateCustomForm(480, 270, True, True);
#else
  F := CreateCustomForm;
  F.SizeAndCenterOnShow := False;
  F.ClientWidth := ScaleX(480);
  F.ClientHeight := ScaleY(270);
#endif
  try
    F.BorderStyle := bsNone;
    F.ClientWidth := ScaleX(480);
    F.ClientHeight := ScaleY(270);
    F.Position := poScreenCenter;
    F.Color := $00331B0F;

    if ScaleX(100) <= 100 then
      Nom := 'splash-100.bmp'
    else if ScaleX(100) <= 150 then
      Nom := 'splash-150.bmp'
    else
      Nom := 'splash-200.bmp';
    ExtractTemporaryFile(Nom);

    Image := TBitmapImage.Create(F);
    Image.Parent := F;
    Image.SetBounds(0, 0, F.ClientWidth, F.ClientHeight);
    Image.Stretch := True;
    Image.Bitmap.LoadFromFile(ExpandConstant('{tmp}\') + Nom);

    Version := TLabel.Create(F);
    Version.Parent := F;
    Version.Transparent := True;
    Version.Font.Name := 'Segoe UI';
    Version.Font.Size := 9;
    Version.Font.Color := $00D3B6A9;
    Version.Caption := 'Version {#Version}';
    Version.Left := F.ClientWidth - Version.Width - ScaleX(24);
    Version.Top := ScaleY(238);

    Rail := TPanel.Create(F);
    Rail.Parent := F;
    Rail.BevelOuter := bvNone;
    Rail.ParentBackground := False;
    Rail.Color := $00693D2A;
    Rail.SetBounds(ScaleX(192), ScaleY(168), ScaleX(240), ScaleY(4));

    Barre := TPanel.Create(F);
    Barre.Parent := Rail;
    Barre.BevelOuter := bvNone;
    Barre.ParentBackground := False;
    Barre.Color := $003BA9F2;
    Barre.SetBounds(0, 0, 0, Rail.Height);

    F.Show;
    F.BringToFront;
    for I := 1 to 50 do
    begin
      Barre.Width := (Rail.Width * I) div 50;
      F.Update;
      Sleep(50);
    end;
    F.Hide;
  finally
    F.Free;
  end;
end;

procedure InitializeWizard;
begin
  if not WizardSilent then
    try
      MontrerSplash;
    except
      // Purement décoratif : un souci d'affichage ne doit jamais bloquer l'installation.
      Log('Splash : ' + GetExceptionMessage);
    end;
end;

procedure FermerTout(const Exe: String);
var
  Code: Integer;
begin
  // Le service d'abord, sinon il relancerait l'icône (protection anti-Quitter).
  if FileExists(Exe) then
    Exec(Exe, '--arreter-service', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#Exe}', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(800);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  FermerTout(ExpandConstant('{app}\{#Exe}'));
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
  Detail: String;
begin
  if CurStep = ssPostInstall then
  begin
    if not Exec(ExpandConstant('{app}\{#Exe}'), '--installer-service', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    begin
      Detail := '';
      RegQueryStringValue(HKLM64, 'SOFTWARE\HorloSync', 'DerniereErreur', Detail);
      SuppressibleMsgBox('Le service HorloSync n''a pas pu être mis en place.' + #13#10#13#10 + Detail + #13#10#13#10 +
        'L''heure ne sera pas synchronisée tant que ce point n''est pas réglé.', mbError, MB_OK, IDOK);
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Code: Integer;
begin
  if CurUninstallStep = usUninstall then
  begin
    Exec(ExpandConstant('{app}\{#Exe}'), '--desinstaller-service', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM {#Exe}', '', SW_HIDE, ewWaitUntilTerminated, Code);
    Sleep(800);
    RegDeleteKeyIncludingSubkeys(HKLM64, 'SOFTWARE\HorloSync');
  end;
end;
