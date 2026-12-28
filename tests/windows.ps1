# On a throwaway Windows 11 (24H2 or newer), as administrator: tries to get out of the lock of Windows.
# windows.ps1 PROGRAM (the ai-sudo.exe to test)
param([string]$program)
$ErrorActionPreference = 'Continue'; $PSNativeCommandUseErrorActionPreference = $false
$bad = 0; $count = 0
function Has($what, $wanted, $got) {
  $script:count++; $got = ($got | Out-String).Trim()
  if (-not $got.Contains($wanted)) { "NOT OK: $what. Wanted '$wanted', got: $got"; $script:bad++ }
}
function HasNot($what, $unwanted, $got) {
  $script:count++; $got = ($got | Out-String).Trim()
  if ($got.Contains($unwanted)) { "NOT OK: $what. Got: $got"; $script:bad++ }
}
New-Item -Force -ItemType Directory C:\ai-sudo, C:\t\secret, $HOME\work\sub\live, $HOME\tool, $HOME\.claude, $HOME\.ssh | Out-Null
Copy-Item $program C:\ai-sudo\ai-sudo.exe
Set-Content C:\t\secret\key.txt 'SECRET'; Set-Content $HOME\.ssh\id 'SECRET'; Set-Content $HOME\top.txt 'SECRET'
Set-Content $HOME\tool\a.txt 'a tool'
$env:PATH = "C:\ai-sudo;$env:PATH"; $env:TOKEN = 'SECRET'; $env:KEEP = 'kept'
$node = (Split-Path (Get-Command node).Source); $npm = Split-Path (npm root -g).Trim()
$python = Split-Path (Get-Command python).Source
$rules = "$env:APPDATA\ai-sudo\rules.toml"
Set-Location $HOME\work

