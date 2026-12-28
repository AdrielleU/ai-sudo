# ai-sudo

Start an AI in a locked box. What it needs beyond the box, it asks for, and you approve with a 6-digit code from your
authenticator app. For Linux, one small program, written in Rust.

**New and not reviewed by anyone else yet.** Read [what it does not protect](security/THREAT-MODEL.md) first.

## Without and with ai-sudo
An AI that you start in a terminal runs as you. Its own permission questions are part of the same program, so they help
against mistakes, but they are not a wall. With ai-sudo, Linux holds the wall.

| The AI wants to | Without: `claude` | With: `ai-sudo claude` |
|---|---|---|
| Work in the projects you list | Yes | Yes |
| Use the internet | Yes | Yes |
| Read your SSH keys, logins and other files | Yes, all that you can read | No, they are not there |
| Change a folder that you list as read-only | Yes | No |
| Reach your other programs, terminals and tmux | Yes | No |
| Use `sudo` | Yes, once it has your password or `sudo` does not ask | No, not even with the password |
| Run a root command that you listed | Same as above | Only after your 6-digit code, that one command, once |
| SSH to a server | Yes, to all that your keys open | Only listed ones, after your code; the key stays outside |
| `git push` | Yes, with your login | Only listed projects, the commits you saw, after your code |
| Approve its own request | - | No, not even with a right code |
| Leave a program running after you close it | Yes | No |

The same in a terminal, without:

```
$ ls ~/.ssh
config  id_ed25519  id_ed25519.pub  known_hosts
```

And with, in the box:

```
$ ls ~/.ssh
ls: cannot access '/home/ann/.ssh': No such file or directory
$ sudo id
sudo: The "no new privileges" flag is set, which prevents sudo from running as root.
$ ai-sudo ask restart web.service
1  /usr/bin/systemctl restart web.service  (asked by ann, waiting for a person)
A person approves it with: ai-sudo approve 1
```

You, in another window:

```
$ ai-sudo approve 1
As root, exactly this:

  /usr/bin/systemctl restart web.service

Asked by ann.
Code from your authenticator app: 492039
1  /usr/bin/systemctl restart web.service  (asked by ann, ok)
```

What you give up: Docker and Podman do not work in the box, nor SSH to machines that are not listed. What it can't stop: scripts that the AI wrote and that you
then run outside the box, and anything in the folders you list. More: [what it does not protect](security/THREAT-MODEL.md).

## How it works
1. `ai-sudo claude` starts the AI (or any other program) as you, in a box. It sees the system read-only and the folders you
   list, and nothing else of yours: no keys, no sudo, no other programs or terminals.
2. In the box it runs `ai-sudo ask restart web.service`. Nothing happens yet.
3. Outside the box, in another terminal or tmux window, you run `ai-sudo approve 1`. It shows the exact command and asks
   for your code. A service that runs as root checks the code and runs that command, once.

## Install
For x86_64 and aarch64, on any Linux with systemd. While you connect your authenticator app (see below), let no AI run
outside the box.

**AlmaLinux, Rocky, RHEL, CentOS Stream, Fedora:**

```
sudo dnf install https://github.com/AdrielleU/ai-sudo/releases/latest/download/ai-sudo-$(uname -m).rpm
sudo ai-sudo set-up
```

The first line installs it, the second starts it and connects your authenticator app. Update: the first line again; your
rules stay. Remove: `sudo dnf remove ai-sudo`; your rules stay in `/etc/ai-sudo`. The package is not signed.

**Debian, Ubuntu and others:**

```
curl -fsSL https://github.com/AdrielleU/ai-sudo/releases/latest/download/ai-sudo-$(uname -m).tar.gz | tar xz
sudo ./ai-sudo/install.sh
```

At the end it offers to connect your authenticator app. The same two lines update it and keep your rules;
`sudo ./ai-sudo/uninstall.sh` removes everything. Installed this way, the program is `/usr/local/sbin/ai-sudo`: use that
where this page says `sudo ai-sudo` or `/usr/bin/ai-sudo`.

