"""Exercise a staged pair using a private temporary home and synthetic commands."""

import hashlib

from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET


def check(home):
    here = Path(__file__).resolve().parent
    data = home / "data"
    data.mkdir()
    root = data / "desktoproomie"
    stub = home / "fixture"
    stub.write_text("""#!/bin/sh
printf '%s\\n' "$0" "$@" > "$HOME/args"
env > "$HOME/child"
echo test-output
exit "${RESULT:-0}"
""")
    profile = home / "fake profile"
    profile.write_bytes(b"synthetic")
    notify = home / "notify-send"
    notify.write_text('#!/bin/sh\necho "$@" >> "$HOME/notifications"\n')
    notify.chmod(0o700)
    subprocess.run(["python3", here / "stage.py", "--output", root, "--home", home,
                    "--client", stub, "--body", stub, "--skeleton", profile, "--atlas", stub,
                    "--driver", stub, "--profile", profile, "--version", "one",
                    "--sha256", hashlib.sha256(profile.read_bytes()).hexdigest()], check=True)
    subprocess.run(["desktop-file-validate", root / "desktoproomie.desktop"], check=True)
    subprocess.run(["xmllint", "--noout", root / "openbox.xml"], check=True)
    subprocess.run(["sh", "-n", root / "desktoproomie"], check=True)
    one = root / "releases/one"
    two = root / "releases/two"
    shutil.copytree(one, two)
    command = home / ".local/bin/desktoproomie"
    command.parent.mkdir(parents=True)
    shutil.copy(root / "desktoproomie", command)
    logs = home / "state/desktoproomie/runs"
    env = {"HOME": str(home), "XDG_CONFIG_HOME": str(home / "config"),
           "XDG_DATA_HOME": str(data), "XDG_STATE_HOME": str(home / "state"),
           "PATH": str(home) + ":/usr/bin:/bin", "DISPLAY": "fixture",
           "DESKTOPROOMIE_DIRECT_MOVEMENT": "ground", "DESKTOPROOMIE_DIRECT_STDIN": "1",
           "DESKTOPROOMIE_SETTINGS": str(home / "alternate"),
           "VK_ICD_FILENAMES": "other"}
    def select(path):
        (root / "next").symlink_to(path)
        (root / "next").replace(root / "current")

    def run(*args, status=0):
        result = subprocess.run([command, *args], env=dict(env, RESULT=str(status)),
                                capture_output=True, check=False)
        assert result.returncode == status, (args, result)
        return (home / "args").read_text().splitlines()

    select(one)
    config = home / "config/desktoproomie/settings.conf"
    assert run("--launch") == [str(one / "desktoproomie-spine-direct"), str(profile), str(stub)]
    child = (home / "child").read_text().splitlines()
    assert f"DESKTOPROOMIE_SETTINGS={config}" in child
    assert "DESKTOPROOMIE_DIRECT_SEMANTICS=1" in child and f"VK_DRIVER_FILES={stub}" in child
    assert not any(x.startswith(("DESKTOPROOMIE_DIRECT_STDIN=", "DESKTOPROOMIE_DIRECT_MOVEMENT=",
                                 "VK_ICD_FILENAMES=")) for x in child)
    run()
    assert "DESKTOPROOMIE_DIRECT_MOVEMENT=ground" in (home / "child").read_text()
    assert run("--send-to-workspace", "4") == [str(one / "desktop-probe"), "--send-to-workspace", "4"]
    assert run("--hide", status=3)[0] == str(one / "desktop-probe")
    select(two)
    assert run("--show")[0] == str(two / "desktop-probe")
    select(one)
    chain = ET.parse(root / "openbox.xml").getroot()
    assert chain.get("key") == "W-v"
    assert "".join(k.get("key") for k in chain) == "tnbhrxsl"
    for k in chain:
        exe, wrapper, *args = shlex.split(k.findtext("action/command"))
        assert exe == str(command) and wrapper == "--desktop-action"
        actual = run(wrapper, *args)
        if args != ["--launch"]:
            assert actual == [str(one / "desktop-probe"), *args]
    assert not (home / "notifications").exists()
    active = logs / "run-000-abcdefgh.active"
    active.touch()
    for i in range(22):
        run("--desktop-action", "--layer", "below")
    run("--desktop-action", "--hide", status=3)
    run("--launch", status=4)
    run("--launch", status=17)
    assert len((home / "notifications").read_text().splitlines()) == 3
    assert active.exists() and len(list(logs.glob("*.log"))) == 20
    assert all(p.stat().st_mode & 0o077 == 0 for p in logs.glob("*.log"))
    assert not config.exists()
    print("PASS isolated launch, control argv, no-owner, duplicate, exit, logs, GUI, selector, rollback, XML and desktop entry")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="daily test ") as scratch:
        check(Path(scratch))
