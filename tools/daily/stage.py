"""Prepare an unselected pair and owner-managed desktop files in a new directory."""

import argparse
import hashlib
import os
from pathlib import Path
import re
import shlex
import shutil
import xml.etree.ElementTree as ET


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def stage(args):
    os.umask(0o077)
    out = args.output
    if not re.fullmatch("[a-zA-Z0-9][a-zA-Z0-9._-]*", args.version):
        raise ValueError("Invalid release name")
    launcher = args.home / ".local/bin/desktoproomie"
    if not launcher.is_absolute() or not re.fullmatch(r"[A-Za-z0-9_./ -]+", str(launcher)):
        raise ValueError("Use an absolute home with ordinary path characters")
    inputs = [args.skeleton, args.atlas, args.profile, args.driver]
    for path in inputs + [args.client, args.body]:
        if not path.is_absolute() or not path.is_file() or any(c in str(path) for c in "\r\n"):
            raise ValueError(f"Expected absolute file path {path}")
    if digest(args.profile) != args.sha256:
        raise ValueError("Wrong profile identity")
    out.mkdir()
    release = out / "releases" / args.version
    release.mkdir(parents=True)
    for path, name in ((args.client, "desktop-probe"), (args.body, "desktoproomie-spine-direct")):
        target = release / name
        shutil.copyfile(path, target)
        target.chmod(0o500)
    (release / "inputs").write_text("".join(f"{p}\n" for p in inputs + [args.sha256]))
    (release / "SHA256SUMS").write_text(
        "".join(f"{digest(p)}  {p.name}\n" for p in sorted(release.iterdir()))
    )
    shutil.copyfile(Path(__file__).with_name("desktoproomie"), out / "desktoproomie")
    (out / "desktoproomie").chmod(0o700)
    (out / "desktoproomie.desktop").write_text(
        f"""[Desktop Entry]
Type=Application
Name=DesktopRoomie
Exec="{launcher}" --launch
TryExec={launcher}
Icon=applications-accessories
Terminal=false
StartupNotify=false
Categories=Utility;
"""
    )
    chain = ET.Element("keybind", key="W-v")
    for key, action in (
        ("t", "--bring-top"), ("n", "--layer normal"), ("b", "--layer below"),
        ("h", "--bring-here"), ("r", "--recover"), ("x", "--hide"),
        ("s", "--show"), ("l", "--launch"),
    ):
        binding = ET.SubElement(chain, "keybind", key=key)
        execute = ET.SubElement(binding, "action", name="Execute")
        ET.SubElement(execute, "command").text = f"{shlex.quote(str(launcher))} --desktop-action {action}"
        ET.SubElement(ET.SubElement(execute, "startupnotify"), "enabled").text = "no"
    ET.indent(chain)
    (out / "openbox.xml").write_text(ET.tostring(chain, encoding="unicode") + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("output", "home", "client", "body", "skeleton", "atlas", "profile", "driver"):
        parser.add_argument("--" + option, type=Path, required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--sha256", required=True)
    stage(parser.parse_args())
