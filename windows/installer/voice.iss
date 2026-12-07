; Встановлювач Voice для Windows (Inno Setup 6). Ставить для поточного користувача, без прав адміністратора:
; %LOCALAPPDATA%\Programs\Voice. Дані (історія, ключ, налаштування) — у %APPDATA%\Voice і при видаленні лишаються.
; Сторінка «Ключ AssemblyAI»: без робочого ключа далі не пускає (ключ перевіряється через WinHTTP), після встановлення
; ключ записується в %APPDATA%\Voice\keys.txt. Якщо ключ уже є (оновлення) чи встановлення тихе — сторінки немає.
; Оновлення з самого Voice: Voice.exe запускає цей встановлювач з /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /UPDATE=1
; і закривається; встановлювач ставить нову версію, автозапуск не чіпає і сам запускає Voice знову.
; Файл — UTF-8 з BOM (так Inno Setup точно читає українські й російські тексти).
;   iscc /DVersion=1.2.0 installer\voice.iss   → dist\Voice-Windows-Setup.exe
#ifndef Version
  #define Version "0.0.0"
#endif

[Setup]
AppId={{6F1C2D8E-4B7A-4E2F-9C1D-8A3B5E7F9D21}
AppName=Voice
AppVersion={#Version}
AppVerName=Voice {#Version}
AppPublisher=Voice
DefaultDirName={localappdata}\Programs\Voice
DefaultGroupName=Voice
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=Voice-Windows-Setup
SetupIconFile=..\app\assets\voice.ico
UninstallDisplayIcon={app}\Voice.exe
UninstallDisplayName=Voice
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=force
RestartApplications=no

[Languages]
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[CustomMessages]
uk.AutoStart=Запускати Voice разом із Windows
en.AutoStart=Start Voice with Windows
ru.AutoStart=Запускать Voice вместе с Windows
uk.RunVoice=Запустити Voice
en.RunVoice=Start Voice
ru.RunVoice=Запустить Voice
; сторінка ключа
uk.KeyTitle=Ключ AssemblyAI
en.KeyTitle=AssemblyAI key
ru.KeyTitle=Ключ AssemblyAI
uk.KeyDesc=Voice розпізнає голос через AssemblyAI. Потрібен безкоштовний ключ.
en.KeyDesc=Voice turns speech into text with AssemblyAI. You need a free key.
ru.KeyDesc=Voice распознаёт голос через AssemblyAI. Нужен бесплатный ключ.
uk.KeyText=Зареєструйся на AssemblyAI і скопіюй ключ на сторінці API Keys.
en.KeyText=Sign up at AssemblyAI and copy your key on the API Keys page.
ru.KeyText=Зарегистрируйся на AssemblyAI и скопируй ключ на странице API Keys.
uk.KeySignup=Відкрити сайт
en.KeySignup=Open site
ru.KeySignup=Открыть сайт
uk.KeyApiKeys=Відкрити API Keys
en.KeyApiKeys=Open API Keys
ru.KeyApiKeys=Открыть API Keys
uk.KeyLabel=Встав ключ сюди:
en.KeyLabel=Paste the key here:
ru.KeyLabel=Вставь ключ сюда:
uk.KeyEmpty=Встав ключ AssemblyAI.
en.KeyEmpty=Paste your AssemblyAI key.
ru.KeyEmpty=Вставь ключ AssemblyAI.
uk.KeyRejected=Ключ не підходить. Перевір, чи скопійовано повністю.
en.KeyRejected=The key doesn't work. Check that you copied all of it.
ru.KeyRejected=Ключ не подходит. Проверь, скопирован ли он полностью.
uk.KeyOffline=Немає зв'язку. Перевір інтернет.
en.KeyOffline=No connection. Check your internet.
ru.KeyOffline=Нет связи. Проверь интернет.

[Tasks]
Name: "autostart"; Description: "{cm:AutoStart}"

[Files]
Source: "..\target\release\voice.exe"; DestDir: "{app}"; DestName: "Voice.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Voice"; Filename: "{app}\Voice.exe"

[Registry]
; під час тихого оновлення не чіпати: автозапуск міг бути вимкнений у самому Voice
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Voice"; ValueData: """{app}\Voice.exe"""; Flags: uninsdeletevalue; Tasks: autostart; Check: not IsUpdate

[Run]
Filename: "{app}\Voice.exe"; Description: "{cm:RunVoice}"; Flags: nowait postinstall skipifsilent
; тихе оновлення з Voice — запустити нову версію
Filename: "{app}\Voice.exe"; Flags: nowait; Check: IsUpdate

[UninstallRun]
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM Voice.exe"; Flags: runhidden; RunOnceId: "StopVoice"

[Code]
const
  SignupUrl = 'https://www.assemblyai.com/dashboard/signup';
  ApiKeysUrl = 'https://www.assemblyai.com/dashboard/api-keys';
  CheckUrl = 'https://api.assemblyai.com/v2/transcript?limit=1';

var
  KeyPage: TInputQueryWizardPage;
  CheckedKey: String;

{ Тихе оновлення з самого Voice (/UPDATE=1) }
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:UPDATE|0}') = '1';
end;

{ %APPDATA%\Voice\keys.txt — там, де його шукає Voice }
function KeysFile: String;
begin
  Result := ExpandConstant('{userappdata}\Voice\keys.txt');
end;

{ У keys.txt уже є ключ (непорожній рядок) — це оновлення, сторінка не потрібна }
function HasKey: Boolean;
var
  Lines: TArrayOfString;
  I: Integer;
begin
  Result := False;
  if LoadStringsFromFile(KeysFile, Lines) then
    for I := 0 to GetArrayLength(Lines) - 1 do
      if Trim(Lines[I]) <> '' then
      begin
        Result := True;
        Exit;
      end;
end;

procedure OpenUrl(const Url: String);
var
  ErrorCode: Integer;
begin
  ShellExec('open', Url, '', '', SW_SHOWNORMAL, ewNoWait, ErrorCode);
end;

procedure SignupClick(Sender: TObject);
begin
  OpenUrl(SignupUrl);
end;

procedure ApiKeysClick(Sender: TObject);
begin
  OpenUrl(ApiKeysUrl);
end;

{ Ключ без пробілів і переносів (так само чистить його Voice) }
function CleanKey(const S: String): String;
var
  I: Integer;
begin
  Result := '';
  for I := 1 to Length(S) do
    if Ord(S[I]) > 32 then
      Result := Result + S[I];
end;

{ Чи приймає AssemblyAI ключ: 1 — так (200), 0 — ні (401/403), -1 — не з'ясували (немає зв'язку, інша відповідь) }
function CheckKey(const Key: String): Integer;
var
  Http: Variant;
  Status: Integer;
begin
  Result := -1;
  try
    Http := CreateOleObject('WinHttp.WinHttpRequest.5.1');
    Http.SetTimeouts(10000, 10000, 10000, 10000);
    Http.Open('GET', CheckUrl, False);
    Http.SetRequestHeader('authorization', Key);
    Http.Send('');
    Status := Http.Status;
    if Status = 200 then
      Result := 1
    else if (Status = 401) or (Status = 403) then
      Result := 0;
  except
    Result := -1;
  end;
end;

procedure InitializeWizard;
var
  SignupButton, ApiKeysButton: TNewButton;
  Y: Integer;
begin
  KeyPage := CreateInputQueryPage(wpWelcome, CustomMessage('KeyTitle'), CustomMessage('KeyDesc'), CustomMessage('KeyText'));
  KeyPage.Add(CustomMessage('KeyLabel'), True);

  Y := KeyPage.SubCaptionLabel.Top + KeyPage.SubCaptionLabel.Height + ScaleY(12);
  SignupButton := TNewButton.Create(KeyPage);
  SignupButton.Parent := KeyPage.Surface;
  SignupButton.Caption := CustomMessage('KeySignup');
  SignupButton.Left := 0;
  SignupButton.Top := Y;
  SignupButton.Width := ScaleX(170);
  SignupButton.Height := ScaleY(25);
  SignupButton.OnClick := @SignupClick;

  ApiKeysButton := TNewButton.Create(KeyPage);
  ApiKeysButton.Parent := KeyPage.Surface;
  ApiKeysButton.Caption := CustomMessage('KeyApiKeys');
  ApiKeysButton.Left := SignupButton.Left + SignupButton.Width + ScaleX(10);
  ApiKeysButton.Top := Y;
  ApiKeysButton.Width := ScaleX(170);
  ApiKeysButton.Height := ScaleY(25);
  ApiKeysButton.OnClick := @ApiKeysClick;

  { поле — під кнопками }
  Y := Y + SignupButton.Height + ScaleY(18);
  KeyPage.PromptLabels[0].Top := Y;
  KeyPage.Edits[0].Top := Y + KeyPage.PromptLabels[0].Height + ScaleY(6);
end;

{ Сторінки ключа немає, якщо ключ уже є (оновлення) або встановлення тихе }
function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := False;
  if (KeyPage <> nil) and (PageID = KeyPage.ID) then
    Result := WizardSilent or HasKey;
end;

{ «Далі» на сторінці ключа — лише з ключем, який AssemblyAI прийняв }
function NextButtonClick(CurPageID: Integer): Boolean;
var
  Key: String;
  Status: Integer;
begin
  Result := True;
  if (KeyPage = nil) or (CurPageID <> KeyPage.ID) then
    Exit;
  Key := CleanKey(KeyPage.Values[0]);
  if Key = '' then
  begin
    MsgBox(CustomMessage('KeyEmpty'), mbError, MB_OK);
    Result := False;
    Exit;
  end;
  WizardForm.NextButton.Enabled := False;
  try
    Status := CheckKey(Key);
  finally
    WizardForm.NextButton.Enabled := True;
  end;
  if Status = 1 then
    CheckedKey := Key
  else
  begin
    if Status = 0 then
      MsgBox(CustomMessage('KeyRejected'), mbError, MB_OK)
    else
      MsgBox(CustomMessage('KeyOffline'), mbError, MB_OK);
    Result := False;
  end;
end;

{ Після встановлення — ключ у %APPDATA%\Voice\keys.txt (тека створюється) }
procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and (CheckedKey <> '') then
  begin
    ForceDirectories(ExpandConstant('{userappdata}\Voice'));
    SaveStringToFile(KeysFile, CheckedKey + #13#10, False);
  end;
end;
