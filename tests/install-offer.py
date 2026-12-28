"""Installs in a throwaway machine as a person would, in a terminal: says yes, reads the key, types the code.

install-offer.py MACHINE ANSWER ("package": installed as a package, so there is only the set-up)"""

import base64, fcntl, hashlib, hmac, os, pty, re, struct, sys, termios, time

pid, fd = pty.fork()
if pid == 0:
    fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", 45, 130, 0, 0))
    start = ["ai-sudo", "set-up"] if sys.argv[2] == "package" else ["/new/install.sh"]
    os.execvp("podman", ["podman", "exec", "-it", "-e", "SUDO_USER=ann", sys.argv[1], *start])
seen = ""


def until(text):
    global seen
    end = time.time() + 30
    while text not in seen:
        assert time.time() < end, f"waited for {text!r}, got: {seen}"
        try:
            seen += os.read(fd, 4096).decode(errors="replace")
        except OSError:
            sys.exit(f"it ended before {text!r}, got: {seen}")


if sys.argv[2] != "package":
    until("[Y/n] ")
    os.write(fd, sys.argv[2].encode() + b"\n")
if sys.argv[2] == "n":
    until("Later, connect")
else:
    until("shows now: ")
    os.write(fd, b"000\n")
    until("then type it: ")
    key = re.search(r"^([A-Z2-7]{32})\r?$", seen, re.M)[1]
    digest = hmac.new(base64.b32decode(key), struct.pack(">Q", int(time.time()) // 30), hashlib.sha1).digest()
    at = digest[19] & 15
    os.write(fd, b"%06d\n" % ((struct.unpack(">I", digest[at : at + 4])[0] & 0x7FFFFFFF) % 1000000))
    until("ai-sudo claude")
    assert "ok: ann approves with this app" in seen, seen
os.waitpid(pid, 0)
print("ok")
