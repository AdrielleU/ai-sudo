# On a throwaway Windows with WSL2: installs a Linux in it, and there the package from target/. See wsl.sh.
$ErrorActionPreference = 'Stop'; $env:WSL_UTF8 = 1
foreach ($try in 1..6) { # the download is not always there
  wsl --install -d Ubuntu-24.04 --no-launch
  if ($LASTEXITCODE -eq 0) { break }
  Start-Sleep 20
}
$here = (wsl -d Ubuntu-24.04 -u root -- wslpath -a ($PWD.Path -replace '\\', '/')).Trim()
wsl -d Ubuntu-24.04 -u root -- bash "$here/tests/wsl.sh" $here
if ($LASTEXITCODE) { exit 1 }

# Started from Windows, in a folder of Windows.
New-Item -Force -ItemType Directory C:\t\project, C:\t\other | Out-Null
Set-Content C:\t\project\a.txt 'from Windows'
Set-Location C:\t\project
$got = (wsl -d Ubuntu-24.04 -u ann -- ai-sudo bash -c 'cat a.txt; echo from the box >b.txt; ls /mnt/c/t; exit 7') -join ' '
if ($LASTEXITCODE -ne 7 -or $got.Trim() -ne 'from Windows project' -or (Get-Content b.txt) -ne 'from the box') { "NOT OK: $got"; exit 1 }
'ok: started from Windows'

# The same with the program for Windows, as the usual person of that Linux.
wsl -d Ubuntu-24.04 -u root -- bash -c 'printf "\n[user]\ndefault=ann\n" >>/etc/wsl.conf'
wsl --terminate Ubuntu-24.04
Copy-Item "$PSScriptRoot\..\target\ai-sudo-x86_64.exe" C:\t\ai-sudo.exe
$got = (C:\t\ai-sudo.exe --wsl claude 2>&1 | Out-String)
if (-not $got.Contains('your rules are new')) { "NOT OK: the first start: $got"; exit 1 }
$got = (C:\t\ai-sudo.exe --wsl bash -c 'cat a.txt; printf "%s|" "$@"; id -un; exit 7' x 'two words' '$HOME' 'a"b' 'c\' '*' 2>&1) -join ' '
if ($LASTEXITCODE -ne 7 -or $got.Trim() -ne 'from Windows two words|$HOME|a"b|c\|*|ann') { "NOT OK, --wsl: $LASTEXITCODE $got"; exit 1 }
(Get-Content "$env:APPDATA\ai-sudo\rules.toml") -replace '^use = "native"', 'use = "wsl"' | Set-Content "$env:APPDATA\ai-sudo\rules.toml"
$got = (C:\t\ai-sudo.exe ask failed 2>&1 | Out-String)
if (-not $got.Contains('ok)')) { "NOT OK, use = wsl: $got"; exit 1 }
'ok: --wsl, and use = "wsl"'
exit 0
