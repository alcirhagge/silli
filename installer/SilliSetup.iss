#define MyAppName "Silli"
#define MyAppVersion "0.1.0"
#define MyAppExeName "silli.exe"

[Setup]
AppId={{7E7CFA0A-00DF-40AC-83D4-2147A827E746}}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName=silli 0.1.0 - Build 26
AppPublisher=Silli
AppPublisherURL=https://darkrevove.cloud/silli/
DefaultDirName={autopf}\Silli
DefaultGroupName=Silli
UninstallDisplayName=silli 0.1.0
SetupIconFile=..\silli\icones\silli.ico
UninstallDisplayIcon={app}\silli.exe
LicenseFile=payload\FFmpeg-LICENSE.txt
OutputDir=output
OutputBaseFilename=Silli-Setup-Windows-x64-Build26
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
WizardImageFile=wizard-grande.png
WizardSmallImageFile=wizard-pequena.png
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UsePreviousAppDir=yes
DisableProgramGroupPage=yes
VersionInfoVersion=0.1.0.26
VersionInfoCompany=Silli
VersionInfoDescription=Silli Windows x64 Installer
VersionInfoProductName=Silli
CloseApplications=yes
RestartApplications=yes
CloseApplicationsFilter=silli.exe

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "desktopicon"; Description: "Criar atalho na Área de Trabalho"; GroupDescription: "Atalhos:"; Flags: unchecked

[Files]
Source: "payload\silli.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\avcodec-62.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\avutil-60.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\swresample-6.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\swscale-9.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\vcruntime140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\vcruntime140_1.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\msvcp140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\LEIA-ME.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "payload\FFmpeg-LICENSE.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "payload\FFmpeg-BUILD.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "payload\FFmpeg-source-a35157abb9.tar.gz"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\silli\fontes\OFL.txt"; DestDir: "{app}\licenses"; DestName: "OpenSans-OFL.txt"; Flags: ignoreversion
Source: "payload\licenses\OpenH264-LICENSE.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "payload\licenses\Opus-LICENSE.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "payload\licenses\opus2-LICENSE.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "payload\licenses\libopus_sys-LICENSE.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "payload\licenses\ViGEmBus-LICENSE.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
; Driver do controle de Xbox virtual (modo gamer do celular). Instalador oficial e assinado
; (Nefarius Software Solutions e.U.), de github.com/nefarius/ViGEmBus/releases/tag/v1.22.0,
; SHA-256 89220A7865076B342892F98865F3499FB7C4CFD673159E89D352C360FD014C6A. Fica fora do git.
Source: "vigem\ViGEmBus_1.22.0_x64_x86_arm64.exe"; Flags: dontcopy

[InstallDelete]
; Remove the standalone FFmpeg binary shipped by older releases; current builds use the bundled libav DLLs.
Type: files; Name: "{app}\ffmpeg.exe"

[Icons]
Name: "{autoprograms}\Silli"; Filename: "{app}\silli.exe"; WorkingDir: "{app}"; Comment: "Acesso remoto Silli"
Name: "{autodesktop}\Silli"; Filename: "{app}\silli.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[UninstallRun]
Filename: "{app}\silli.exe"; Parameters: "servico-remover"; Flags: runhidden waituntilterminated skipifdoesntexist; RunOnceId: "RemoveSilliHostService"
Filename: "{sys}\sc.exe"; Parameters: "stop SilliHost"; Flags: runhidden waituntilterminated; RunOnceId: "StopSilliHostService"
Filename: "{sys}\sc.exe"; Parameters: "delete SilliHost"; Flags: runhidden waituntilterminated; RunOnceId: "DeleteSilliHostService"
Filename: "{sys}\schtasks.exe"; Parameters: "/End /TN Silli"; Flags: runhidden waituntilterminated; RunOnceId: "EndSilli"
Filename: "{sys}\schtasks.exe"; Parameters: "/Delete /TN Silli /F"; Flags: runhidden waituntilterminated; RunOnceId: "DeleteSilliTask"
Filename: "{app}\silli.exe"; Parameters: "firewall-remover"; Flags: runhidden waituntilterminated skipifdoesntexist; RunOnceId: "RemoveSilliNativeFirewall"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""Silli - entrada UDP"""; Flags: runhidden waituntilterminated; RunOnceId: "RemoveSilliNativeFirewallFallback"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=Silli"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveSilliLegacyFirewall"
Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; Parameters: "-NoProfile -NonInteractive -Command ""$target = [IO.Path]::GetFullPath('{app}\silli.exe'); Get-Process silli -ErrorAction SilentlyContinue | Where-Object -Property Path -EQ $target | Stop-Process -Force"""; Flags: runhidden waituntilterminated; RunOnceId: "StopSilliProcess"

[UninstallDelete]
Type: files; Name: "{app}\ffmpeg.exe"
Type: files; Name: "{app}\silli.exe.update-backup"

[Code]
#include "DiagnosticDetails.iss"

var
  BackupPath: String;
  BackupCriado: Boolean;
  ConfiguracaoOk: Boolean;

const
  VIGEM_SETUP = 'ViGEmBus_1.22.0_x64_x86_arm64.exe';

