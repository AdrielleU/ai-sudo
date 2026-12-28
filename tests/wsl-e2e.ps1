# On a throwaway Windows with WSL2: all attempts to get out of the box (e2e.sh), on the kernel that Windows brings.
$ErrorActionPreference = 'Stop'; $env:WSL_UTF8 = 1
foreach ($try in 1..6) { # the download is not always there
  wsl --install -d Ubuntu-24.04 --no-launch
  if ($LASTEXITCODE -eq 0) { break }
  Start-Sleep 20
}
$here = (wsl -d Ubuntu-24.04 -u root -- wslpath -a ($PWD.Path -replace '\\', '/')).Trim()
wsl -d Ubuntu-24.04 -u root -- bash "$here/tests/wsl-e2e.sh" $here
if ($LASTEXITCODE) { exit 1 }
