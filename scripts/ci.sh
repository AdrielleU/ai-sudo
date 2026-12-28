#!/usr/bin/env bash
# All checks, in containers: needs podman, and no Rust on this machine.
# Leaves what to install in target/ai-sudo/: one program that needs nothing else, so it runs on any Linux.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
build=localhost/ai-sudo-build:alpine
podman image exists "$build" || printf '%s\n' 'FROM docker.io/library/rust:1.97-alpine' \
  'RUN apk add --no-cache musl-dev && rustup component add rustfmt clippy' |
  podman build -q -t "$build" - >/dev/null
podman run --rm -v "$PWD:/src:z" -v ai-sudo-cargo:/usr/local/cargo/registry -w /src "$build" sh -euc '
  cargo fmt --check && echo "ok      format"
  cargo clippy -q --locked --all-targets -- -D warnings -A clippy::unwrap_used && echo "ok      lint"
  cargo test -q --locked >/dev/null && echo "ok      unit tests"
  cargo build -q --release --locked && echo "ok      build"'
rm -rf target/ai-sudo && mkdir target/ai-sudo
cp target/release/ai-sudo dist/* target/ai-sudo/

# The same as packages. An older compression, so that older systems can read them too.
rpm=localhost/ai-sudo-rpm:almalinux-10
podman image exists "$rpm" || printf '%s\n' 'FROM docker.io/library/almalinux:10' \
  'RUN dnf install -q -y rpm-build && dnf clean all' | podman build -q -t "$rpm" - >/dev/null
rm -f target/*.rpm target/*.deb
podman run --rm -v "$PWD:/src:z" "$rpm" bash -euc '
  version=$(sed -n "s/^version = \"\(.*\)\"/\1/p" /src/Cargo.toml)
  rpmbuild -bb --quiet -D "version $version" -D "_topdir /tmp/rpm" -D "_binary_payload w9.gzdio" /src/scripts/ai-sudo.spec
  cp /tmp/rpm/RPMS/*/*.rpm "/src/target/ai-sudo-$(uname -m).rpm"' && echo "ok      rpm"
podman run --rm -v "$PWD:/src:z" -w /src docker.io/library/debian:13 sh -euc '
  scripts/build-deb.sh "$(sed -n "s/^version = \"\(.*\)\"/\1/p" Cargo.toml)" "target/ai-sudo-$(uname -m).deb"' && echo "ok      deb"

# The same program on different systems, an old one too, all at the same time. "privileged" is only as much as this
# user has: the box needs to make namespaces in there. The systems with their tools are kept for the next time.
on_system() {
  local system=$1 image get
  case $system in
    alma*) get='dnf -q -y install python3 git procps-ng util-linux shadow-utils openssh-server openssh-clients && dnf clean all' ;;
    *) get='apt-get -qq update && apt-get -qq install -y python3 git procps openssh-server' ;;
  esac
  image=localhost/ai-sudo-test:${1/:/-}-$(cksum <<<"$get" | cut -d' ' -f1) # other tools, another image
  podman image exists "$image" ||
    printf 'FROM docker.io/library/%s\nRUN %s\n' "$system" "$get" | podman build -q -t "$image" - >/dev/null
  podman run --rm --privileged -v "$PWD:/src:ro" -w /src "$image" bash tests/e2e.sh target/ai-sudo/ai-sudo
}

# The install, on a machine with systemd.
installing() {
  local machine
  machine=$(podman run -d --rm --systemd=always --cap-add SYS_PTRACE -v "$PWD/target/ai-sudo:/new:ro" docker.io/almalinux/10-init:10)
  # shellcheck disable=SC2064
  trap "podman stop -t 2 $machine >/dev/null" EXIT
  on() { podman exec "$machine" "$@" 2>&1 || true; }
  want() { [[ "$2" == *"$1"* ]] || { echo "wanted '$1', got: $2"; exit 1; }; }
  for _ in $(seq 30); do [[ $(on systemctl is-system-running) =~ running|degraded ]] && break; sleep 1; done
  on useradd ann >/dev/null
  want "say who approves" "$(on /new/install.sh)"
  want "ok: ai-sudo is running" "$(on /new/install.sh ann)"
  want "ok: ai-sudo is running" "$(on /new/install.sh ann)" # the same again is an update
  want "ai-sudo 0" "$(on runuser -u ann -- env PATH=/usr/local/bin:/usr/bin ai-sudo --version)"
  want "no such user" "$(on id ai-agent)"
  want "crond.service" "$(on runuser -u ann -- ai-sudo commands)"
  want "waiting for a person" "$(on runuser -u ann -- ai-sudo ask restart crond.service)"
  want "ok)" "$(on runuser -u ann -- ai-sudo ask failed)"
  want "no authenticator yet" "$(on bash -c 'echo 123456 | runuser -u ann -- ai-sudo approve 1')"
  want "700 root" "$(on stat -c '%a %U' /var/lib/ai-sudo)"
  want "ok" "$(python3 tests/install-offer.py "$machine" n)" # the offer to connect the authenticator app
  want "ok" "$(python3 tests/install-offer.py "$machine" y)"
  want "600 root" "$(on stat -c '%a %U' /etc/ai-sudo/approvers/ann)"
  want "ok: ai-sudo is running" "$(on /new/install.sh ann)" # and it is not offered again
  want "ok: ai-sudo is gone" "$(on /new/uninstall.sh)"
  want "No such file" "$(on ls /etc/ai-sudo /usr/local/sbin/ai-sudo)"
  want "0" "$(on bash -c 'ls /usr/local/bin | grep -c ai-sudo')"
  echo "ok: installed, updated and removed"
}

