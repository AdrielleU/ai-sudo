# ai-sudo

What it is and how it works: README.md. What it does not protect: security/THREAT-MODEL.md.

- All checks, same as CI: `scripts/ci.sh`. Release: the version in `Cargo.toml` and `windows/Cargo.toml`, then a tag `vX.Y.Z`.
- `windows/` is its own small program (`--native`, `--wsl`). GitHub's Windows 11 tries its lock with `tests/windows.ps1`.
- How changes are made: CONTRIBUTING.md. An AI never adds `Signed-off-by`, and says that it helped.
- This repo is public: no names, machines or private paths of an installation.
- The AI runs as the person, in the box (`src/walls.rs`). No separate user for it: decided 2026-12-27.
- The box starts empty and shows what is listed. Never the other way round (everything, minus a list).
- Two doors: the box has only the one for asking. Who is talking comes from the kernel, never from the message.
- A code is used up on disk before the command starts, and is never logged. Codes and keys are wiped from memory.
- No shell, no free text in commands: only values listed in the rules.
- Every new way out that we think of becomes a check in `tests/e2e.sh` (only runs in a container).
- Few dependencies, no `unsafe` of our own.
