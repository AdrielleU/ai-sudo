#!/bin/sh
# The package for Debian and Ubuntu: build-deb.sh VERSION FILE. scripts/ci.sh builds the program first, and runs this in
# a Debian container, in the project's folder.
set -eu
version=$1 file=$2 root=$(mktemp -d)
chmod 755 "$root"
install -D -m 755 target/release/ai-sudo "$root/usr/bin/ai-sudo"
install -d -m 755 "$root/usr/lib/systemd/system" "$root/etc/ai-sudo" "$root/DEBIAN"
install -d -m 700 "$root/etc/ai-sudo/approvers"
sed 's#/usr/local/sbin/#/usr/bin/#' dist/ai-sudo.service >"$root/usr/lib/systemd/system/ai-sudo.service"
install -D -m 644 -t "$root/usr/share/doc/ai-sudo" README.md dist/rules.example.toml
install -m 644 LICENSE "$root/usr/share/doc/ai-sudo/copyright"

cat >"$root/DEBIAN/control" <<END
Package: ai-sudo
Version: $version
Architecture: $(dpkg --print-architecture)
Maintainer: AdrielleU <AdrielleU@users.noreply.github.com>
Section: admin
Priority: optional
Homepage: https://github.com/AdrielleU/ai-sudo
Description: Start an AI in a locked box; a person approves the rest with a code
 Starts an AI (or any other program) as you, in a locked box. What it needs beyond the box, it asks for, and you
 approve with a 6-digit code from your authenticator app.
END

cat >"$root/DEBIAN/preinst" <<'END'
#!/bin/sh
set -e
if [ -e /usr/local/sbin/ai-sudo ]; then
  echo "ai-sudo was installed here with install.sh. Keep a copy of /etc/ai-sudo/rules.toml, run its uninstall.sh, then try again." >&2
  exit 1
fi
END

cat >"$root/DEBIAN/postinst" <<'END'
#!/bin/sh
set -e
[ "$1" = configure ] || exit 0
# Ubuntu lets only programs with a profile make a box.
if [ "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null)" = 1 ]; then
  printf '%s\n' 'abi <abi/4.0>,' 'include <tunables/global>' \
    'profile ai-sudo /usr/bin/ai-sudo flags=(unconfined) {' '  userns,' '}' >/etc/apparmor.d/ai-sudo
  apparmor_parser -r /etc/apparmor.d/ai-sudo
fi
systemctl daemon-reload 2>/dev/null || :
if [ -z "$2" ]; then
  echo "Next: sudo ai-sudo set-up"
else
  systemctl try-restart ai-sudo 2>/dev/null || :
fi
END

cat >"$root/DEBIAN/prerm" <<'END'
#!/bin/sh
set -e
[ "$1" != remove ] || systemctl disable -q --now ai-sudo 2>/dev/null || :
END

cat >"$root/DEBIAN/postrm" <<'END'
#!/bin/sh
set -e
if [ "$1" = remove ]; then
  if [ -e /etc/apparmor.d/ai-sudo ]; then
    apparmor_parser -R /etc/apparmor.d/ai-sudo || :
    rm -f /etc/apparmor.d/ai-sudo
  fi
  systemctl daemon-reload 2>/dev/null || :
elif [ "$1" = purge ]; then
  rm -rf /etc/ai-sudo /var/lib/ai-sudo /var/lib/ai-sudo-push
fi
END
chmod 755 "$root"/DEBIAN/p*
dpkg-deb --root-owner-group -Zxz --build "$root" "$file" >/dev/null
