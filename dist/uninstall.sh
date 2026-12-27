#!/usr/bin/env bash
# Removes ai-sudo from this machine, with its rules and authenticators. Run as root. Your projects are not touched.
set -euo pipefail
[[ $(id -u) == 0 ]] || { echo "FAILED: run it as root" >&2; exit 1; }
systemctl disable -q --now ai-sudo 2>/dev/null || true
if [[ -e /etc/apparmor.d/ai-sudo ]]; then
  apparmor_parser -R /etc/apparmor.d/ai-sudo || true
  rm -f /etc/apparmor.d/ai-sudo
fi
rm -rf /etc/ai-sudo /var/lib/ai-sudo /var/lib/ai-sudo-push /run/ai-sudo
rm -f /usr/local/bin/ai-sudo /usr/local/sbin/ai-sudo /etc/systemd/system/ai-sudo.service
systemctl daemon-reload
echo "ok: ai-sudo is gone"
