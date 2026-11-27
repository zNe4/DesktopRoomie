#!/usr/bin/env python3
"""DR-W02 I1: deterministic, raw-byte local verification. No acceptance authority."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import zlib

VERSION = "1"
MODES = {"100644", "100755", "120000"}
HEX = re.compile(r"[0-9a-f]{40}\Z")


class Problem(Exception):
    def __init__(self, message, outcome="BLOCKED"):
        super().__init__(message)
        self.outcome = outcome


def require(ok, message, outcome="BLOCKED"):
    if not ok:
        raise Problem(message, outcome)


def oid(value):
    require(isinstance(value, str) and HEX.fullmatch(value), "Expected full lowercase SHA-1 ID")
    return value


def relpath(value):
    require(isinstance(value, str) and value and not value.startswith("/"), "Invalid relative path")
    require(not any(ord(c) < 32 or ord(c) == 127 or c == "\\" for c in value),
            "Unsupported path: " + ascii(value))
    require(all(p and p not in (".", "..") and p.lower() != ".git" for p in value.split("/")),
            "Unsupported path: " + ascii(value))
    try:
        value.encode("utf-8", "strict")
    except UnicodeError as exc:
        raise Problem("Non-UTF-8 path") from exc
    return value


def absolute(value):
    p = Path(os.path.abspath(value))
    require(".." not in Path(value).parts, "Parent traversal is unsupported")
    return p


def dirfd(path):
    """Open every directory component without following symlinks."""
    p = absolute(path)
    fd = os.open("/", os.O_RDONLY | os.O_DIRECTORY)
    try:
        for part in p.parts[1:]:
            nxt = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=fd)
            os.close(fd)
            fd = nxt
        return fd
    except BaseException:
        os.close(fd)
        raise


def readleaf(root, name, missing=False):
    """Return (Git mode, raw bytes); never traverse a directory or leaf link."""
    relpath(name)
    fd = dirfd(root)
    try:
        parts = name.split("/")
        for part in parts[:-1]:
            try:
                nxt = os.open(part, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=fd)
            except FileNotFoundError:
                if missing:
                    return None
                raise
            os.close(fd)
            fd = nxt
        try:
            before = os.stat(parts[-1], dir_fd=fd, follow_symlinks=False)
        except FileNotFoundError:
            if missing:
                return None
            raise
        if stat.S_ISLNK(before.st_mode):
            data = os.fsencode(os.readlink(parts[-1], dir_fd=fd))
            mode = "120000"
        elif stat.S_ISREG(before.st_mode):
            f = os.open(parts[-1], os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd)
            with os.fdopen(f, "rb") as stream:
                opened = os.fstat(stream.fileno())
                require(stat.S_ISREG(opened.st_mode) and (opened.st_dev, opened.st_ino) ==
                        (before.st_dev, before.st_ino), "File replaced during read")
                data = stream.read()
                after = os.fstat(stream.fileno())
                require((opened.st_size, opened.st_mtime_ns, opened.st_ctime_ns) ==
                        (after.st_size, after.st_mtime_ns, after.st_ctime_ns), "File changed during read")
            mode = "100755" if before.st_mode & stat.S_IXUSR else "100644"
        elif stat.S_ISDIR(before.st_mode) and missing:
            return None  # Candidate enumeration must account for all replacements.
        else:
            raise Problem("Unsupported file representation: " + ascii(name))
        after = os.stat(parts[-1], dir_fd=fd, follow_symlinks=False)
        require((before.st_ino, before.st_dev, before.st_mode, before.st_size,
                 before.st_mtime_ns, before.st_ctime_ns) ==
                (after.st_ino, after.st_dev, after.st_mode, after.st_size,
                 after.st_mtime_ns, after.st_ctime_ns), "File changed during capture")
        return mode, data
    finally:
        os.close(fd)


def readfile(path):
    p = absolute(path)
    mode, data = readleaf(p.parent, p.name)
    require(mode != "120000", "Evidence/input symlink rejected")
    return data


def unique(pairs):
    result = {}
    for k, v in pairs:
        require(k not in result, "Duplicate JSON field: " + k)
        result[k] = v
    return result


def load(path):
    try:
        return json.loads(readfile(path), object_pairs_hook=unique)
    except (ValueError, UnicodeError) as exc:
        raise Problem("Malformed JSON: " + str(exc)) from exc


def keys(value, expected):
    require(type(value) is dict and set(value) == set(expected), "Missing/unknown schema fields")


def assignment(path):
    a = load(path)
    keys(a, ("schema_version", "mission", "specification", "repository", "allowed_changes",
             "required_changes", "remote_required"))
    require(type(a["schema_version"]) is int and a["schema_version"] == 1, "Unknown assignment schema")
    require(isinstance(a["mission"], str) and a["mission"].strip(), "Missing mission")
    keys(a["specification"], ("path", "revision"))
    relpath(a["specification"]["path"])
    require(isinstance(a["specification"]["revision"], str) and a["specification"]["revision"],
            "Missing specification revision")
    keys(a["repository"], ("origin_url", "branch", "base_commit"))
    for k in ("origin_url", "branch"):
        require(isinstance(a["repository"][k], str) and a["repository"][k], "Invalid repository field")
    oid(a["repository"]["base_commit"])
    require(type(a["remote_required"]) is bool, "remote_required must be boolean")
    for k in ("allowed_changes", "required_changes"):
        require(type(a[k]) is list and len(a[k]) == len(set(a[k])), "Invalid path inventory")
        for p in a[k]:
            relpath(p)
    require(set(a["required_changes"]) <= set(a["allowed_changes"]), "Required paths not allowed")
    return a


def environment(isolated=False):
    env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
    env.update(GIT_OPTIONAL_LOCKS="0", GIT_NO_REPLACE_OBJECTS="1", LC_ALL="C",
               GIT_TERMINAL_PROMPT="0", GIT_NO_LAZY_FETCH="1", GIT_CONFIG_NOSYSTEM="1" if isolated else "0")
    if isolated:
        env.update(GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_SYSTEM="/dev/null",
                   GIT_ATTR_NOSYSTEM="1")
    return env


def git(root, *args, data=None, isolated=False, index=None, allow_failure=False):
    env = environment(isolated)
    if index:
        env["GIT_INDEX_FILE"] = str(index)
    prefix = ["git", "--no-replace-objects", "-c", "core.fsmonitor=false", "-c",
              "core.hooksPath=/dev/null", "-c", "gc.auto=0", "-c", "maintenance.auto=false"]
    prefix += ["--git-dir=" + str(root)] if isolated else ["-C", str(root)]
    proc = subprocess.run(prefix + list(args), input=data, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, env=env, check=False)
    if proc.returncode and not allow_failure:
        raise Problem("Git failed (" + args[0] + "): " + proc.stderr.decode("utf-8", "backslashreplace"))
    return proc if allow_failure else proc.stdout


def textgit(root, *args):
    return git(root, *args).decode("utf-8", "strict").strip()


def newdir(path, exclusions):
    p = absolute(path)
    for item in exclusions:
        q = absolute(item)
        require(not p.is_relative_to(q) and not q.is_relative_to(p), "Output overlaps repository/evidence input")
    fd = dirfd(p.parent)
    os.close(fd)
    # Endpoint commands have no --repo: discover worktrees, metadata and bare
    # repositories. --show-toplevel alone fails inside .git and bare repositories.
    require(".git" not in p.parts, "Output is inside Git metadata")
    probe = git(p.parent, "rev-parse", "--absolute-git-dir", allow_failure=True)
    require(probe.returncode != 0, "Output parent is inside a Git repository or metadata")
    require(b"not a git repository" in probe.stderr, "Cannot establish output isolation")
    fd = dirfd(p.parent)
    try:
        os.mkdir(p.name, 0o700, dir_fd=fd)
    finally:
        os.close(fd)
    return p


def write(path, data):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "wb") as stream:
        stream.write(data)


def jsonbytes(value):
    return (json.dumps(value, sort_keys=True, indent=2, ensure_ascii=True) + "\n").encode()


class Store:
    def __init__(self, path, create=False):
        self.path = absolute(path)
        if create:
            self.path.mkdir(mode=0o700)
            git(self.path, "init", "--bare", "--object-format=sha1", "--template=", str(self.path), isolated=True)
        fd = dirfd(self.path)
        os.close(fd)
        require(not (self.path / "objects/info/alternates").exists(), "Alternates are unsupported")

    def put(self, kind, data):
        return oid(git(self.path, "hash-object", "-w", "--stdin", "--no-filters", "-t", kind,
                       data=data, isolated=True).decode().strip())

    def get(self, identity, kind):
        oid(identity)
        raw = readfile(self.path / "objects" / identity[:2] / identity[2:])
        try:
            d = zlib.decompressobj()
            content = d.decompress(raw) + d.flush()
            require(d.eof and not d.unused_data, "Invalid object compression")
            header, data = content.split(b"\0", 1)
        except (ValueError, zlib.error) as exc:
            raise Problem("Malformed retained object") from exc
        require(header == kind.encode() + b" " + str(len(data)).encode(), "Wrong object type/size")
        require(hashlib.sha1(content).hexdigest() == identity, "Altered retained object")
        return data

    def tree(self, entries):
        nodes = {}
        for path, (mode, blob) in sorted(entries.items()):
            relpath(path)
            require(mode in MODES, "Unsupported mode")
            node = nodes
            parts = path.split("/")
            for part in parts[:-1]:
                node = node.setdefault(part, {})
                require(type(node) is dict, "File/directory collision")
            require(parts[-1] not in node, "Duplicate tree path")
            node[parts[-1]] = (mode, blob)

        def build(node):
            records = []
            for name, value in node.items():
                if type(value) is dict:
                    mode, typ, identity = "040000", "tree", build(value)
                else:
                    mode, identity = value
                    typ = "blob"
                records.append(f"{mode} {typ} {identity}\t{name}".encode() + b"\0")
            return oid(git(self.path, "mktree", "-z", data=b"".join(records), isolated=True).decode().strip())
        return build(nodes)

    def entries(self, identity, target=None):
        entries = {}

        def walk(tree, prefix):
            data = self.get(tree, "tree")
            pos = 0
            while pos < len(data):
                end = data.index(b"\0", pos)
                mode, name = data[pos:end].split(b" ", 1)
                require(len(data) >= end + 21, "Truncated tree")
                blob = data[end + 1:end + 21].hex()
                pos = end + 21
                name = name.decode("utf-8", "strict")
                require("/" not in name, "Slash in tree component")
                path = relpath(prefix + name)
                if mode == b"40000":
                    walk(blob, path + "/")
                else:
                    m = mode.decode()
                    require(m in MODES and path not in entries, "Unsupported/duplicate tree entry")
                    payload = self.get(blob, "blob")
                    if target is not None:
                        require(target.put("blob", payload) == blob, "Blob reconstruction mismatch")
                    entries[path] = (m, blob)
        walk(oid(identity), "")
        if target is not None:
            require(target.tree(entries) == identity, "Noncanonical/incorrect retained tree")
        return entries


def base_entries(repo, base, store):
    records = git(repo, "ls-tree", "-rz", "--full-tree", base).split(b"\0")
    entries = {}
    for record in filter(None, records):
        meta, path = record.split(b"\t", 1)
        mode, typ, identity = meta.decode().split()
        path = relpath(path.decode("utf-8", "strict"))
        require(mode in MODES and typ == "blob", "Unsupported baseline entry")
        data = git(repo, "cat-file", "blob", oid(identity))
        require(store.put("blob", data) == identity, "Baseline object mismatch")
        entries[path] = (mode, identity)
    return entries


def repo_check(repo, a, live=True):
    fd = dirfd(repo)
    os.close(fd)
    fd = dirfd(repo / ".git")
    os.close(fd)
    require(textgit(repo, "rev-parse", "--show-toplevel") == str(repo), "repo must be actual root")
    require(textgit(repo, "rev-parse", "--is-bare-repository") == "false", "Bare repo unsupported")
    require(textgit(repo, "rev-parse", "--show-object-format") == "sha1", "Unsupported object format")
    partial = git(repo, "config", "--get-regexp", r"^(extensions\.partialclone|remote\..*\.promisor)$", allow_failure=True)
    require(partial.returncode == 1, "Partial/promisor repositories are unsupported")
    for key in ("core.sparseCheckout", "extensions.worktreeConfig"):
        r = git(repo, "config", "--bool", "--get", key, allow_failure=True)
        require(r.returncode in (0, 1) and r.stdout.strip() != b"true", "Unsupported repository configuration")
    spec = readleaf(repo, a["specification"]["path"])
    require(spec[0] != "120000", "Specification must be an ordinary file")
    expected = a["repository"]
    origins = git(repo, "config", "--get-all", "remote.origin.url").decode().splitlines()
    require(origins == [expected["origin_url"]], "Origin URL mismatch", "FAIL")
    base = expected["base_commit"]
    require(textgit(repo, "cat-file", "-t", base) == "commit", "Base must be commit")
    tree = oid(textgit(repo, "rev-parse", base + "^{tree}"))
    if live:
        require(textgit(repo, "symbolic-ref", "--short", "HEAD") == expected["branch"], "Branch mismatch", "FAIL")
        require(textgit(repo, "rev-parse", "HEAD") == base, "HEAD mismatch", "FAIL")
        actual = []
        for record in filter(None, git(repo, "ls-files", "--stage", "-z").split(b"\0")):
            meta, path = record.split(b"\t", 1)
            mode, blob, stage = meta.decode().split()
            require(stage == "0" and mode in MODES, "Unsupported/unmerged index")
            actual.append((path, mode, blob))
        baseline = []
        for record in filter(None, git(repo, "ls-tree", "-rz", "--full-tree", base).split(b"\0")):
            meta, path = record.split(b"\t", 1)
            mode, typ, blob = meta.decode().split()
            baseline.append((path, mode, blob))
        require(sorted(actual) == sorted(baseline), "Index differs from HEAD")
        for record in filter(None, git(repo, "ls-files", "-v", "-z").split(b"\0")):
            require(record[:1] == b"H", "Unsupported index flags")
    return tree


def filesystem_envelope(repo, base):
    """Git omits special files: inspect metadata without reading ignored contents."""
    visited = []

    def visit(relative):
        visited.append(relative)
        fd = dirfd(repo / relative)
        try:
            with os.scandir(fd) as listing:
                items = sorted(list(listing), key=lambda e: e.name)
            candidates = []
            for e in items:
                if not relative and e.name == ".git":
                    continue
                name = (relative + "/" if relative else "") + e.name
                relpath(name)
                is_directory = e.is_dir(follow_symlinks=False)
                candidates.append((e, name, is_directory))
            query = b"".join((name + ("/" if isdir else "")).encode() + b"\0"
                             for _, name, isdir in candidates)
            ignored = set()
            if query:
                r = git(repo, "check-ignore", "--no-index", "-z", "--stdin", data=query, allow_failure=True)
                require(r.returncode in (0, 1), "Cannot establish ignore envelope")
                ignored = set(filter(None, r.stdout.decode("utf-8", "strict").split("\0")))
            for e, name, isdir in candidates:
                tracked = name in base or any(p.startswith(name + "/") for p in base)
                if (name + ("/" if isdir else "")) in ignored and not tracked:
                    continue
                if isdir:
                    # Detect .git directories, .git files and symlinks alike.
                    child = dirfd(repo / name)
                    try:
                        try:
                            os.stat(".git", dir_fd=child, follow_symlinks=False)
                        except FileNotFoundError:
                            pass
                        else:
                            raise Problem("Nested repository: " + ascii(name))
                    finally:
                        os.close(child)
                    visit(name)
                else:
                    require(e.is_file(follow_symlinks=False) or e.is_symlink(),
                            "Unsupported file representation: " + ascii(name))
        finally:
            os.close(fd)
    visit("")
    return visited


def capture(repo, a, base, store):
    filesystem_envelope(repo, base)
    others = [relpath(p.decode("utf-8", "strict")) for p in
              filter(None, git(repo, "ls-files", "--others", "--exclude-standard", "-z").split(b"\0"))]
    for p in others:
        require(p in a["allowed_changes"], "Unauthorized untracked path: " + ascii(p))
    paths = set(base) | set(others)
    entries = {}
    for p in sorted(paths):
        # A directory returned as an untracked Git entry denotes a nested repo.
        for parent in Path(p).parents:
            if str(parent) != ".":
                try:
                    fd = dirfd(repo / parent / ".git")
                except (FileNotFoundError, NotADirectoryError):
                    continue
                else:
                    os.close(fd)
                    raise Problem("Nested repository: " + ascii(str(parent)))
        try:
            leaf = readleaf(repo, p, missing=p in base)
        except NotADirectoryError:
            # A represented ancestor replacement may remove a tracked descendant.
            represented = any(str(parent) in paths and str(parent) != p for parent in Path(p).parents)
            require(represented, "Unrepresented blocked tracked path: " + ascii(p))
            continue
        if leaf is not None:
            mode, data = leaf
            entries[p] = (mode, store.put("blob", data))
    return entries


def changes(a, base, candidate):
    result = []
    for p in sorted(set(base) | set(candidate)):
        old, new = base.get(p), candidate.get(p)
        if old == new:
            continue
        result.append({"path": p, "old_mode": old[0] if old else None,
                       "old_blob": old[1] if old else None, "new_mode": new[0] if new else None,
                       "new_blob": new[1] if new else None,
                       "classification": "add" if old is None else "delete" if new is None else "modify",
                       "authorized": p in a["allowed_changes"]})
    return result


def scope_ok(a, delta):
    require(all(c["authorized"] for c in delta), "Unauthorized tracked changes", "FAIL")
    require(set(a["required_changes"]) <= {c["path"] for c in delta}, "Missing required changes", "FAIL")


def ignore_boundary(repo):
    locations = [".git/info/exclude"]
    # Identify actual applicable policy files without dereferencing their contents.
    for directory in filesystem_envelope(repo, {}):
        fd = dirfd(repo / directory)
        try:
            try:
                info = os.stat(".gitignore", dir_fd=fd, follow_symlinks=False)
            except FileNotFoundError:
                continue
            require(stat.S_ISREG(info.st_mode), "Unsupported ignore policy representation")
            locations.append((directory + "/" if directory else "") + ".gitignore")
        finally:
            os.close(fd)
    result = {"semantics": "Git --exclude-standard; tracked paths always included",
              "locations": sorted(locations)}
    r = git(repo, "config", "--path", "--get", "core.excludesFile", allow_failure=True)
    require(r.returncode in (0, 1), "Cannot inspect ignore configuration")
    result["global_excludes"] = r.stdout.decode("utf-8", "backslashreplace").strip() or "Git default XDG ignore location"
    return result


def verifier(store):
    p = Path(__file__).absolute()
    mode, data = readleaf(p.parent, p.name)
    require(mode in ("100644", "100755"), "Symlink verifier entry points are unsupported")
    tree = store.tree({"tools/verification/verify.py": (mode, store.put("blob", data))})
    head = git(p.parent, "rev-parse", "HEAD", allow_failure=True)
    return {"version": VERSION, "schema_version": 1, "source_tree": tree,
            "source_paths": ["tools/verification/verify.py"],
            "source_head": head.stdout.decode().strip() if head.returncode == 0 else None,
            "git": subprocess.run(["git", "--version"], capture_output=True, check=True).stdout.decode().strip(),
            "python": sys.version.split()[0]}


SNAP_KEYS = ("schema_version", "mission", "label", "object_format", "repository", "baseline",
             "candidate_tree", "changes", "ignore_boundary", "representation", "assignment", "verifier")


def retained(path, expected, scratch):
    fd = dirfd(path)
    os.close(fd)
    s = load(path / "snapshot.json")
    keys(s, SNAP_KEYS)
    a = assignment(path / "assignment.json")
    r = load(path / "result.json")
    keys(s["baseline"], ("commit", "tree"))
    require(type(s["schema_version"]) is int and s["schema_version"] == 1 and s["object_format"] == "sha1" and
            s["representation"] == "raw-filesystem-bytes", "Unsupported snapshot format")
    require(isinstance(s["label"], str) and s["label"].strip() and
            not any(ord(c) < 32 for c in s["label"]), "Invalid retained label")
    require(type(s["changes"]) is list and type(s["ignore_boundary"]) is dict and
            type(s["verifier"]) is dict, "Invalid retained metadata types")
    required_result = {"schema_version", "command", "mission", "derived", "verifier", "baseline",
                       "candidate_tree", "checks", "mechanical_outcome", "evidence", "limitations"}
    require(type(r) is dict and required_result <= set(r) and type(r["schema_version"]) is int and
            r["schema_version"] == 1 and type(r["checks"]) is list and type(r["evidence"]) is list and
            type(r["limitations"]) is list and r["verifier"] == s["verifier"], "Incomplete freeze result schema")
    observed = {}
    for c in r["checks"]:
        keys(c, ("id", "outcome", "reason", "evidence"))
        require(isinstance(c["id"], str) and c["id"] not in observed and isinstance(c["reason"], str) and
                type(c["evidence"]) is list, "Invalid freeze check record")
        observed[c["id"]] = c["outcome"]
        require(c["outcome"] in ("PASS", "NOT RUN", "NOT APPLICABLE"), "Unsuccessful freeze check")
    require(all(observed.get(k) == "PASS" for k in
                ("I1-INPUT", "I1-SCOPE", "I1-STABILITY", "I1-OPERATION")), "Missing completed freeze checks")
    require(r.get("command") == "freeze" and r.get("mechanical_outcome") == "PASS" and
            r.get("candidate_tree") == s["candidate_tree"] and r.get("baseline") == s["baseline"] and
            r.get("mission") == s["mission"] and r.get("derived") is True,
            "Incomplete/conflicting freeze result")
    require(s["assignment"] == "assignment.json" and s["repository"] == a["repository"] and
            s["mission"] == a["mission"] and s["baseline"]["commit"] == a["repository"]["base_commit"],
            "Conflicting assignment metadata")
    require(r.get("changes") == s["changes"] and r.get("ignore_boundary") == s["ignore_boundary"],
            "Conflicting derived freeze metadata")
    oid(s["candidate_tree"])
    oid(s["baseline"]["tree"])
    require(oid(expected) in (s["candidate_tree"], s["baseline"]["tree"]), "Expected identity mismatch", "FAIL")
    source = Store(path / "objects.git")
    base = source.entries(s["baseline"]["tree"], scratch)
    candidate = source.entries(s["candidate_tree"], scratch)
    expected_inventory = [{"path": p, "mode": m, "blob": b} for p, (m, b) in sorted(candidate.items())]
    require(r.get("inventory") == expected_inventory, "Conflicting frozen inventory")
    delta = changes(a, base, candidate)
    require(delta == s["changes"], "Conflicting changed-entry metadata")
    scope_ok(a, delta)
    return s, a, base, candidate


def remote(repo, a):
    url = a["repository"]["origin_url"]
    require(re.fullmatch(r"(?:https://[^\s/]+/[^\s]+|ssh://[^\s/]+/[^\s]+|[\w.-]+@[\w.-]+:[^\s]+)", url),
            "Remote transport not authorized")
    rewritten = textgit(repo, "remote", "get-url", "origin")
    require(rewritten == url, "Unexpected URL rewrite")
    branch = a["repository"]["branch"]
    git(repo, "check-ref-format", "refs/heads/" + branch)
    output = git(repo, "ls-remote", "origin", "refs/heads/" + branch).decode().splitlines()
    require(output == [a["repository"]["base_commit"] + "\trefs/heads/" + branch],
            "Remote baseline mismatch", "FAIL")


def parser():
    p = argparse.ArgumentParser(description=__doc__)
    subs = p.add_subparsers(dest="command", required=True)
    for command in ("status", "freeze", "scope", "validate", "diff", "replay"):
        q = subs.add_parser(command)
        q.add_argument("--out", required=True)
        if command in ("status", "freeze", "scope", "validate"):
            q.add_argument("--repo", required=True)
            q.add_argument("--assignment", required=True)
        if command == "status":
            q.add_argument("--remote", action="store_true")
        if command == "freeze":
            q.add_argument("--label", required=True)
        if command in ("scope", "validate"):
            q.add_argument("--snapshot", required=True)
            q.add_argument("--tree", required=True)
        if command == "validate":
            q.add_argument("--live", action="store_true")
        if command in ("diff", "replay"):
            q.add_argument("--from", dest="source", required=True)
            q.add_argument("--from-tree", required=True)
            q.add_argument("--to", dest="destination", required=True)
            q.add_argument("--to-tree", required=True)
        if command == "replay":
            q.add_argument("--patch", required=True)
    return p


def execute(args):
    result = {"schema_version": 1, "command": args.command, "mission": None, "derived": True,
              "verifier": None, "baseline": None, "candidate_tree": None, "checks": [],
              "mechanical_outcome": "BLOCKED", "evidence": [],
              "limitations": ["Mechanical operation only; no semantic review or acceptance.",
                              "Raw tree is not publication equivalence; no atomic filesystem snapshot."]}
    out = None
    scratch_dir = None

    def check(identity, outcome, reason):
        result["checks"].append({"id": identity, "outcome": outcome, "reason": reason, "evidence": []})

    try:
        require(sys.version_info >= (3, 11) and sys.platform == "linux", "Requires Python 3.11+ on Linux")
        version = subprocess.run(["git", "--version"], capture_output=True, check=True).stdout.decode()
        match = re.search(r"git version (\d+)\.(\d+)", version)
        require(match and tuple(map(int, match.groups())) >= (2, 43), "Requires Git 2.43+")
        exclusions = []
        if hasattr(args, "repo"):
            repo = absolute(args.repo)
            a = assignment(args.assignment)
            exclusions += [repo, absolute(args.assignment)]
            # Safely validate required inputs before creating any output.
            live = args.command in ("status", "freeze") or getattr(args, "live", False)
            base_tree = repo_check(repo, a, live=live)
            result.update(mission=a["mission"], baseline={"commit": a["repository"]["base_commit"], "tree": base_tree})
        for attr in ("snapshot", "source", "destination"):
            if hasattr(args, attr):
                value = absolute(getattr(args, attr))
                fd = dirfd(value)
                os.close(fd)
                # Establish no-follow readability before any output is created.
                saved = load(value / "snapshot.json")
                assignment(value / "assignment.json")
                load(value / "result.json")
                source_store = Store(value / "objects.git")
                source_store.entries(oid(saved["baseline"]["tree"]))
                source_store.entries(oid(saved["candidate_tree"]))
                # Endpoint descriptors contain repo identity but no live repo path.
                exclusions.append(value)
        for attr in ("tree", "from_tree", "to_tree"):
            if hasattr(args, attr):
                oid(getattr(args, attr))
        patch = readfile(args.patch) if hasattr(args, "patch") else None
        if hasattr(args, "patch"):
            exclusions.append(absolute(args.patch))
        out = newdir(args.out, exclusions)
        scratch_dir = Path(tempfile.mkdtemp(prefix="scratch-", dir=out))
        store = Store(scratch_dir / "objects.git", create=True)
        result["verifier"] = verifier(store)
        check("I1-INPUT", "PASS", "Required inputs and supported envelope checked")
        check("I1-REMOTE", "NOT RUN", "Offline operation; no live remote claim")
        if args.command in ("status", "freeze"):
            base = base_entries(repo, a["repository"]["base_commit"], store)
            require(store.tree(base) == base_tree, "Baseline reconstruction mismatch")
            candidate = capture(repo, a, base, store)
            tree = store.tree(candidate)
            result["candidate_tree"] = tree
            delta = changes(a, base, candidate)
            result["changes"] = delta
            result["ignore_boundary"] = ignore_boundary(repo)
            result["inventory"] = [{"path": p, "mode": m, "blob": b} for p, (m, b) in sorted(candidate.items())]
            scope_ok(a, delta)
            check("I1-SCOPE", "PASS", "All actual changes authorized; required changes present")
            if args.command == "status":
                if args.remote:
                    remote(repo, a)
                    result["checks"] = [c for c in result["checks"] if c["id"] != "I1-REMOTE"]
                    check("I1-REMOTE", "PASS", "Live remote matched the pinned baseline")
                else:
                    require(not a["remote_required"], "Required remote check not requested")
            # Recheck stability even for status; do not silently refreeze.
            repo_check(repo, a)
            require(capture(repo, a, base, store) == candidate, "Working tree changed during capture", "FAIL")
            check("I1-STABILITY", "PASS", "Repeated live enumeration matched captured bytes/modes")
            if args.command == "freeze":
                require(args.label.strip() and not any(ord(c) < 32 for c in args.label), "Invalid label")
                snapshot = {"schema_version": 1, "mission": a["mission"], "label": args.label,
                            "object_format": "sha1", "repository": a["repository"],
                            "baseline": result["baseline"], "candidate_tree": tree, "changes": delta,
                            "ignore_boundary": result["ignore_boundary"], "representation": "raw-filesystem-bytes",
                            "assignment": "assignment.json", "verifier": result["verifier"]}
                os.rename(store.path, out / "objects.git")
                write(out / "assignment.json", jsonbytes(a))
                write(out / "snapshot.json", jsonbytes(snapshot))
                result["evidence"] += ["assignment.json", "snapshot.json", "objects.git"]
        elif args.command in ("validate", "scope"):
            s, saved, base, candidate = retained(absolute(args.snapshot), args.tree, store)
            require(saved == a and s["baseline"] == result["baseline"], "Snapshot assignment/base mismatch", "FAIL")
            require(args.tree == s["candidate_tree"], "validate/scope require candidate identity", "FAIL")
            # Independently reconstruct the source baseline, not merely its declared tree ID.
            actual_base = base_entries(repo, a["repository"]["base_commit"], store)
            require(actual_base == base, "Baseline contents mismatch", "FAIL")
            result["candidate_tree"] = args.tree
            result["changes"] = changes(a, base, candidate)
            if getattr(args, "live", False):
                require(capture(repo, a, base, store) == candidate, "Live working-tree drift", "FAIL")
                repo_check(repo, a)
            check("I1-RETAINED", "PASS", "Retained objects reconstructed against expected tree and pinned source baseline")
            result["evidence"] += [str(absolute(args.snapshot))]
        else:
            result.update(from_tree=oid(args.from_tree), to_tree=oid(args.to_tree))
            src, sa, _, _ = retained(absolute(args.source), args.from_tree, store)
            dst, da, _, _ = retained(absolute(args.destination), args.to_tree, store)
            require(src["repository"] == dst["repository"] and src["baseline"] == dst["baseline"],
                    "Incompatible endpoint metadata", "FAIL")
            result.update(mission=da["mission"], baseline=dst["baseline"], candidate_tree=args.to_tree)
            if args.command == "diff":
                patch = git(store.path, "-c", "core.quotePath=true", "diff", "--binary", "--full-index",
                            "--no-renames", "--no-ext-diff", "--no-textconv", "--no-color",
                            "--diff-algorithm=myers", "--no-indent-heuristic", "--unified=3",
                            "--src-prefix=a/", "--dst-prefix=b/", args.from_tree, args.to_tree,
                            data=None, isolated=True)
            index = scratch_dir / "replay.index"
            git(store.path, "read-tree", args.from_tree, isolated=True, index=index)
            if patch:
                stats = git(store.path, "apply", "--numstat", "-z", "-", data=patch, isolated=True)
                records = stats.split(b"\0")
                for record in filter(None, records):
                    fields = record.split(b"\t", 2)
                    require(len(fields) == 3 and fields[2], "Unsupported patch path encoding")
                    relpath(fields[2].decode("utf-8", "strict"))
                git(store.path, "apply", "--cached", "--binary", "--whitespace=nowarn", "-",
                    data=patch, isolated=True, index=index)
            rebuilt = git(store.path, "write-tree", isolated=True, index=index).decode().strip()
            require(rebuilt == args.to_tree, "Patch reconstructs incorrect target identity", "FAIL")
            if args.command == "diff":
                write(out / "candidate.patch", patch)
                result["evidence"].append("candidate.patch")
            else:
                result["evidence"].append(str(absolute(args.patch)))
            check("I1-REPLAY", "PASS", "Strict cached forward application reproduced explicit target tree")
        check("I1-OPERATION", "PASS", "All requirements of the named operation completed")
        result["mechanical_outcome"] = "PASS"
    except (Problem, OSError, ValueError, UnicodeError, KeyError, TypeError) as exc:
        outcome = exc.outcome if isinstance(exc, Problem) else "BLOCKED"
        check("I1-OPERATION", outcome, str(exc))
        result["mechanical_outcome"] = outcome
        print(str(exc), file=sys.stderr)
    finally:
        if scratch_dir is not None:
            shutil.rmtree(scratch_dir)
    result["checks"].sort(key=lambda c: c["id"])
    if out is not None:
        write(out / "result.pending", jsonbytes(result))
        # Atomic, exclusive completion marker: never replace an existing record.
        os.link(out / "result.pending", out / "result.json", follow_symlinks=False)
        os.unlink(out / "result.pending")
        print(json.dumps({"result": str(out / "result.json"), "mechanical_outcome": result["mechanical_outcome"]}))
    else:
        print(json.dumps(result, sort_keys=True))
    return {"PASS": 0, "FAIL": 1, "BLOCKED": 2}[result["mechanical_outcome"]]


def main():
    return execute(parser().parse_args())


if __name__ == "__main__":
    sys.exit(main())