# The package, on a machine with systemd: $1 is the system, $2 the command that removes it, the rest installs it.
packaged() {
  local machine system=$1 remove=$2 file; shift 2
  file=/new/ai-sudo-$(uname -m).rpm
  if [[ $system != docker.io/almalinux/* ]]; then # these have no image with systemd of their own
    file=${file%.rpm}.deb
    podman image exists "localhost/ai-sudo-init:${system/:/-}" || printf '%s\n' "FROM docker.io/library/$system" \
      'RUN apt-get -qq update && apt-get -qq install -y systemd systemd-sysv procps' 'CMD ["/sbin/init"]' |
      podman build -q -t "localhost/ai-sudo-init:${system/:/-}" - >/dev/null
    system=localhost/ai-sudo-init:${system/:/-}
  fi
  machine=$(podman run -d --rm --systemd=always --cap-add SYS_PTRACE -v "$PWD/target:/new:ro" "$system")
  # shellcheck disable=SC2064
  trap "podman stop -t 2 $machine >/dev/null" EXIT
  on() { podman exec "$machine" "$@" 2>&1 || true; }
  want() { [[ "$2" == *"$1"* ]] || { echo "wanted '$1', got: $2"; exit 1; }; }
  for _ in $(seq 30); do [[ $(on systemctl is-system-running) =~ running|degraded ]] && break; sleep 1; done
  on useradd ann >/dev/null
  want "Next: sudo ai-sudo set-up" "$(on "$@" "$file")"
  want "inactive" "$(on systemctl is-active ai-sudo)" # nothing runs before a person is connected
  want "say who approves" "$(on ai-sudo set-up)"
  want "there is no user bob" "$(on ai-sudo set-up bob)"
  want "No such file" "$(on ls /etc/ai-sudo/rules.toml)"
  # A service that can't start is said before the key is shown.
  on bash -c 'sed "s/ann/bob/" /usr/share/doc/ai-sudo/rules.example.toml >/etc/ai-sudo/rules.toml; echo "approvers = [\"ann\"]" >/tmp/a
    sed -i -e "/^approvers/d" -e "/^askers/r /tmp/a" /etc/ai-sudo/rules.toml' >/dev/null
  want "the service did not start" "$(on ai-sudo set-up ann)"
  on bash -c 'systemctl disable -q --now ai-sudo; systemctl reset-failed ai-sudo; rm /etc/ai-sudo/rules.toml' >/dev/null
  want "ok" "$(python3 tests/install-offer.py "$machine" package)"
  want "active enabled" "$(on bash -c 'echo $(systemctl is-active ai-sudo; systemctl is-enabled ai-sudo)')"
  want "644 root" "$(on stat -c '%a %U' /etc/ai-sudo/rules.toml)"
  want "700 root" "$(on stat -c '%a %U' /etc/ai-sudo/approvers)"
  want "600 root" "$(on stat -c '%a %U' /etc/ai-sudo/approvers/ann)"
  want "ok)" "$(on runuser -u ann -- ai-sudo ask failed)"
  want "installed as a package" "$(on /new/ai-sudo/install.sh ann)"
  local before; before=$(on systemctl show -p MainPID ai-sudo)
  if [[ $file == *.rpm ]]; then on rpm -U --force "$file"; else on dpkg -i "$file"; fi >/dev/null # an update: rules and app stay, the service restarts
  want "ok)" "$(on runuser -u ann -- ai-sudo ask failed)"
  [[ "$(on systemctl show -p MainPID ai-sudo)" != "$before" ]] || { echo "still the old one runs"; exit 1; }
  want "ann has one" "$(on ai-sudo set-up ann)"
  on $remove ai-sudo >/dev/null # two words
  want "inactive" "$(on systemctl is-active ai-sudo)"
  want "No such file" "$(on ls /usr/bin/ai-sudo)"
  want "rules.toml" "$(on ls /etc/ai-sudo)" # a person's own files stay
  echo "ok: package installed, set up, updated and removed"
}

declare -A jobs
start() { local name=$1; shift; (set -euo pipefail; "$@") >"target/${name/:/-}.log" 2>&1 & jobs[$name]=$!; }
for system in ${SYSTEMS:-almalinux:10 almalinux:8 debian:13 ubuntu:24.04}; do start "$system" on_system "$system"; done
start install installing
start package-10 packaged docker.io/almalinux/10-init:10 'rpm -e' dnf install -y
start package-8 packaged docker.io/almalinux/8-init:8 'rpm -e' rpm -i
start package-debian packaged debian:13 'dpkg -r' apt-get install -y
start package-ubuntu packaged ubuntu:24.04 'dpkg -r' dpkg -i
bad=0
for name in "${!jobs[@]}"; do
  if wait "${jobs[$name]}"; then echo "ok      $name: $(tail -1 "target/${name/:/-}.log")"
  else echo "FAILED  $name"; tail -30 "target/${name/:/-}.log"; bad=1; fi
done
exit $bad
