; Instalador do Sondar (Inno Setup 6). Montado por scripts/montar.ps1.
; Adaptado do Entrelinhas (MIT, veja NOTICE).

#ifndef AppVersion
  #error Informe a versão com /DAppVersion
#endif

; Só o nome visível mudou. O AppId, o executável e a pasta de dados seguem os antigos, para atualizar por cima.
#define AppName "Sondar"
#define AppId "MeuCRM"
#define AppExeName "meu-crm.exe"
#define Trava "Local\MeuCRMAberto"
#define WebView2ClientGuid "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
#define WebView2BootstrapperURL "https://go.microsoft.com/fwlink/p/?LinkId=2124703"

[Setup]
AppId={{B5B0B0D3-6A0E-4B63-9C39-0E5C2C5B7A41}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Luis Henrique
DefaultDirName={autopf}\{#AppName}
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
PrivilegesRequired=lowest
OutputDir=saida
OutputBaseFilename=Sondar-{#AppVersion}-instalador
SetupIconFile=..\app\assets\icone.ico
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern dynamic
CloseApplications=no
VersionInfoVersion={#AppVersion}.0

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "..\app\target\release\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\app\voz\*"; DestDir: "{app}\voz"; Excludes: "pronto.txt"; Flags: ignoreversion recursesubdirs
Source: "..\NOTICE"; DestDir: "{app}"; DestName: "NOTICE.txt"; Flags: ignoreversion
Source: "..\app\target\licencas\*"; DestDir: "{app}"; Flags: ignoreversion

; Atalhos de quando o app se chamava Meu CRM.
[InstallDelete]
Type: files; Name: "{autoprograms}\Meu CRM.lnk"
Type: files; Name: "{autodesktop}\Meu CRM.lnk"

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[Code]
{ Pede para o app sair e espera ele gravar o que falta. O processo nunca é morto à força. }
function FecharApp(): Boolean;
var
  Codigo, Espera: Integer;
begin
  Espera := 0;
  if CheckForMutexes('{#Trava}') then
    Exec(ExpandConstant('{app}\{#AppExeName}'), '--sair', '', SW_HIDE, ewWaitUntilTerminated, Codigo);
  while CheckForMutexes('{#Trava}') and (Espera < 20000) do
  begin
    Sleep(250);
    Espera := Espera + 250;
  end;
  Result := not CheckForMutexes('{#Trava}');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not FecharApp() then
    Result := 'O {#AppName} está aberto. Feche pelo menu do ícone perto do relógio, em Sair, e tente de novo.';
end;

function IsWebView2Installed(): Boolean;
var
  Version: String;
begin
  Result := False;
  if RegQueryStringValue(HKEY_LOCAL_MACHINE, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{#WebView2ClientGuid}', 'pv', Version) and (Version <> '') and (Version <> '0.0.0.0') then
  begin
    Result := True;
    Exit;
  end;
  if RegQueryStringValue(HKEY_LOCAL_MACHINE, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{#WebView2ClientGuid}', 'pv', Version) and (Version <> '') and (Version <> '0.0.0.0') then
  begin
    Result := True;
    Exit;
  end;
  if RegQueryStringValue(HKEY_CURRENT_USER, 'Software\Microsoft\EdgeUpdate\Clients\{#WebView2ClientGuid}', 'pv', Version) and (Version <> '') and (Version <> '0.0.0.0') then
  begin
    Result := True;
    Exit;
  end;
end;

procedure ShowWebView2ManualHint();
begin
  if not WizardSilent then
  begin
    MsgBox(
      'O {#AppName} precisa do Microsoft Edge WebView2 Runtime, que não pôde ser instalado sozinho.' + #13#10 + #13#10 +
      'Se o {#AppName} não abrir, instale o WebView2 em https://developer.microsoft.com/microsoft-edge/webview2/ e tente de novo.',
      mbInformation, MB_OK
    );
  end;
end;

procedure EnsureWebView2Runtime();
var
  BootstrapperPath: String;
  ResultCode: Integer;
  InstalledOk: Boolean;
begin
  if IsWebView2Installed() then
    Exit;

  InstalledOk := False;
  Log('Microsoft Edge WebView2 Runtime not detected; downloading Evergreen Bootstrapper...');
  WizardForm.StatusLabel.Caption := 'Instalando o Microsoft Edge WebView2 Runtime...';
  try
    DownloadTemporaryFile('{#WebView2BootstrapperURL}', 'MicrosoftEdgeWebview2Setup.exe', '', nil);
    BootstrapperPath := ExpandConstant('{tmp}\MicrosoftEdgeWebview2Setup.exe');
    if FileExists(BootstrapperPath) then
    begin
      if Exec(BootstrapperPath, '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
      begin
        if (ResultCode = 0) or IsWebView2Installed() then
          InstalledOk := True
        else
          Log(Format('WebView2 bootstrapper exited with code %d', [ResultCode]));
      end
      else
      begin
        Log(Format('Failed to launch WebView2 bootstrapper (error %d)', [ResultCode]));
      end;
    end;
  except
    Log('Could not download WebView2 Runtime automatically: ' + GetExceptionMessage);
  end;

  if not InstalledOk then
    ShowWebView2ManualHint();
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
  begin
    EnsureWebView2Runtime();
  end;
end;

function InitializeUninstall(): Boolean;
begin
  Result := FecharApp();
  if (not Result) and (not UninstallSilent()) then
    MsgBox('O {#AppName} está aberto. Feche pelo menu do ícone perto do relógio, em Sair, e tente de novo.', mbError, MB_OK);
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  { Os dados da pessoa ficam onde estão. }
  if (CurUninstallStep = usPostUninstall) and (not UninstallSilent()) then
    MsgBox('Seus dados não foram apagados. Eles continuam em:' + #13#10 + ExpandConstant('{localappdata}\{#AppId}'), mbInformation, MB_OK);
end;