function ViGEmInstalado: Boolean;
begin
  Result := RegKeyExists(HKLM, 'SYSTEM\CurrentControlSet\Services\ViGEmBus');
end;

{ Modo gamer: sem o driver o silli funciona igual; o celular avisa que ele falta. }
procedure InstalaDriverDoControle;
var
  ResultCode: Integer;
begin
  if ViGEmInstalado then
  begin
    Log('ViGEmBus já instalado.');
    exit;
  end;
  WizardForm.StatusLabel.Caption := 'Instalando o driver do controle (modo gamer do celular)...';
  ExtractTemporaryFile(VIGEM_SETUP);
  if Exec(ExpandConstant('{tmp}\' + VIGEM_SETUP), '/exenoui /qn /norestart', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
    Log('ViGEmBus: instalador terminou com o código ' + IntToStr(ResultCode))
  else
    Log('ViGEmBus: o instalador não iniciou (' + SysErrorMessage(ResultCode) + ')');
end;

procedure RestauraVersaoAnterior;
var
  ResultCode: Integer;
begin
  if BackupCriado and FileExists(BackupPath) then
  begin
    DeleteFile(ExpandConstant('{app}\silli.exe'));
    if RenameFile(BackupPath, ExpandConstant('{app}\silli.exe')) then
    begin
      BackupCriado := False;
      Exec(ExpandConstant('{app}\silli.exe'), 'instalar', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, ResultCode);
    end;
  end;
end;

procedure DeinitializeSetup;
begin
  RestauraVersaoAnterior;
end;

function ReverteFalhaDeInstalacao: Boolean;
var
  ResultCode: Integer;
  UninstallerPath, UninstallerLogPath: String;
begin
  Result := False;
  if BackupCriado and FileExists(BackupPath) then
  begin
    RestauraVersaoAnterior;
    Result := FileExists(ExpandConstant('{app}\silli.exe'));
    exit;
  end;

  { Fresh install: run Inno's own uninstaller to remove files and registration. }
  UninstallerPath := ExpandConstant('{uninstallexe}');
  UninstallerLogPath := GetEnv('TEMP') + '\Silli-rollback-uninstall.log';
  if FileExists(UninstallerPath) and
     Exec(UninstallerPath,
       '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG="' + UninstallerLogPath + '"',
       '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
    Result := (ResultCode = 0);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Result := '';
  BackupCriado := False;
  BackupPath := ExpandConstant('{app}\silli.exe.update-backup');
  if FileExists(ExpandConstant('{app}\silli.exe')) then
  begin
    Exec(ExpandConstant('{app}\silli.exe'), 'servico-parar', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, ResultCode);
    if FileExists(BackupPath) and not DeleteFile(BackupPath) then
    begin
      Result := 'Não foi possível remover o backup antigo do aplicativo.';
      exit;
    end;
    if not CopyFile(ExpandConstant('{app}\silli.exe'), BackupPath, False) then
    begin
      Result := 'Não foi possível criar um backup da versão atual antes da atualização.';
      exit;
    end;
    BackupCriado := True;
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ResultCode: Integer;
  ErrorPath, WarningPath, FailureMessage: String;
begin
  if CurStep = ssPostInstall then
  begin
    ConfiguracaoOk := False;
    ErrorPath := GetEnv('TEMP') + '\Silli-install-error.txt';
    WarningPath := GetEnv('TEMP') + '\Silli-install-warning.txt';
    DeleteFile(ErrorPath);
    DeleteFile(WarningPath);
    FailureMessage := '';
    if not FileExists(ExpandConstant('{app}\silli.exe')) then
      FailureMessage := 'O Windows Defender ou outro antivírus removeu o executável durante a instalação.'
    else if not Exec(ExpandConstant('{app}\silli.exe'), 'instalar', ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, ResultCode) then
    begin
      FailureMessage := 'O Windows não conseguiu iniciar o Silli para concluir a configuração (erro ' + IntToStr(ResultCode) + ': ' + SysErrorMessage(ResultCode) + ').';
    end
    else if ResultCode <> 0 then
    begin
      FailureMessage := 'A configuração inicial do Silli retornou o código ' + IntToStr(ResultCode) + '.';
    end
    else
    begin
      ConfiguracaoOk := True;
      if FileExists(WarningPath) then
        MsgBox('O Silli foi instalado, mas um ou mais recursos precisam de atenção.' + DiagnosticDetails(WarningPath), mbInformation, MB_OK);
    end;

    if FailureMessage <> '' then
    begin
      ConfiguracaoOk := False;
      if ReverteFalhaDeInstalacao then
        FailureMessage := FailureMessage + #13#10#13#10 + 'A instalação incompleta foi desfeita.'
      else
        FailureMessage := FailureMessage + #13#10#13#10 + 'Não foi possível concluir a reversão automática. Log do desinstalador: ' + GetEnv('TEMP') + '\Silli-rollback-uninstall.log';
      MsgBox(FailureMessage + DiagnosticDetails(ErrorPath), mbError, MB_OK);
    end;

    if ConfiguracaoOk then
      InstalaDriverDoControle;

    if ConfiguracaoOk and BackupCriado and FileExists(BackupPath) then
    begin
      if DeleteFile(BackupPath) then BackupCriado := False;
    end;
  end;
end;

