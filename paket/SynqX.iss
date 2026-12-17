; Installer für SynqX (Inno Setup 6), früher „iPhoneSpiegel“
; Wird von paket-bauen.bat aufgerufen. Ergebnis: paket\Ausgabe\SynqX-Setup-1.6.0.exe

#define AppName "SynqX"
#define AppVersion "1.7.1"

[Setup]
AppId={{6C1E0B5A-3F2D-4E8B-9A41-1F0D7E2C5B93}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher=Emin
DefaultDirName={code:InstallDir}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
OutputDir=Ausgabe
OutputBaseFilename=SynqX-Setup-{#AppVersion}
SetupIconFile=..\crates\app\icon.ico
UninstallDisplayIcon={app}\SynqX.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
LicenseFile=dist\LICENSE.txt
CloseApplications=yes
; Update: gleiche AppId → neue Version ersetzt die alte. Einstellungen und gekoppelte iPhones
; bleiben erhalten (%APPDATA%\SynqX; die App übernimmt beim ersten Start %APPDATA%\iPhoneSpiegel).
; Ordner: bisheriger Installationsort, außer er heißt noch „iPhoneSpiegel“ – dann zieht die App
; nach „…\SynqX“ um und der alte Ordner wird entfernt (siehe InstallDir und OldInstallWeg).
UsePreviousAppDir=no
; Startmenü-Ordner nicht vom alten Namen übernehmen
UsePreviousGroup=no
UsePreviousTasks=yes
AppVerName={#AppName} {#AppVersion}
VersionInfoVersion={#AppVersion}

[Languages]
; Sprache des Setups wird automatisch nach der Windows-Sprache gewählt; die App übernimmt sie (sprache.txt)
; Koreanisch zuerst: passt keine Sprache genau (z. B. englisches Windows), wird Koreanisch gewählt.
Name: "ko"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
ko.DesktopIcon=바탕 화면에 바로 가기 만들기
de.DesktopIcon=Verknüpfung auf dem Desktop anlegen
en.DesktopIcon=Create a desktop shortcut
ko.Extra=추가:
de.Extra=Zusätzlich:
en.Extra=Additional:
ko.Uninstall={#AppName} 제거
de.Uninstall={#AppName} deinstallieren
en.Uninstall=Uninstall {#AppName}
ko.StartNow=지금 {#AppName} 시작
de.StartNow={#AppName} jetzt starten
en.StartNow=Start {#AppName} now

[Tasks]
Name: "desktopicon"; Description: "{cm:DesktopIcon}"; GroupDescription: "{cm:Extra}"

[InstallDelete]
; alte Programmdateien entfernen, damit keine veralteten DLLs liegen bleiben
Type: files; Name: "{app}\*.dll"
; Verknüpfungen aus der Zeit vor der Umbenennung (iPhoneSpiegel)
Type: filesandordirs; Name: "{autoprograms}\iPhoneSpiegel"
Type: files; Name: "{autodesktop}\iPhoneSpiegel.lnk"
Type: files; Name: "{commondesktop}\iPhoneSpiegel.lnk"

[Files]
Source: "dist\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\SynqX.exe"
Name: "{group}\{cm:Uninstall}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\SynqX.exe"; Tasks: desktopicon

[Run]
; Firewall: AirPlay-Empfang nur im privaten Heimnetz erlauben (nicht in öffentlichen Netzen)
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""iPhoneSpiegel AirPlay"""; Flags: runhidden
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""iPhoneSpiegel Android"""; Flags: runhidden
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""SynqX AirPlay"""; Flags: runhidden
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""SynqX Android"""; Flags: runhidden
; alte Regeln für die Programme entfernen, auch Blockier-Regeln von einer weggeklickten Windows-Nachfrage
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=all program=""{app}\airplay-bridge.exe"""; Flags: runhidden
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=all program=""{app}\SynqX.exe"""; Flags: runhidden
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""SynqX AirPlay"" dir=in action=allow program=""{app}\airplay-bridge.exe"" enable=yes profile=private"; Flags: runhidden
; Android kabellos: adb sucht Handys per mDNS im WLAN (nur privates Netz)
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=all program=""{app}\android\adb.exe"""; Flags: runhidden
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall add rule name=""SynqX Android"" dir=in action=allow program=""{app}\android\adb.exe"" enable=yes profile=private"; Flags: runhidden
Filename: "{app}\SynqX.exe"; Description: "{cm:StartNow}"; Flags: nowait postinstall skipifsilent
; automatisches Update aus der App (still): danach die App wieder starten
Filename: "{app}\SynqX.exe"; Flags: nowait runasoriginaluser; Check: WizardSilent

[UninstallDelete]
Type: files; Name: "{app}\sprache.txt"

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im airplay-bridge.exe"; Flags: runhidden; RunOnceId: "KillBridge"
Filename: "{app}\android\adb.exe"; Parameters: "kill-server"; Flags: runhidden skipifdoesntexist; RunOnceId: "KillAdb"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""SynqX AirPlay"""; Flags: runhidden; RunOnceId: "DelFirewall"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=""SynqX Android"""; Flags: runhidden; RunOnceId: "DelFirewallAndroid"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=all program=""{app}\airplay-bridge.exe"""; Flags: runhidden; RunOnceId: "DelFirewallProg"
Filename: "{sys}\netsh.exe"; Parameters: "advfirewall firewall delete rule name=all program=""{app}\android\adb.exe"""; Flags: runhidden; RunOnceId: "DelFirewallAdb"

[Messages]
ko.FinishedLabel=SynqX가 설치되었습니다.%n%niPhone 연결 방법:%n1. iPhone과 PC를 같은 Wi-Fi(홈 네트워크)에 연결합니다.%n2. iPhone에서: 제어 센터 → 화면 미러링 → SynqX.%n3. 앱 창에 표시되는 PIN을 입력합니다.%n%n중요: PC의 네트워크가 Windows에서 ‘개인’으로 설정되어 있어야 합니다.
en.FinishedLabel=SynqX is installed.%n%nHow to connect your iPhone:%n1. iPhone and PC on the same Wi-Fi/home network.%n2. On the iPhone: Control Center → Screen Mirroring → SynqX.%n3. Enter the PIN shown in the app window.%n%nImportant: the PC's network must be set to "Private" in Windows.
de.FinishedLabel=SynqX ist installiert.%n%nSo verbindest du dein iPhone:%n1. iPhone und PC im selben WLAN/Heimnetz.%n2. Am iPhone: Kontrollzentrum → Bildschirmsynchronisierung → SynqX.%n3. Die PIN aus dem App-Fenster eingeben.%n%nWichtig: Das Netzwerk am PC muss in Windows als „Privat“ eingestellt sein.

[Code]
// Sprache des Setups für die App merken (die App liest {app}\sprache.txt, solange im Menü „Automatisch“ gewählt ist)
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    SaveStringToFile(ExpandConstant('{app}\sprache.txt'), ActiveLanguage, False);
end;

// Umbenennung: Installation aus der Zeit als „iPhoneSpiegel“ (z. B. C:\Program Files\iPhoneSpiegel)
// entfernen, die neue Version landet in …\SynqX. Einstellungen in %APPDATA% bleiben unberührt.
function PreviousDir(): String;
begin
  Result := '';
  if not RegQueryStringValue(HKLM64, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6C1E0B5A-3F2D-4E8B-9A41-1F0D7E2C5B93}_is1', 'InstallLocation', Result) then
    Result := '';
  Result := RemoveBackslash(Result);
end;

function InstallDir(Param: String): String;
begin
  Result := PreviousDir();
  if (Result = '') or (Pos('iphonespiegel', Lowercase(Result)) > 0) then
    Result := ExpandConstant('{autopf}\{#AppName}');
end;

procedure OldInstallWeg();
var
  Old: String;
  Code: Integer;
begin
  Old := PreviousDir();
  if (Old = '') or (Pos('iphonespiegel', Lowercase(Old)) = 0) then
    exit;
  if CompareText(Old, RemoveBackslash(ExpandConstant('{app}'))) = 0 then
    exit;
  if FileExists(Old + '\android\adb.exe') then
    Exec(Old + '\android\adb.exe', 'kill-server', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Sleep(300);
  DelTree(Old, True, True, True);
end;

// Vor dem Installieren laufende App und AirPlay-Dienst beenden (z. B. beim Update)
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im SynqX.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im iPhoneSpiegel.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/f /im airplay-bridge.exe', '', SW_HIDE, ewWaitUntilTerminated, Code);
  // ADB-Dienst der App beenden, sonst kann adb.exe nicht ersetzt werden
  if FileExists(ExpandConstant('{app}\android\adb.exe')) then
    Exec(ExpandConstant('{app}\android\adb.exe'), 'kill-server', '', SW_HIDE, ewWaitUntilTerminated, Code);
  OldInstallWeg();
  Sleep(300);
  Result := '';
end;