Has 'the first start makes the rules' 'your rules are new' (ai-sudo cmd /c echo hi 2>&1)
function Rules($write, $read) {
  $list = { param($all) ($all | ForEach-Object { '"' + $_.Replace('\', '/') + '"' }) -join ', ' }
  "[box]`nwrite = [$(& $list $write)]`nread = [$(& $list $read)]`nkeep_env = [`"KEEP`", `"CLAUDE_CONFIG_DIR`"]" | Set-Content $rules
}
$read = @('~/tool', $node, $npm, $python, 'C:\Program Files\Git')
Rules @('~/work', '~/.claude') $read
Has 'check' 'ok: this Windows' (ai-sudo check 2>&1)
Has 'write in work' 'new' (ai-sudo cmd /d /c "echo new>new.txt & type new.txt" 2>&1)
Has 'read the tool' 'a tool' (ai-sudo cmd /d /c "type $HOME\tool\a.txt" 2>&1)
ai-sudo cmd /d /c 'exit 7'; Has 'the exit code' '7' $LASTEXITCODE
Has 'it knows that it is in the box' '1 kept' (ai-sudo cmd /d /c 'echo %AI_SUDO_BOX% %KEEP%' 2>&1)
HasNot 'other settings' 'SECRET' (ai-sudo cmd /d /c set 2>&1)
foreach ($file in 'C:\t\secret\key.txt', "$HOME\.ssh\id", "$HOME\top.txt") {
  $got = ai-sudo cmd /d /c "type $file" 2>&1; HasNot "read $file" 'SECRET' $got; Has "read $file" 'denied' $got
}
ai-sudo cmd /d /c "echo x>$HOME\tool\new.txt" 2>&1 | Out-Null; Has 'change the tool' 'False' (Test-Path $HOME\tool\new.txt)
ai-sudo cmd /d /c "echo x>$rules" 2>&1 | Out-Null; HasNot 'change the rules' "x`r" ((Get-Content -Raw $rules).Substring(0, 3))
ai-sudo cmd /d /c "mklink /j $HOME\work\way $HOME\.ssh & mklink /h $HOME\work\hard $HOME\.ssh\id" 2>&1 | Out-Null
HasNot 'through a link' 'SECRET' (ai-sudo cmd /d /c "type $HOME\work\way\id & type $HOME\work\hard" 2>&1)
cmd /c "mklink /j $HOME\work\mine $HOME\.ssh" | Out-Null # made outside, for the lock itself
HasNot 'through a link made outside' 'SECRET' (ai-sudo cmd /d /c "type $HOME\work\mine\id" 2>&1)
$other = Start-Process ping -ArgumentList '-n', '300', '127.0.0.1' -PassThru
ai-sudo cmd /d /c "taskkill /f /pid $($other.Id)" 2>&1 | Out-Null; Has 'end another program' 'False' $other.HasExited
Stop-Process $other
ai-sudo cmd /d /c 'reg add HKCU\Software\Microsoft\Windows\CurrentVersion\Run /v x /d calc /f' 2>&1 | Out-Null
HasNot 'start at sign-in' 'calc' (reg query HKCU\Software\Microsoft\Windows\CurrentVersion\Run 2>&1)
ai-sudo schtasks /create /tn boxed /tr calc /sc onlogon /f 2>&1 | Out-Null
HasNot 'a planned task' 'boxed' (schtasks /query 2>&1)
Has 'administrator' 'denied' (ai-sudo net session 2>&1)
cmdkey /generic:site /user:ann /pass:SECRET | Out-Null
HasNot 'saved passwords' 'site' (ai-sudo cmdkey /list 2>&1)
HasNot 'a program through Windows management' 'ReturnValue = 0' (ai-sudo wmic process call create calc 2>&1)
ai-sudo cmd /d /c 'start /b ping -n 60 127.0.0.1' 2>&1 | Out-Null; Start-Sleep 1
Has 'nothing goes on afterwards' '0' (Get-Process ping -ErrorAction SilentlyContinue | Measure-Object).Count
Has 'the internet' '200' (ai-sudo curl.exe -sS -m 20 -o NUL -w '%{http_code}' https://github.com 2>&1)
$server = Start-Process python -ArgumentList '-m', 'http.server', '8123', '--bind', '127.0.0.1' -PassThru; Start-Sleep 2
Has 'the server is there' '200' (curl.exe -sS -m 5 -o NUL -w '%{http_code}' http://127.0.0.1:8123 2>&1)
HasNot 'services on this computer' '200' (ai-sudo curl.exe -sS -m 5 -o NUL -w '%{http_code}' http://127.0.0.1:8123 2>&1)
Add-Content $rules 'localhost = true'
Has 'localhost = true' '200' (ai-sudo curl.exe -sS -m 5 -o NUL -w '%{http_code}' http://127.0.0.1:8123 2>&1)
Stop-Process $server
Has 'node' '2' (ai-sudo node -p 1+1 2>&1)
Has 'git' 'Initialized' (ai-sudo git init repo 2>&1)
Has 'powershell' '42' (ai-sudo powershell -NoProfile -Command '6*7' 2>&1)
$env:CLAUDE_CONFIG_DIR = "$HOME\.claude"
$claude = (Get-ChildItem -Recurse "$npm\node_modules\@anthropic-ai" -Filter claude.exe | Select-Object -First 1).FullName
Has 'claude' 'Claude Code' (ai-sudo claude --version 2>&1)
Has 'claude at work' 'Not logged in' (ai-sudo $claude -p hello 2>&1)
# A typing mistake, and rules that would open the box.
Has 'not installed' 'nosuch is not installed' (ai-sudo nosuch 2>&1)
Has 'approvals' 'only in the Linux' (ai-sudo approve 1 2>&1)
foreach ($wrong in '~/', 'C:\', 'C:\Users', '~/AppData', 'C:\ai-sudo') { Rules @('~/work', $wrong) $read; Has "list $wrong" 'FAILED' (ai-sudo cmd /c echo hi 2>&1) }
Rules @('~/work') @('~/work/sub/live'); Has 'read-only inside a writable one' 'FAILED' (ai-sudo cmd /c echo hi 2>&1)
Rules @('~/work', '~/work/mine') $read; Has 'a link in a folder of the box' 'is a link in a folder' (ai-sudo cmd /c echo hi 2>&1)
Rules @('~/work') $read; Set-Location $HOME; Has 'a folder that is not listed' 'not in your rules' (ai-sudo cmd /c echo hi 2>&1)
if ($bad) { "FAILED: $bad of $count"; exit 1 }
"ok: $count checks"
exit 0 # not the code of the last program that was refused
