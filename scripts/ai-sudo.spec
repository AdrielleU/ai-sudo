# The package for dnf and rpm. scripts/ci.sh builds the program first, and then this.
%global debug_package %{nil}
%global __os_install_post %{nil}
Name: ai-sudo
Version: %{version}
Release: 1
Summary: Start an AI in a locked box; a person approves the rest with a code
License: MIT
URL: https://github.com/AdrielleU/ai-sudo

%description
Starts an AI (or any other program) as you, in a locked box. What it needs beyond the box, it asks for, and you approve
with a 6-digit code from your authenticator app.

%install
cd /src
install -D -m 755 target/release/ai-sudo %{buildroot}/usr/bin/ai-sudo
install -d %{buildroot}/usr/lib/systemd/system %{buildroot}/etc/ai-sudo/approvers
sed 's#/usr/local/sbin/#/usr/bin/#' dist/ai-sudo.service >%{buildroot}/usr/lib/systemd/system/ai-sudo.service
install -D -m 644 -t %{buildroot}/usr/share/doc/ai-sudo README.md dist/rules.example.toml
install -D -m 644 -t %{buildroot}/usr/share/licenses/ai-sudo LICENSE

%files
/usr/bin/ai-sudo
%attr(644, root, root) /usr/lib/systemd/system/ai-sudo.service
%dir %attr(755, root, root) /etc/ai-sudo
%dir %attr(700, root, root) /etc/ai-sudo/approvers
/usr/share/doc/ai-sudo
/usr/share/licenses/ai-sudo

%pre
if [ -e /usr/local/sbin/ai-sudo ]; then
  echo "ai-sudo was installed here with install.sh. Keep a copy of /etc/ai-sudo/rules.toml, run its uninstall.sh, then try again." >&2
  exit 1
fi

%post
systemctl daemon-reload 2>/dev/null || :
if [ "$1" = 1 ]; then
  echo "Next: sudo ai-sudo set-up"
else
  systemctl try-restart ai-sudo 2>/dev/null || :
fi

%preun
[ "$1" != 0 ] || systemctl disable -q --now ai-sudo 2>/dev/null || :

%postun
systemctl daemon-reload 2>/dev/null || :
