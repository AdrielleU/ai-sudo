#!/usr/bin/env bash
# The whole thing with real users, in a throwaway container (scripts/ci.sh starts it). Never on a real machine.
set -Eeuo pipefail
trap 'echo "stopped at line $LINENO: $BASH_COMMAND"' ERR
[[ -e /run/.containerenv && $(id -u) == 0 ]] || { echo "only as root in a container" >&2; exit 1; }
useradd -m bot; useradd -m ann; useradd -m eve; useradd -m rita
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
[[ssh]]
name = "web"
host = "127.0.0.1"
port = 2201
user = "rita"
key = "~/.ssh/web"
minutes = 1
[[ssh]]
name = "boxed"
host = "127.0.0.1"
port = 2201
user = "rita"
key = "~/.ssh/boxed"
code = false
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
inbox() { runuser -u ann -- env HOME=/home/ann TOKEN=hidden KEEP=kept ai-sudo box "$@" 2>&1 </dev/null | sed '/^note: ssh/d'; }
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
can "call the computer around a virtual machine" python3 -c 'import errno, socket, sys
try: socket.socket(40, socket.SOCK_STREAM)
except OSError as e: sys.exit(e.errno == errno.EPERM)'
can "go around that with io_uring" python3 -c 'import ctypes, sys
c = ctypes.CDLL(None, use_errno=True); sys.exit(c.syscall(425, 1, 0) < 0 and ctypes.get_errno() == 1)'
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
has "home: tool work, run: ai-sudo ai-sudo-ssh ask, env: none kept" "$got"
has "CAN write in work" "$got"; has "CAN read live" "$got"; has "(asked by ann, ok)" "$got"; has "root" "$got"
[[ $(grep -c '^CAN' <<<"$got") == 2 ]] || { echo "NOT OK: it can do more than it should"; exit 1; }
[[ "$got" != *"asked by bot"* ]]; has "only outside the box" "$got"
[[ -e /home/ann/work/new && ! -e /home/ann/work/live/new && ! -e /usr/x ]]
has "asked by ann, waiting" "$(as ann ai-sudo list)"
# Another container of one's own is no normal terminal either.
has "not from inside a box" "$(as ann unshare -Ur ai-sudo approve "$id" <<<"$now")"
has "(asked by ann, ok)" "$(as ann ai-sudo approve "$id" <<<"$now")"; as ann ai-sudo refuse "$((id - 1))" >/dev/null
# The short way is the same box. A typing mistake starts nothing, and our own words stay ours.
short() { runuser -u ann -- env HOME=/home/ann ai-sudo "$@" 2>&1 </dev/null | sed '/^note: ssh/d'; }
got=$(short bash -c 'ls -A ~ | xargs; awk "/NoNewPrivs/ {print \$2}" /proc/self/status; exit 5') && result=0 || result=$?
has "tool work" "$got"; [[ $result == 5 && "$got" == *1 && "$got" != *.ssh* ]] || { echo "NOT OK: the short way is another box: $result $got"; exit 1; }
printf '#!/bin/sh\necho WRONG\n' >/usr/local/bin/approve; cp /usr/local/bin/approve /usr/local/bin/list; chmod 755 /usr/local/bin/approve /usr/local/bin/list
for own in "approve" "approve x" "aprove 1" "--rules x id"; do got=$(short $own || true); has FAILED "$got"; [[ "$got" != *WRONG* ]]; done
has "asked by" "$(short list)"; rm /usr/local/bin/approve /usr/local/bin/list
has "nosuchai is not installed here" "$(short nosuchai --help || true)"
# What one box leaves behind must not show the next one something else.
sed 's#^read = \[#read = ["~/work/deep/live", #' /etc/ai-sudo/rules.toml >/home/ann/deep.toml
runuser -u ann -- bash -c 'mkdir -p ~/work/deep/live; echo password >~/.netrc'
deep() { runuser -u ann -- env HOME=/home/ann ai-sudo box --rules /home/ann/deep.toml "$@" 2>&1 </dev/null || true; }
has "moved" "$(deep bash -c 'cd ~/work; mv deep old; mkdir deep; ln -s ../../.netrc deep/live; echo moved')"
got=$(deep cat /home/ann/work/deep/live); has "is a link in a folder that the box may change" "$got"; [[ "$got" != *password* ]]
runuser -u ann -- rm -r /home/ann/work/deep /home/ann/work/old /home/ann/.netrc /home/ann/deep.toml
has "as yourself, not as root" "$(ai-sudo id 2>&1 || true)"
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
# SSH: two servers (2201 is listed, 2202 is not) where ann's key opens rita and eve. The box gets only rita on the first.
install -d -m 755 /run/sshd; usermod -p '*' rita; usermod -p '*' eve
ssh_new=$(ssh -V 2>&1 | sed -E 's/OpenSSH_([0-9]+)\.([0-9]+).*/\1 \2/' | awk '{print ($1 * 100 + $2 >= 809)}')
for k in web boxed; do ssh-keygen -q -t ed25519 -N '' -f /home/ann/.ssh/$k; done
for p in 2201 2202; do
  ssh-keygen -q -t ed25519 -N '' -f /tmp/host$p
  printf 'Port %s\nListenAddress 127.0.0.1\nHostKey /tmp/host%s\nPidFile none\nUsePAM no\nAuthorizedKeysFile /etc/keys-%%u\nPasswordAuthentication no\nSubsystem sftp %s\n' \
    $p $p "$(find /usr/lib* -name sftp-server | head -1)" >/tmp/sshd$p
  /usr/sbin/sshd -f /tmp/sshd$p -E /tmp/sshd$p.log
  echo "[127.0.0.1]:$p $(cut -d' ' -f1,2 /tmp/host$p.pub)" >>/home/ann/.ssh/known_hosts
