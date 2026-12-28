# Contributing

Anyone may send a change. The way of working follows the Linux kernel's: small changes, a clear reason, a real person
who signs for each one, and review in the open. Only the place differs: here it is pull requests, not email.

## Before you start
- **A way out of the box, or around the code?** Not here: see [SECURITY.md](SECURITY.md).
- **A bug:** open an issue with the version (`ai-sudo --version`), your Linux, what you did, and what happened.
- **Something new:** open an issue first. This tool stays small, so "no" is a normal answer, and better before the work.

## The rules that a change must keep
1. The box starts empty and shows what is listed. Never the other way round.
2. Linux holds the walls, not the AI's good behaviour. Nothing in the box can approve.
3. Who is asking comes from the kernel, never from the message.
4. A person sees exactly what will run. That, and nothing else, runs, once per code.
5. No shell and no free text in commands: only values listed in the rules.
6. Codes and keys are never logged, and are wiped from memory.
7. No `unsafe` code of our own, and few dependencies. A new one needs a reason in the commit.
8. We say what it does **not** protect. A change that opens or closes a gap changes
   [the threat model](security/THREAT-MODEL.md) too.

## Your change
1. Fork, and make a branch from `main`.
2. **One logical change per commit.** Each one builds and passes on its own. A fix and a clean-up are two commits.
3. Add a check. A bug fix comes with one that fails without it. A new way out that you thought of becomes a check in
   `tests/e2e.sh`, also when it already fails.
4. Run everything: `scripts/ci.sh`. It needs podman and nothing else, and it is what GitHub runs too.
5. Change the README when people would notice the difference.

## The commit message
```
fix: refuse a rule file that others can change

What was wrong, what someone would notice, and why this is the right fix.
How you tested it, if that is not clear from the checks.

Fixes: 1a2b3c4d5e6f ("feat: the commit that brought the bug")
Signed-off-by: Ann Example <ann@example.org>
```

The first line starts with `feat:`, `fix:`, `docs:`, `test:`, `ci:` or `build:` and says what the change does, as an
order ("refuse", not "refused"). `Fixes:` only when it applies.

## Sign your work
Each commit in a pull request ends with your `Signed-off-by` line. `git commit -s` adds it. With it you state the
[Developer Certificate of Origin](https://developercertificate.org/): you wrote this, or may pass it on, under this
project's [license](LICENSE) (MIT), and you know that it stays public, with your name and email address. Use an identity
that people can reach you by. GitHub checks that the line is there. There is nothing else to sign.

## Written with an AI?
Welcome, as in the kernel, with the same conditions:
- **Only a person signs off.** An AI must not add `Signed-off-by`. You do, after you read all of it, and you answer for it.
- **Say so.** Name the tool in the pull request, and which parts it wrote.
- **Be able to explain it** in your own words when asked. If you can't, don't send it.
- A bug that an AI found comes with steps that show it. What you could not test, you say.

Pull requests that nobody read before sending them are closed without a review.

## Review
- The maintainer reads every change and decides: [@AdrielleU](https://github.com/AdrielleU), the only one for now.
- Expect questions. Answer each one, with a change or with a reason. That is about the code, never about you.
- Put corrections into the commit they belong to (`git rebase -i`, then push your branch again), so that the history shows
  finished steps.
- Changes to the walls (`src/walls.rs`), the approval (`src/daemon.rs`, `src/totp.rs`) and SSH (`src/ssh.rs`) take the
  longest. Please bring patience there.
- No answer after two weeks? Write one reminder in the pull request.

## Releases
The maintainer sets the version in `Cargo.toml` and pushes a tag `vX.Y.Z`. GitHub runs all checks again, and only then
publishes the packages with their checksums. Only the latest release gets fixes.

How we treat each other: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
