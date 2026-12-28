#!/usr/bin/env bash
# See wsl-e2e.ps1. e2e.sh only runs in a container; this Linux is as throwaway as one.
set -euo pipefail
export DEBIAN_FRONTEND=noninteractive
apt-get -qq update
apt-get -qq install -y python3 git procps openssh-server >/dev/null
systemctl disable -q --now ssh ssh.socket 2>/dev/null || true
cp -r "$1" /root/src && cd /root/src
tar xzf target/ai-sudo-x86_64.tar.gz -C target
touch /run/.containerenv
bash tests/e2e.sh target/ai-sudo/ai-sudo
