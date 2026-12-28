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
exit 0
