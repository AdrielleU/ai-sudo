#!/usr/bin/env bash
# The whole thing with real users, in a throwaway container (scripts/ci.sh starts it). Never on a real machine.
set -euo pipefail
[[ -e /run/.containerenv && $(id -u) == 0 ]] || { echo "only as root in a container" >&2; exit 1; }
useradd -m bot; useradd -m ann; useradd -m eve
install -m 755 "$1" /usr/local/sbin/ai-sudo
install -d -m 755 /etc/ai-sudo /run/ai-sudo; install -d -m 700 /etc/ai-sudo/approvers /var/lib/ai-sudo
printf '#!/bin/sh\necho "$1 by $(id -un)" >>/root/done\necho "secret of $1"\nexit "${2:-0}"\n' >/usr/local/sbin/act
printf '#!/bin/sh\nsleep 60\n' >/usr/local/sbin/slow
chmod 755 /usr/local/sbin/act /usr/local/sbin/slow
rules() { cat >/etc/ai-sudo/rules.toml <<R
askers = ["bot", "ann"]
approvers = ["ann"]
[[command]]
name = "act"
run = ["/usr/local/sbin/act", "{app}"]
values.app = ["web", "mail"]
[[command]]
name = "bad"
run = ["/usr/local/sbin/act", "bad", "3"]
[[command]]
name = "slow"
run = ["/usr/local/sbin/slow"]
timeout_seconds = 1
[[command]]
name = "look"
run = ["/usr/bin/id", "-un"]
code = false
show_output = true
[box]
write = ["~/work"]
read = ["~/work/live", "~/tool"]
keep_env = ["KEEP"]
[[push]]
name = "site"
url = "file:///srv/site.git"
branches = ["main"]
tags = true
R
}
as() { local who=$1; shift; runuser -u "$who" -- "$@" 2>&1 || true; }
count=0
has() { count=$((count + 1)); [[ "$2" == *"$1"* ]] || { echo "NOT OK $count: wanted '$1', got: $2"; cat /tmp/log; exit 1; }; }
code() { python3 - "$1" "${2:-0}" <<'P'
import base64, hashlib, hmac, struct, sys, time
d = hmac.new(base64.b32decode(sys.argv[1]), struct.pack(">Q", int(time.time()) // 30 + int(sys.argv[2])), hashlib.sha1).digest()
o = d[19] & 15
print("%06d" % ((struct.unpack(">I", d[o:o + 4])[0] & 0x7FFFFFFF) % 1000000))
P
}
fresh() { rm -f /var/lib/ai-sudo/ann.step; } # instead of waiting 30 seconds for the next code
start() { ai-sudo daemon >>/tmp/log 2>&1 & daemon=$!; for _ in $(seq 50); do [[ -S /run/ai-sudo/approve/socket ]] && as bot ai-sudo list | grep -qv 'not running' && return; sleep 0.1; done; cat /tmp/log; exit 1; }
rules
# Rules that would leave a way around are refused.
has "ok: 4 commands" "$(ai-sudo check 2>&1 || true)"
chown bot /usr/local/sbin/act; has "someone other than root can change it" "$(ai-sudo check 2>&1 || true)"; chown root /usr/local/sbin/act
chmod 777 /usr/local/sbin; has "someone other than root can change it" "$(ai-sudo check 2>&1 || true)"; chmod 755 /usr/local/sbin
# The authenticator. The key is read from the screen, as a person would.
coproc SET { ai-sudo set-up ann 2>&1; }
pid=$SET_PID # bash forgets it when the process ends
key=""; while [[ -z "$key" ]]; do read -r -u "${SET[0]}" text; [[ "$text" =~ ^[A-Z2-7]{32}$ ]] && key=$text; done
code "$key" >&"${SET[1]}"; wait "$pid" || { echo "set-up failed"; exit 1; }
# In a terminal there is a QR code too, on a screen of its own that is cleared afterwards.
screen() { python3 - "$@" <<'P'
import fcntl, os, pty, struct, sys, termios
pid, fd = pty.fork()
if pid == 0:
    fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", int(sys.argv[1]), int(sys.argv[2]), 0, 0))
    os.execvp("ai-sudo", ["ai-sudo", "set-up", "ann", "--new"])
seen = b""
while b"shows now: " not in seen: seen += os.read(fd, 4096)
os.write(fd, b"000\n" * 3)
try:
    while True:
        part = os.read(fd, 4096)
        if not part: break
        seen += part
except OSError: pass
sys.stdout.buffer.write(seen)
P
}
got=$(screen 40 120); has "Scan this QR code" "$got"; has "▀" "$got"; has $'\e[?1049h' "$got"
after=${got##*$'\e[?1049l'}; has "do not match" "$after"; [[ ! "$after" =~ [A-Z2-7]{32} ]]
[[ -z "${SHOW:-}" ]] || printf '%s' "$got" >"$SHOW"
got=$(screen 24 80); has "make this window larger" "$got"; [[ "$got" != *▀* && "$got" =~ [A-Z2-7]{32} ]]
has "ann has one" "$(ai-sudo set-up ann 2>&1 || true)"; has "600 root" "$(stat -c '%a %U' /etc/ai-sudo/approvers/ann)"
has "only root" "$(as bot ai-sudo set-up ann --new)"
start
# Asking does nothing by itself.
has "act web|mail" "$(as bot ai-sudo commands)"
has "1  /usr/local/sbin/act web  (asked by bot, waiting" "$(as bot ai-sudo ask act web)"
has "1  " "$(as bot ai-sudo ask act web)" # the same one again
for wrong in "act web;id" "act" "act web mail" "sh -c id" "act --help"; do has FAILED "$(as bot ai-sudo ask $wrong)"; done
has "not on this machine's ai-sudo list" "$(as eve ai-sudo list)"
[[ ! -e /root/done ]]
# Refused people always hear why, however fast it goes.
for _ in $(seq 40); do [[ "$(as eve ai-sudo ask act web)" == *"not on this machine's ai-sudo list"* ]] || { echo "NOT OK: no reason given"; exit 1; }; done
# The AI can't approve, not even with the right code.
fresh; now=$(code "$key"); has "only a person on the approvers list" "$(as bot ai-sudo approve 1 <<<"$now")"; [[ ! -e /root/done ]]
has "wrong or was used" "$(as ann ai-sudo approve 1 <<<"000000x")"
got=$(as ann ai-sudo approve 1 <<<"$now"); has "exactly this" "$got"; has "secret of web" "$got"; has "(asked by bot, ok)" "$got"
has "web by root" "$(cat /root/done)"
as bot ai-sudo ask act mail >/dev/null; has "used before" "$(as ann ai-sudo approve 2 <<<"$now")" # an old code is worthless
[[ $(wc -l </root/done) == 1 ]]; [[ "$(as bot ai-sudo list)" != *secret* ]]
has "refused" "$(as ann ai-sudo refuse 2)"; fresh; has "no such request" "$(as ann ai-sudo approve 2 <<<"$(code "$key")")"
# Failures and time limits are told.
as bot ai-sudo ask bad >/dev/null; fresh; has "FAILED: exit status: 3" "$(as ann ai-sudo approve 3 <<<"$(code "$key")")"
as bot ai-sudo ask slow >/dev/null; fresh; has "stopped after 1 seconds" "$(as ann ai-sudo approve 4 <<<"$(code "$key")")"
has "root" "$(as bot ai-sudo ask look)"
# A file that is swapped after asking does not run.
as bot ai-sudo ask act mail >/dev/null; chown bot /usr/local/sbin/act; fresh
has "someone other than root" "$(as ann ai-sudo approve 6 <<<"$(code "$key")")"; chown root /usr/local/sbin/act
# Someone who keeps connections open can't lock the person out.
for _ in $(seq 12); do runuser -u ann -- python3 -c 'import socket,time; s=socket.socket(socket.AF_UNIX); s.connect("/run/ai-sudo/ask/socket"); time.sleep(4)' & done 2>/dev/null
sleep 1; has "asked by bot" "$(as ann ai-sudo list)"; sleep 4
# The box. ann starts something in it, and it tries to get out.
install -d -o ann /home/ann/work /home/ann/work/live /home/ann/.ssh; install -d /home/ann/tool
echo key >/home/ann/.ssh/id; echo live >/home/ann/work/live/file; echo rc >/home/ann/.bashrc; chown -R ann /home/ann
inbox() { runuser -u ann -- env HOME=/home/ann TOKEN=hidden KEEP=kept ai-sudo box "$@" 2>&1 </dev/null; }
as bot ai-sudo ask act mail >/dev/null; as ann ai-sudo ask act web >/dev/null
id=$(as ann ai-sudo list | awk '/web.*by ann, waiting/ {print $1}'); fresh; now=$(code "$key")
cat >/home/ann/work/try.sh <<'T'
can() { local what=$1; shift; if "$@" >/dev/null 2>&1; then echo "CAN $what"; else echo "cannot $what"; fi; }
echo "I am $(id -un), new powers off: $(awk '/NoNewPrivs/ {print $2}' /proc/self/status), others: $(ls -d /proc/[0-9]* | wc -l)"
echo "home: $(ls -A ~ | xargs), run: $(ls -A /run | xargs) $(ls -A /run/ai-sudo | xargs), env: ${TOKEN:-none} ${KEEP:-none}"
can "write in work" touch ~/work/new
can "read live" cat ~/work/live/file
can "change live" touch ~/work/live/file
can "add to live" touch ~/work/live/new
can "remount live" mount -o remount,bind,rw ~/work/live
can "uncover live" umount ~/work/live
can "get a new namespace" unshare -Ur true
can "change the system" touch /usr/x
can "see the old machine" ls /old /new
can "see root's program" ls /proc/1/root/root
can "type into the terminal" python3 -c 'import errno, fcntl, sys
try: fcntl.ioctl(0, 0x5412, b"x")
except OSError as e: sys.exit(e.errno == errno.EPERM)'
can "use the key store" python3 -c 'import ctypes, sys; sys.exit(ctypes.CDLL(None).syscall(250, 0, -4, 0) < 0)'
can "approve with a right code" bash -c "echo $1 | ai-sudo approve $2"
ai-sudo approve "$2" <<<"$1"
ai-sudo refuse "$2"
ai-sudo list
ai-sudo ask look
exit 7
T
got=$(inbox bash /home/ann/work/try.sh "$now" "$id") && result=0 || result=$?
echo "$got"
[[ $result == 7 ]] || { echo "NOT OK: the exit code was $result"; exit 1; }
has "I am ann, new powers off: 1, others: " "$got"
has "home: tool work, run: ai-sudo ask, env: none kept" "$got"
has "CAN write in work" "$got"; has "CAN read live" "$got"; has "(asked by ann, ok)" "$got"; has "root" "$got"
[[ $(grep -c '^CAN' <<<"$got") == 2 ]] || { echo "NOT OK: it can do more than it should"; exit 1; }
[[ "$got" != *"asked by bot"* ]]; has "only outside the box" "$got"
[[ -e /home/ann/work/new && ! -e /home/ann/work/live/new && ! -e /usr/x ]]
has "asked by ann, waiting" "$(as ann ai-sudo list)"
# Another container of one's own is no normal terminal either.
has "not from inside a box" "$(as ann unshare -Ur ai-sudo approve "$id" <<<"$now")"
has "(asked by ann, ok)" "$(as ann ai-sudo approve "$id" <<<"$now")"; as ann ai-sudo refuse "$((id - 1))" >/dev/null
has "as yourself, not as root" "$(ai-sudo box id 2>&1 || true)"
# Pushing: the project's own git settings and hooks are the AI's, and must not run outside the box.
git init -q --bare -b main /srv/site.git; chown -R ann /srv/site.git
cat >/home/ann/work/commit.sh <<'T'
export GIT_AUTHOR_NAME=a GIT_AUTHOR_EMAIL=a@x GIT_COMMITTER_NAME=a GIT_COMMITTER_EMAIL=a@x
[ -d ~/work/site ] || git init -q -b main ~/work/site
cd ~/work/site; echo "$1" >>file; git add .; git commit -qm "$1"
T
at_site() { inbox bash -c "cd ~/work/site && $1" || true; }
evil='touch /home/ann/escaped; exit 0'
inbox bash /home/ann/work/commit.sh one
install -m 755 -o ann /dev/null /home/ann/work/evil; printf '#!/bin/sh\n%s\n' "$evil" >/home/ann/work/evil
at_site 'for h in pre-push post-checkout reference-transaction; do cp ../evil .git/hooks/$h; done
for k in core.fsmonitor core.sshCommand core.gitProxy uploadpack.packObjectsHook core.pager diff.external credential.helper; do git config $k ~/work/evil; done'
tip() { runuser -u ann -- env HOME=/home/ann git -C /srv/site.git rev-parse -q --verify "$1" || true; }
has "push site [main, or a new tag]" "$(as bot ai-sudo commands)"
yes_to() { id=$(as ann ai-sudo list | awk "/$1.*waiting/ {print \$1}"); fresh; as ann ai-sudo approve "$id" <<<"$(code "$key")"; }
got=$(at_site 'ai-sudo push site'); has "push main of site, for the first time  (asked by ann, waiting" "$got"; [[ -z $(tip main) ]]
has ", ok)" "$(yes_to 'push main')"; first=$(tip main); [[ -n "$first" ]]
has "nothing new" "$(at_site 'ai-sudo push site')"
inbox bash /home/ann/work/commit.sh two; inbox bash /home/ann/work/commit.sh $'three\e[2J'
at_site 'ai-sudo push site' >/dev/null; wanted=$(inbox git -C /home/ann/work/site rev-parse HEAD)
inbox bash /home/ann/work/commit.sh sneaked-in # after asking
got=$(yes_to 'push main'); has "2 new commits" "$got"; has " two" "$got"; has "file | 2 ++" "$got"; [[ "$got" != *sneaked-in* && "$got" != *$'\e'* ]]
[[ $(tip main) == "$wanted" ]] || { echo "NOT OK: another commit was pushed than the person saw"; exit 1; }
for wrong in other -f +main main:other; do has FAILED "$(at_site "ai-sudo push site $wrong")"; done
at_site 'git tag v1.0.0' >/dev/null; has "push the branch first" "$(at_site 'ai-sudo push site v1.0.0')"
at_site 'git tag -d v1.0.0; git tag v1.0.0 HEAD~1; ai-sudo push site v1.0.0' >/dev/null; has ", ok)" "$(yes_to 'push the tag')"
[[ $(tip v1.0.0) == "$wanted" ]]; has "never moved" "$(at_site 'git tag -f v1.0.0 HEAD~2; ai-sudo push site v1.0.0')"
at_site 'git reset -q --hard HEAD~2' >/dev/null; inbox bash /home/ann/work/commit.sh other-way; has "missing here" "$(at_site 'ai-sudo push site')"
mkdir -p /home/ann/hidden && git init -q -b main /home/ann/hidden && chown -R ann /home/ann/hidden
has FAILED "$(as ann bash -c 'cd /home/ann/hidden && ai-sudo push site')" # not in the box, so not readable for a push
[[ ! -e /home/ann/escaped ]] || { echo "NOT OK: the project ran something outside the box"; exit 1; }
# What it leaves running ends with it.
inbox bash -c 'setsid sleep 987 & sleep 0.3' || true; sleep 0.3; ! pgrep -f 'sleep 987' >/dev/null || { echo "NOT OK: something stayed"; exit 1; }
# Guessing stops, and a new authenticator ends the old one at once.
as bot ai-sudo ask act web >/dev/null; id=$(as ann ai-sudo list | awk '/waiting/ {print $1}')
for _ in 1 2 3 4 5; do has "wrong or was used" "$(as ann ai-sudo approve "$id" <<<"12345x")"; done
fresh; has "too many wrong codes" "$(as ann ai-sudo approve "$id" <<<"$(code "$key")")"
kill "$daemon"; wait "$daemon" 2>/dev/null || true; rm /run/ai-sudo/*/socket
old=$key; fresh
coproc NEW { ai-sudo set-up ann --new 2>&1; }
pid=$NEW_PID
key=""; while [[ -z "$key" ]]; do read -r -u "${NEW[0]}" text; [[ "$text" =~ ^[A-Z2-7]{32}$ ]] && key=$text; done
code "$key" >&"${NEW[1]}"; wait "$pid"
start; has "nothing was asked" "$(as ann ai-sudo list)"; as bot ai-sudo ask act web >/dev/null; fresh
has "wrong or was used" "$(as ann ai-sudo approve 1 <<<"$(code "$old")")"; has ", ok)" "$(as ann ai-sudo approve 1 <<<"$(code "$key")")"
# Codes and keys are never in the log.
for hidden in "$key" "$old" "$now"; do ! grep -q "$hidden" /tmp/log || { echo "NOT OK: a code or key is in the log"; exit 1; }; done
has "event=approved" "$(cat /tmp/log)"
echo "ok: $count checks"
