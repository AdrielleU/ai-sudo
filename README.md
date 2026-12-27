# ai-sudo

Start an AI in a locked box. What it needs beyond the box, it asks for, and you approve with a 6-digit code from your
authenticator app. For Linux, one small program, written in Rust.

**New and not reviewed by anyone else yet.** Read [what it does not protect](security/THREAT-MODEL.md) first.

## How it works
1. `ai-sudo box claude` starts the AI (any command) as you, in a box. It sees the system read-only and the folders you
   list, and nothing else of yours: no keys, no sudo, no other programs or terminals.
2. In the box it runs `ai-sudo ask restart web.service`. Nothing happens yet.
3. Outside the box, in another terminal or tmux window, you run `ai-sudo approve 1`. It shows the exact command and asks
   for your code. A service that runs as root checks the code and runs that command, once.

## Install
Any Linux with systemd, on x86_64 or aarch64:

```
curl -fsSL https://github.com/AdrielleU/ai-sudo/releases/latest/download/ai-sudo-$(uname -m).tar.gz | tar xz
sudo ./ai-sudo/install.sh
```

At the end it offers to connect your authenticator app (see below): do that while no AI runs outside the box. Each release
has checksums (`SHA256SUMS`). The same two lines update it and keep your rules; `sudo ./ai-sudo/uninstall.sh` removes everything.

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

After a change: `sudo /usr/local/sbin/ai-sudo check`, then `sudo systemctl restart ai-sudo`.

Only listed commands with listed values exist; there is no shell. Programs and scripts in them must belong to root, and
only root may be able to change them. `code = false` runs without a person: only for looking.

## Pushing to GitHub
List a project under `[[push]]` (see [the example](dist/rules.example.toml)). In its folder, in the box:
`ai-sudo push site`, or `ai-sudo push site v1.2.3` for a tag. `ai-sudo approve` shows the new commits and what they change,
and pushes exactly those, with your own login. Never by force, and a tag is never moved.

The project's git settings and hooks could start any program, so nothing outside the box runs git in it: the commits are
copied to a clean repository in `/var/lib/ai-sudo-push` first.

## Authenticator app
The install shows a **QR code** and a **secret key**. Scan the QR code with an authenticator
app, or type the secret key into it. Then enter the 6 digits that the app shows, and it is connected.

- Any app for standard codes works: Google Authenticator, Microsoft Authenticator, Aegis, 2FAS, Bitwarden and others.
- There is no SMS and nothing is sent to you: the app and this machine work out the same code from the key and the time.
  So their clocks must be right.
- Keep the app on another device than the one the AI runs on.
- No QR code? Make the window larger (90 columns, 30 lines).
- Not connected during the install, or for another person: `sudo /usr/local/sbin/ai-sudo set-up NAME`.
- New QR code and key: `sudo /usr/local/sbin/ai-sudo set-up NAME --new`. The old one stops working at once.
- A code counts once, for about a minute. 5 wrong ones stop that person's approvals for 15 minutes.

## Not in the box
Podman and Docker, a plain `git push`, SSH, and anything else that needs what was left out. Files outside the listed
folders are gone when the box closes.

## Development
`scripts/ci.sh` runs every check in containers (podman; no Rust needed), on AlmaLinux 10 and 8, Debian 13 and Ubuntu 24.04.
`tests/e2e.sh` tries to get out of the box. MIT license.
