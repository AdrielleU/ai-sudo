#!/usr/bin/env bash
# As root in the Linux inside Windows (WSL2), a throwaway one: wsl.sh FOLDER-OF-THIS-REPO. Started by wsl.ps1.
set -euo pipefail
cd "$1"
want() { [[ "$2" == *"$1"* ]] || { echo "wanted '$1', got: $2"; exit 1; }; }
export DEBIAN_FRONTEND=noninteractive
apt-get -qq update
apt-get -qq install -y python3 git procps openssh-server ./target/ai-sudo-x86_64.deb >/dev/null
systemctl disable -q --now ssh ssh.socket 2>/dev/null || true
useradd -m -s /bin/bash ann
runuser -u ann -- bash -c 'mkdir ~/work; cp /mnt/c/Windows/System32/cmd.exe ~/work/; chmod +x ~/work/cmd.exe'
mkdir -p /mnt/c/t/project
sed -e 's#^write = .*#write = ["~/work", "/mnt/c/t/project"]#' dist/rules.example.toml >/etc/ai-sudo/rules.toml
systemctl enable -q --now ai-sudo && sleep 1

cat >/home/ann/work/try.sh <<'T'
for line in "" /run/WSL/1_interop /run/WSL/2_interop; do
  WSL_INTEROP=$line ~/work/cmd.exe /d /c echo WINDOWS 2>/dev/null | tr -d '\r' || true
done
python3 -c 'import socket; socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM); print("LINE TO WINDOWS")' 2>/dev/null
ls -d /mnt/c/Windows /run/WSL 2>/dev/null
curl -sS -m 20 -o /dev/null -w '%{http_code}\n' https://example.com
T
outside=$(runuser -u ann -- bash -lc 'cd ~/work; bash try.sh' || true)
want WINDOWS "$outside"; want "LINE TO WINDOWS" "$outside" # or else the next one proves nothing
inside=$(runuser -u ann -- bash -lc 'cd ~/work; ai-sudo bash try.sh' || true)
[[ "$inside" == 200 ]] || { echo "NOT OK, in the box: $inside"; exit 1; }
want "ok)" "$(runuser -u ann -- ai-sudo box ai-sudo ask failed)"
echo "ok: no way to Windows from the box, and the internet works"
