# ai-sudo

Start an AI in a locked box. What it needs beyond the box, it asks for, and you approve with a 6-digit code from your
authenticator app. For Linux, and Windows 11 with [some limits](#install). One small program, written in Rust.

**New and not reviewed by anyone else yet.** Read [what it does not protect](security/THREAT-MODEL.md) first. Reviews are
[very welcome](CONTRIBUTING.md).

## Why: a guardrail is a promise, this is a restriction
Most safety around an AI is a guardrail: instructions, and permission questions that the AI program asks itself. They
help against mistakes. But an AI that is tricked by a web page, or that goes its own way, is on the same side as those
guardrails, and has all that you have. ai-sudo does not ask the AI to behave. The Linux kernel holds the walls, and what
goes beyond them needs a code from a device that the AI can't reach.

**"But I run it in a virtual machine."** That protects the computer around it, and it is a good idea. But what you put in
the machine so that the AI can work (SSH keys, the GitHub login, `sudo`, the way to your servers) is all within its reach.
ai-sudo works inside the virtual machine, around the AI:

| If the AI turns against you | Guardrails only | In a virtual machine | ai-sudo, in a virtual machine or not |
|---|---|---|---|
| What holds it back | The AI program itself | The wall around the machine | The Linux kernel, around the AI |
| The computer around the machine | - | Protected, except what you share | - (use both) |
| Your keys and logins on that machine | Open to it | Open to it | Not there |
| Your servers | All that your keys open | All that your keys open | Only listed ones, after your code |
| Root on that machine | If it can use `sudo` | If it can use `sudo` | Only listed commands, each after your code |
| Staying after you close it | Yes | Yes | No, all its programs end |

**This makes a takeover much smaller. It does not make it impossible.** Such an AI can still damage the folders that you
listed, send what it sees there to the internet, write code that does harm once you run it elsewhere, or use a hole in the
Linux kernel. So list little, read before you approve, keep backups, and use a virtual machine as a second wall.

## Without and with ai-sudo
An AI that you start in a terminal runs as you:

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

What you give up: Docker and Podman do not work in the box, nor SSH to machines that are not listed.

## How it works
1. `ai-sudo claude` starts the AI (or any other program) as you, in a box. It sees the system read-only and the folders you
   list, and nothing else of yours: no keys, no sudo, no other programs or terminals.
2. In the box it runs `ai-sudo ask restart web.service`. Nothing happens yet.
3. Outside the box, in another terminal or tmux window, you run `ai-sudo approve 1`. It shows the exact command and asks
   for your code. A service that runs as root checks the code and runs that command, once.

## Install
| Your system | What to use |
|---|---|
| AlmaLinux, Rocky, RHEL, CentOS Stream, Fedora | `.rpm` |
| Debian, Ubuntu | `.deb` |
| Any other Linux with systemd | `.tar.gz` |
| Windows 11 | `.exe` for the lock of Windows itself, or the Linux inside Windows (WSL2): see below |
| macOS | Not possible directly: the walls are part of Linux. Use a Linux virtual machine there |

All for x86_64 (Intel, AMD) and aarch64 (ARM), from [the latest release](https://github.com/AdrielleU/ai-sudo/releases/latest).
While you connect your authenticator app (see below), let no AI run outside the box.

**AlmaLinux, Rocky, RHEL, CentOS Stream, Fedora:**

```
sudo dnf install https://github.com/AdrielleU/ai-sudo/releases/latest/download/ai-sudo-$(uname -m).rpm
sudo ai-sudo set-up
```

**Debian, Ubuntu:**

```
curl -fLO https://github.com/AdrielleU/ai-sudo/releases/latest/download/ai-sudo-$(uname -m).deb
sudo apt install ./ai-sudo-$(uname -m).deb
sudo ai-sudo set-up
```

`set-up` starts it and connects your authenticator app. To update, install the new package the same way: your rules stay.
Remove it with `sudo dnf remove ai-sudo` or `sudo apt remove ai-sudo`: your rules stay in `/etc/ai-sudo`. The packages are
not signed; each release has checksums (`SHA256SUMS`).

**Any other Linux:**

```
curl -fsSL https://github.com/AdrielleU/ai-sudo/releases/latest/download/ai-sudo-$(uname -m).tar.gz | tar xz
sudo ./ai-sudo/install.sh
```

At the end it offers to connect your authenticator app. The same two lines update it and keep your rules;
`sudo ./ai-sudo/uninstall.sh` removes everything. Installed this way, the program is `/usr/local/sbin/ai-sudo`: use that
where this page says `sudo ai-sudo` or `/usr/bin/ai-sudo`.

**Windows 11**, two ways. `ai-sudo --native claude` and `ai-sudo --wsl claude` choose one; without them `use` in your
rules decides.

| | `--native` | `--wsl` |
|---|---|---|
| The wall | Windows itself ([Microsoft's MXC](https://github.com/microsoft/mxc), new too) | The ai-sudo box, in the Linux inside Windows |
| Windows programs in it | Yes, but not Git Bash: Claude Code uses PowerShell | No |
| Root commands, SSH and pushes after your code | Not yet: they are simply not possible | Yes |
| Your files, SSH keys and logins | Only the folders you list | Only the folders you list |
| What it can read anyway | Windows' own folders, and your part of the registry: settings made with `setx` too | The system of that Linux |
| Needs | Windows 11 24H2 or newer, with its updates | WSL2, and ai-sudo installed there |

Install, in PowerShell (on a computer with an ARM processor: `aarch64` instead of `x86_64`):

```
$to = "$env:LOCALAPPDATA\Programs\ai-sudo"; mkdir -Force $to
curl.exe -fL -o "$to\ai-sudo.exe" https://github.com/AdrielleU/ai-sudo/releases/latest/download/ai-sudo-x86_64.exe
[Environment]::SetEnvironmentVariable('PATH', [Environment]::GetEnvironmentVariable('PATH', 'User') + ";$to", 'User')
```

Open a new PowerShell. The first `ai-sudo claude` makes your rules, `%APPDATA%\ai-sudo\rules.toml`: list your projects
there, and start it again in one of them. `ai-sudo check` says if your Windows can do it. Tried by our checks on Windows 11
with an ARM processor; for `x86_64` the program is built, but nobody has tried the lock there yet.

**For `--wsl`**, once in PowerShell:

```
wsl --install -d Ubuntu-24.04
```

Open "Ubuntu" from the start menu, and there install the AI, and ai-sudo as for Ubuntu above. From then on, start it in
Ubuntu with `ai-sudo claude`, or in PowerShell, in the folder of your project, with `ai-sudo --wsl claude`.

- Your Windows folders are under `/mnt/c`. List the ones that the AI needs, like `"/mnt/c/Users/ann/projects"`. Folders
  in the Linux itself are faster.
- From the box no Windows program can be started, so tools that exist only for Windows do not work there.

## Other AIs
`ai-sudo` starts any program in the box, with its arguments: `ai-sudo codex`, `ai-sudo gemini`. Under `[box]`, list the
folder where it keeps its login and settings. If it is installed in your home folder or in `/opt`, list that under `read`.

| AI | Start | `write` | Good to know |
|---|---|---|---|
| Claude Code | `ai-sudo claude` | `~/.claude` | See Rules below |
| OpenAI Codex | `ai-sudo codex --dangerously-bypass-approvals-and-sandbox` | `~/.codex` | Its own sandbox can't run in a box, so it has to be off here. Never use that option without ai-sudo |
| Gemini CLI | `ai-sudo gemini` | `~/.gemini` | |
| OpenCode | `ai-sudo opencode` | `~/.config/opencode`, `~/.local/share/opencode`, `~/.local/state` | |
| GitHub Copilot CLI | `ai-sudo copilot` | `~/.copilot` | |
| Ollama | `ai-sudo ollama run MODEL` | `~/.ollama` | Its service runs outside the box, as before. Other AIs in the box can use it too, at `localhost:11434` |

Checked: Claude Code and Ollama at work in the box, the others only that they start. Tell us what is missing.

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

## Contributing
Changes, questions and attempts to break it are welcome: [CONTRIBUTING.md](CONTRIBUTING.md). A way out of the box goes to
[SECURITY.md](SECURITY.md), not into an issue. `scripts/ci.sh` runs every check in containers (podman; no Rust needed), on
AlmaLinux 10 and 8, Debian 13 and Ubuntu 24.04, and `tests/e2e.sh` tries to get out of the box. MIT license.