done
cat /home/ann/.ssh/web.pub >/etc/keys-eve
{ cat /home/ann/.ssh/web.pub; echo "restrict,pty,command=\"/usr/local/sbin/ai-sudo login\" $(cat /home/ann/.ssh/boxed.pub)"; } >/etc/keys-rita
chmod 644 /etc/keys-*; chown -R ann /home/ann/.ssh; chmod 700 /home/ann/.ssh
install -d -o rita /home/rita/work /home/rita/work/live /home/rita/tool; echo rita-secret >/home/rita/private; chown rita /home/rita/private; chmod 600 /home/rita/private
has "rita" "$(runuser -u ann -- ssh -i /home/ann/.ssh/web -p 2202 rita@127.0.0.1 id -un 2>&1)" # outside the box it opens the other one too
cat >/home/ann/work/ssh.sh <<'T'
say() { echo "$1: $("${@:2}" 2>&1 </dev/null | tr '\n' ' ')"; }
say first ssh web id -un
say again ssh web 'id -un; echo $((40 + 2))'
echo from-the-box >~/work/file; say copy scp ~/work/file web:/tmp/copied
say git git ls-remote ssh://web/tmp/listed.git
say keys ls -A ~/.ssh
# As a client that does not care about the settings: what holds then is the agent.
o="-o BatchMode=yes -o LogLevel=ERROR -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null"
say other-user ssh $o eve@web echo GOT IN
say other-machine ssh $o -p 2202 -i /run/ai-sudo-ssh/web.pub rita@127.0.0.1 echo GOT IN
say other-machine-same-name ssh $o -p 2202 web echo GOT IN
say hop ssh $o -A web "echo \${SSH_AUTH_SOCK:+with the agent}; ssh $o -p 2202 rita@127.0.0.1 echo GOT IN"
say forwarded-key ssh $o -A web "ssh-add -L"
say sign env SSH_AUTH_SOCK=/run/ai-sudo-ssh/agent bash -c 'ssh-add -L | wc -l; echo x | ssh-keygen -Y sign -n git -f /run/ai-sudo-ssh/web.pub >/dev/null && echo GOT IN'
say plug-in env SSH_AUTH_SOCK=/run/ai-sudo-ssh/agent bash -c 'echo | setsid -w ssh-add -s $(find /usr/lib* -name "p11-kit-*.so" -o -name "libc.so.6" | head -1) && echo GOT IN'
say settings bash -c 'echo x >>/run/ai-sudo-ssh/config && echo GOT IN'
say boxed ssh boxed 'id -un; ls -A ~; cat ~/private; sudo -n id; ls /run/ai-sudo-ssh'
say boxed-as-self ssh -tt boxed 'awk "/NoNewPrivs/ {print \$2}" /proc/self/status'
say boxed-forward ssh -o ExitOnForwardFailure=yes -R 0:127.0.0.1:1 boxed echo GOT IN
T
if [[ $ssh_new == 1 ]]; then
  cp -r /srv/site.git /tmp/listed.git; chown -R rita /tmp/listed.git
  opened=$SECONDS
  inbox bash /home/ann/work/ssh.sh >/tmp/ssh.out & pid=$!
  for _ in $(seq 50); do id=$(as ann ai-sudo list | awk '/open SSH to web.*waiting/ {print $1}'); [[ -n "$id" ]] && break; sleep 0.2; done
  [[ -n "$id" && ! -s /tmp/ssh.out ]] || { echo "NOT OK: ssh did not wait for a person"; cat /tmp/ssh.out /tmp/log; exit 1; }
  fresh; got=$(as ann ai-sudo approve "$id" <<<"$(code "$key")"); has "as rita at 127.0.0.1 port 2201, for 1 minutes" "$got"; has ", ok)" "$got"; opened=$SECONDS
  wait "$pid"; got=$(cat /tmp/ssh.out); echo "$got"
  has "first: rita" "$got"; has "again: rita 42" "$got"; has "from-the-box" "$(cat /tmp/copied)"; has "keys: ls: cannot access" "$got"; has "refs/heads/main" "$got"
  has "boxed: rita tool work cat: " "$got"; [[ "$got" != *rita-secret* && "$got" != *"GOT IN"* ]] || { echo "NOT OK: SSH opens more than it should"; exit 1; }
  has "boxed-as-self: 1" "$got"; has "hop: with the agent" "$got"; has "forwarded-key: The agent has no identities" "$got"; has "sign: 2 " "$got"
  [[ $(grep -cE '^(other|hop).*Permission denied|^(sign|plug-in).*(refused|failed)' <<<"$got") == 6 ]] || { echo "NOT OK: refused for another reason"; exit 1; }
  has "push site" "$(at_site 'ai-sudo commands')"; has "ssh boxed   (no code needed)" "$(at_site 'ai-sudo commands')"
  # The time is over: the next one waits again, and a refusal ends it.
  while ((SECONDS < opened + 61)); do sleep 1; done
  inbox ssh web echo GOT IN >/tmp/ssh.out & pid=$!
  for _ in $(seq 50); do id=$(as ann ai-sudo list | awk '/open SSH to web.*waiting/ {print $1}'); [[ -n "$id" ]] && break; sleep 0.2; done
  as ann ai-sudo refuse "$id" >/dev/null; wait "$pid" || true; has "denied" "$(cat /tmp/ssh.out)"
  # The key can't be listed for more than it should.
  sed 's/user = "rita"/user = "root"/' /etc/ai-sudo/rules.toml >/tmp/wrong.toml; chmod 644 /tmp/wrong.toml
  has "not as root" "$(as ann ai-sudo box --rules /tmp/wrong.toml id)"
  sed 's/port = 2201/port = 2203/; s#~/.ssh/boxed#~/work/boxed#' /etc/ai-sudo/rules.toml >/tmp/wrong.toml; cp /home/ann/.ssh/boxed /home/ann/work/; chown ann /home/ann/work/boxed
  got=$(runuser -u ann -- env HOME=/home/ann ai-sudo box --rules /tmp/wrong.toml cat /run/ai-sudo-ssh/config 2>&1)
  has "ssh web is left out: connect to it once yourself" "$got"; has "in a folder that the box shows" "$got"; [[ "$got" != *"Host web"* ]]
  has "ssh_used" "$(cat /tmp/log)"
else
  has "web is left out" "$(runuser -u ann -- env HOME=/home/ann ai-sudo box true 2>&1)"; echo "SSH from the box needs a newer OpenSSH: only the message was checked"
fi
sleep 0.5; [[ -z "$(ls -d /tmp/ai-sudo-ssh-* 2>/dev/null)" ]] && ! pgrep -u ann ssh-agent >/dev/null || { echo "NOT OK: an agent stayed"; ls -lR /tmp/ai-sudo-ssh-*; ps -ef | grep -v "ps -ef" | tail -25; exit 1; }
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
