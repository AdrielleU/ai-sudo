# Threat model

Protects: your keys, your other programs and root on the machine, from an AI that is not trusted to hold back.

| Attempt | What stops it |
|---|---|
| Reading keys, logins, other projects | they are not in the box; only listed folders are |
| Undoing the walls | a second namespace without rights over the first; no further ones; no new powers (sudo) |
| Leaving a link behind, to be shown something else next time | links in a folder that the box may change are refused |
| Reaching other programs or terminals | own processes, terminals, `/tmp` and `/run` |
| From a virtual machine to the computer around it | the direct line (vsock) is closed; under Windows (WSL2) no Windows program starts |
| Typing into the person's terminal | those calls are closed |
| Approving its own request | the box has no door for it; the service also checks that the caller is in no box or container |
| An old or leaked code | counts once, for about a minute |
| Another command than the person saw | fixed when asked, compared with what was shown; only listed values; no shell |
| Changing a script on the list | it must belong to root, folders above it too; checked again just before it runs |
| Pushing something else than the person saw, or by force | the exact commit is fixed when asked; git refuses when the server has moved on |
| Git settings or hooks that run outside the box | nobody outside runs git in the AI's folder; its reading side runs in a box |
| Using SSH keys for more than the listed machines | they stay in an agent outside, tied to the server's identity and one user; it signs nothing else, forwards nowhere and loads no plug-ins |
| Connecting without a person | the agent asks the service before each use; it is open only for the listed minutes after a code |
| Guessing codes, or keeping the person out | 5 tries in 15 minutes; connections are limited per door |

## Windows, `--native`
The wall is Microsoft's (MXC, ProcessContainer), and ai-sudo decides what is listed. `tests/windows.ps1` tries on Windows
11: reading unlisted files, also through links; changing read-only folders and the rules; the registry's start-up list,
planned tasks and saved passwords; administrator rights; ending other programs; services of this computer; staying after
the end. Keys that a program typed into your window are thrown away before your own shell reads them. The approvals by code
do not exist there. It can read your part of the registry, and what it may read or write outside your home folder is
decided by the rights that Windows gives to every app container.

## Not protected
- An AI started without the box. It has everything the person has, except the code.
- **What the AI wrote and the person then runs outside the box**: scripts, build files, git hooks, and the AI's own settings
  when it is later started without the box.
- What the login on a listed machine can do there, and connections that are still open when the time is over. A key with
  `ai-sudo login` on the server puts that end in a box too.
- What a listed command does with content the AI made: deploying its code runs its code, and so does pushing it where GitHub runs it. The person is told when `.github` changes.
- The network: the box has the internet and the services of this machine and the home network. On a desktop also programs
  that listen on an abstract socket, such as X11.
- Windows around a Linux in it (WSL2): whoever is signed in to Windows is root in that Linux, without a password.
- What is in the listed folders, the AI's own login included.
- A person who approves without reading; a stolen authenticator key; root; a hole in the Linux kernel.