Each release has checksums (`SHA256SUMS`).

## Rules
`/etc/ai-sudo/rules.toml`, which only root can change. The box starts empty, so first list what the AI may see. For Claude
Code, with its settings in a folder of their own (`export CLAUDE_CONFIG_DIR=~/.claude`):

```toml
askers = ["ann"]
approvers = ["ann"]

[box]
write = ["~/projects", "~/.claude"]
read = ["~/.local/bin", "~/.local/share/claude", "~/.gitconfig"]
keep_env = ["CLAUDE_CONFIG_DIR"]

[[command]]
name = "restart"
run = ["/usr/bin/systemctl", "restart", "{service}"]
values.service = ["web.service", "mail.service"]
```

After a change: `sudo ai-sudo check`, then `sudo systemctl restart ai-sudo`.

Only listed commands with listed values exist; there is no shell. Programs and scripts in them must belong to root, and
only root may be able to change them. `code = false` runs without a person: only for looking.

## SSH to your servers
List a machine, and connect to it once yourself, so that its identity is known:

```toml
[[ssh]]
name = "web"
host = "10.0.0.5"
user = "ann"
key = "~/.ssh/web"
minutes = 60
```

In the box `ssh web` then works, and so do `scp` and git to it. The first time it waits up to 2 minutes for you:
`ai-sudo approve`, with your code. After that, new connections are possible for that many minutes, from all your boxes.

- The key is not in the box: it is in an SSH agent outside, which only signs for this machine and this user. It does not
  work for another server, nor from that server to the next.
- `root` and `git` as the user are refused. An open connection stays open when the time is over.
- With `code = false` no person is asked: only for a key that can do little.
- The machine with the box needs OpenSSH 8.9 or newer. The server can be older.

**There, the AI can do all that this login can.** So give it a key of its own, and install ai-sudo on the server too, with
`[box]` rules there. In the server's `~/.ssh/authorized_keys`, put this before the key:

```
restrict,pty,command="/usr/bin/ai-sudo login" ssh-ed25519 AAAA...
```

Whoever comes in with that key is then in a box there, and asks for more with `ai-sudo ask`, as here.

## Pushing to GitHub
List a project under `[[push]]` (see [the example](dist/rules.example.toml)). In its folder, in the box:
`ai-sudo push site`, or `ai-sudo push site v1.2.3` for a tag. `ai-sudo approve` shows the new commits and what they change,
and pushes exactly those, with your own login. Never by force, and a tag is never moved.

The project's git settings and hooks could start any program, so nothing outside the box runs git in it: the commits are
copied to a clean repository in `/var/lib/ai-sudo-push` first.

## Authenticator app
The set-up shows a **QR code** and a **secret key**. Scan the QR code with an authenticator
app, or type the secret key into it. Then enter the 6 digits that the app shows, and it is connected.

- Any app for standard codes works: Google Authenticator, Microsoft Authenticator, Aegis, 2FAS, Bitwarden and others.
- There is no SMS and nothing is sent to you: the app and this machine work out the same code from the key and the time.
  So their clocks must be right.
- Keep the app on another device than the one the AI runs on.
- No QR code? Make the window larger (90 columns, 30 lines).
- For another person on the approvers list: `sudo ai-sudo set-up NAME`.
- New QR code and key: `sudo ai-sudo set-up NAME --new`. The old one stops working at once.
- A code counts once, for about a minute. 5 wrong ones stop that person's approvals for 15 minutes.

## Not in the box
Podman and Docker, a plain `git push`, SSH to machines that are not listed, and anything else that needs what was left out. Files outside the listed
folders are gone when the box closes.

## Development
`scripts/ci.sh` runs every check in containers (podman; no Rust needed), on AlmaLinux 10 and 8, Debian 13 and Ubuntu 24.04.
`tests/e2e.sh` tries to get out of the box. MIT license.
