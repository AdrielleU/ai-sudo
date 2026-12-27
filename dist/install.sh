#!/usr/bin/env bash
# Install or update ai-sudo on this machine. Run as root, from the folder that has the ai-sudo program next to it:
#   ./install.sh YOUR-USERNAME
# Installs the program and starts its service. Makes no user. Existing rules are kept.
# On Ubuntu it also adds an AppArmor profile, so that the box may be made.
# Undo: systemctl disable --now ai-sudo; the AI can then ask for nothing any more.
set -euo pipefail
fail() { echo "FAILED: $*" >&2; exit 1; }
person=${1:-}
[[ $(id -u) == 0 ]] || fail "run it as root"
[[ -n "$person" && "$person" != root ]] || fail "say who approves: ./install.sh YOUR-USERNAME"
[[ "$person" =~ ^[a-z_][a-z0-9_-]*$ ]] && grep -q "^$person:" /etc/passwd || fail "there is no user $person on this machine"
here=$(dirname "$(readlink -f "$0")")
"$here/ai-sudo" help >/dev/null || fail "the program does not run on this machine"

install -d -m 755 /etc/ai-sudo
install -d -m 700 /etc/ai-sudo/approvers
install -m 755 "$here/ai-sudo" /usr/local/sbin/ai-sudo
install -m 644 "$here/ai-sudo.service" /etc/systemd/system/ai-sudo.service
if [[ ! -e /etc/ai-sudo/rules.toml ]]; then
  sed "s/\"ann\"/\"$person\"/" "$here/rules.example.toml" >/etc/ai-sudo/rules.toml
  chmod 644 /etc/ai-sudo/rules.toml
fi
/usr/local/sbin/ai-sudo check
# Ubuntu lets only programs with a profile make a box.
if [[ "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null || echo 0)" == 1 ]]; then
  printf '%s\n' 'abi <abi/4.0>,' 'include <tunables/global>' \
    'profile ai-sudo /usr/local/sbin/ai-sudo flags=(unconfined) {' '  userns,' '}' >/etc/apparmor.d/ai-sudo
  apparmor_parser -r /etc/apparmor.d/ai-sudo || fail "AppArmor did not take the profile"
fi
systemctl daemon-reload
systemctl enable -q ai-sudo
systemctl restart ai-sudo
sleep 1
systemctl is-active -q ai-sudo || fail "it did not start. See: journalctl -u ai-sudo"
echo "ok: ai-sudo is running"
[[ -e "/etc/ai-sudo/approvers/$person" ]] || echo "Next, connect your authenticator app: sudo /usr/local/sbin/ai-sudo set-up $person"
