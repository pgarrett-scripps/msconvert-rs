"""Configure ephemeral CI access without exposing private key material."""
import os
from pathlib import Path
import subprocess

pairs = [("THERMO_KEY", "thermo-reader", "opentfraw"),
         ("TIMS_KEY", "tims-reader", "timsrust-reader")]
if any(not os.environ.get(variable) for variable, _, _ in pairs):
    raise SystemExit("Private reader CI requires the two read-only deploy key secrets")
ssh = Path.home() / ".ssh"
ssh.mkdir(mode=0o700, exist_ok=True)
known = ssh / "reader_known_hosts"
known.write_text((Path(os.environ["ACTION_DIRECTORY"]) / "known_hosts").read_text())
config = []
for variable, alias, repository in pairs:
    identity = ssh / alias
    identity.write_bytes((os.environ[variable].replace("\r\n", "\n").rstrip() + "\n").encode("utf-8"))
    identity.chmod(0o600)
    config.extend([
        f"Host {alias}.github.com", "  HostName github.com", "  User git",
        "  IdentitiesOnly yes", "  StrictHostKeyChecking yes",
        "  HostKeyAlias github.com", f'  IdentityFile "{identity.as_posix()}"',
        f'  UserKnownHostsFile "{known.as_posix()}"', "",
    ])
    subprocess.run([
        "git", "config", "--global",
        f"url.ssh://git@{alias}.github.com/pgarrett-scripps/{repository}.insteadOf",
        f"https://github.com/pgarrett-scripps/{repository}",
    ], check=True)
with (ssh / "config").open("a") as output:
    output.write("\n" + "\n".join(config))
(ssh / "config").chmod(0o600)
with Path(os.environ["GITHUB_ENV"]).open("a") as output:
    output.write("CARGO_NET_GIT_FETCH_WITH_CLI=true\n")
