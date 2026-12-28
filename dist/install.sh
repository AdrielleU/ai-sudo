#!/usr/bin/env bash
# Install or update ai-sudo on this machine, and connect your authenticator app:
#   sudo ./install.sh [USERNAME]
# USERNAME approves what the AI asks for; without it, the one who runs sudo. Existing rules are kept. The first time, a
# rules.toml next to this file is used, or else the example. Makes no user.
# On Ubuntu it also adds an AppArmor profile, so that the box may be made. Undo: sudo ./uninstall.sh
set -euo pipefail
fail() { echo "FAILED: $*" >&2; exit 1; }
person=${1:-${SUDO_USER:-}}
[[ $(id -u) == 0 ]] || fail "run it as root"
[[ -n "$person" && "$person" != root ]] || fail "say who approves: sudo ./install.sh YOUR-USERNAME"
[[ "$person" =~ ^[a-z_][a-z0-9_-]*$ ]] && grep -q "^$person:" /etc/passwd || fail "there is no user $person on this machine"
here=$(dirname "$(readlink -f "$0")")
[[ ! -e /usr/bin/ai-sudo ]] || fail "it is installed as a package here: update it with dnf or rpm"
"$here/ai-sudo" help >/dev/null || fail "the program does not run on this machine"

install -d -m 755 /etc/ai-sudo
install -d -m 700 /etc/ai-sudo/approvers
install -m 755 "$here/ai-sudo" /usr/local/sbin/ai-sudo
ln -sfn /usr/local/sbin/ai-sudo /usr/local/bin/ai-sudo # some systems look only there for ordinary users
install -m 644 "$here/ai-sudo.service" /etc/systemd/system/ai-sudo.service
if [[ ! -e /etc/ai-sudo/rules.toml ]]; then
  if [[ -e "$here/rules.toml" ]]; then
    install -m 644 "$here/rules.toml" /etc/ai-sudo/rules.toml
  else
    sed "s/\"ann\"/\"$person\"/" "$here/rules.example.toml" >/etc/ai-sudo/rules.toml
    chmod 644 /etc/ai-sudo/rules.toml
  fi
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

[[ ! -e "/etc/ai-sudo/approvers/$person" ]] || exit 0
later="sudo /usr/local/sbin/ai-sudo set-up $person"
if [[ -t 0 && -t 1 ]]; then
  echo
  echo "Next, connect your authenticator app. It shows a QR code and a secret key, once."
  echo "First close every AI that runs outside the box: it could read them."
  read -r -p "Connect it now? [Y/n] " answer
  if [[ "${answer,,}" != n* ]]; then
    /usr/local/sbin/ai-sudo set-up "$person" || fail "not connected yet. Try again with: $later"
    exit 0
  fi
fi
echo "Later, connect your authenticator app: $later"
