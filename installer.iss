; Instalador do Volumen (antes Lumen Stream) (Inno Setup 6).
; Compilado no CI de release com: ISCC /DAppVersion=<versão> installer.iss
; A versão vem de fora (tag do git) para nunca divergir do Cargo.toml.

#ifndef AppVersion
  #define AppVersion "0.0.0-dev"
#endif

[Setup]
; AppId identifica o app para o Windows entre versões — NUNCA mude, ou
; atualizações passam a instalar em duplicidade em vez de substituir.
AppId={{6B75A2E3-3277-4E90-8579-6311907612F4}
AppName=Volumen
AppVersion={#AppVersion}
AppPublisher=Lumen Connection
AppPublisherURL=https://github.com/Lumen-Connection/lumen-stream
AppSupportURL=https://github.com/Lumen-Connection/lumen-stream/issues
; Instalação por usuário (sem pedir admin/UAC): {autopf} resolve para
; %LocalAppData%\Programs, o mesmo modelo do VS Code/Discord.
PrivilegesRequired=lowest
; Só vale para instalação nova: quem atualiza fica na pasta em que já está.
DefaultDirName={autopf}\Volumen
DisableProgramGroupPage=yes
OutputDir=dist
OutputBaseFilename=Volumen-Setup-{#AppVersion}
SetupIconFile=assets\Volumen.ico
UninstallDisplayIcon={app}\lumen-stream.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

; Atalhos com o nome antigo, para não sobrarem dois. O da área de trabalho volta
; com o nome novo se a pessoa o tinha escolhido.
[InstallDelete]
Type: files; Name: "{autoprograms}\Lumen Stream.lnk"
Type: files; Name: "{autodesktop}\Lumen Stream.lnk"

[Files]
Source: "target\release\lumen-stream.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Volumen"; Filename: "{app}\lumen-stream.exe"
Name: "{autodesktop}\Volumen"; Filename: "{app}\lumen-stream.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\lumen-stream.exe"; Description: "{cm:LaunchProgram,Volumen}"; Flags: nowait postinstall skipifsilent
; Autoatualizador: o app roda o instalador com /SILENT ... /RELAUNCH. No modo
; silencioso a entrada acima é pulada, então esta reabre o app no fim.
Filename: "{app}\lumen-stream.exe"; Flags: nowait; Check: ShouldRelaunch

[Code]
function ShouldRelaunch: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/RELAUNCH') = 0 then
      Result := True;
end;
