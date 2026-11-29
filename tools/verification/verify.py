#!/usr/bin/env python3
"""DR-W02 I1/I2/I3: raw candidate verification and local evidence assembly. No acceptance authority."""
import argparse
import contextlib
from collections import Counter
import difflib
import hashlib
import json
import math
import os
from pathlib import Path
import re
import signal
import shutil
import stat
import subprocess
import sys
import tempfile
import zlib
import unicodedata
import urllib.parse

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


def assignment(path, *, read_json=load):
    a = read_json(path)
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


def git(root, *args, data=None, isolated=False, index=None, allow_failure=False, cross_mounts=False):
    env = environment(isolated)
    if cross_mounts:
        env["GIT_DISCOVERY_ACROSS_FILESYSTEM"] = "1"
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


def retained(path, expected, scratch, *, check_scope=True, read_json=load):
    fd = dirfd(path)
    os.close(fd)
    s = read_json(path / "snapshot.json")
    keys(s, SNAP_KEYS)
    a = assignment(path / "assignment.json", read_json=read_json)
    r = read_json(path / "result.json")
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
    if check_scope:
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


# I2 documentation checks use a separate reducer; I1's first-error semantics stay intact.
DOC_IDS = ("I2-IDENTITY", "I2-DOC-SCAN", "I2-DOC-WHITESPACE", "I2-DOC-TARGETS",
           "I2-DOC-ANCHORS", "I2-DOC-EXTERNAL")
OUTCOMES = {"PASS", "FAIL", "BLOCKED", "NOT RUN", "NOT APPLICABLE"}
PUNCT = set('!"#$%&\'()*+,-./:;<=>?@[\\]^_`{|}~')
ENTITY = re.compile(r"&(?:[A-Za-z][A-Za-z0-9]*|#[0-9]+|#[xX][0-9A-Fa-f]+);?")
IDENT = r"[A-Za-z_][A-Za-z0-9_]*"
HWS = r"[ \t]*"
WORD = rf"(?:\({HWS}{IDENT}{HWS}<<{HWS}[0-9]+{HWS}\){HWS}\|{HWS}{IDENT}|{IDENT}{HWS}\({HWS}[0-9]+{HWS}\)|{IDENT}|[0-9]+)"
INTERVAL = re.compile(r"\[[0-9]+[ \t]*s[ \t]*,[ \t]*[0-9]+[ \t]*s[ \t]*\)")
ARRAY = re.compile(rf"\[[ \t\n]*{IDENT}(?:[ \t\n]*,[ \t\n]*{IDENT})+[ \t\n]*\]")
METADATA_FIELD = re.compile(r"([A-Za-z_][A-Za-z0-9_-]*): [A-Za-z0-9_][A-Za-z0-9 _.,;()/+'-]*")
SOURCE_FRAGMENT = re.compile(r"L([1-9][0-9]*)(?:-L([1-9][0-9]*))?")
ATX = re.compile(r" {0,3}(#{1,6})(?:[ \t]+|$)(.*)")
SETEXT = re.compile(r" {0,3}(?:=+|-+)[ \t]*")
THEMATIC = re.compile(r" {0,3}(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})")
FENCE = re.compile(r"(`{3,}|~{3,})(.*)$")
ANGLE = re.compile(r"<(?:[A-Za-z/!?]|[^\s<>]*[@:])")
AUTOLINK = re.compile(r"<https?://[^\s<>]+>", re.I)


def doc_issue(e, check_id, outcome, reason, path=None, line=None, column=None):
    e["issues"].append(dict(check_id=check_id, outcome=outcome, reason=reason, path=path,
                            line=line, column=column, configuration=None, target=None, endpoint=None))


def documentation(mission=None, expected=None):
    return dict(schema_version=1, command="docs", mission=mission, baseline=None,
                candidate_tree=None, expected_tree=expected, complete=False, issues=[],
                unicode_version=unicodedata.unidata_version, paths=[], anchors=[], links=[], whitespace=[],
                counts=dict(markdown_paths=0, scanned_paths=0, added_lines_checked=0, local_links=0,
                            external_links=0, fragment_links=0, anchors=0, whitespace_violations=0))


def physical_lines(data):
    text = data.decode("utf-8", "strict")
    require("\0" not in text and "\r" not in text.replace("\r\n", ""),
            "NUL or bare CR in Markdown")
    # str.splitlines also splits Unicode separators, which are ordinary prose here.
    return re.findall(r"[^\n]*\n|[^\n]+$", text)


def line_text(line):
    return line[:-2] if line.endswith("\r\n") else line[:-1] if line.endswith("\n") else line


BACKTICKS = re.compile(r"`+")


def code_close(text, start, width):
    return next((run for run in BACKTICKS.finditer(text, start)
                 if run.end() - run.start() == width), None)


def code_text(text):
    content = re.sub(r"\s+", " ", text)
    if content.startswith(" ") and content.endswith(" ") and content.strip(" "):
        return content[1:-1]
    return content


def code_end(text, pos):
    opening = BACKTICKS.match(text, pos)
    close = code_close(text, opening.end(), opening.end() - pos)
    require(close, "Unmatched or multiline inline code span")
    return close.end(), code_text(text[opening.end():close.start()])


def plain_inline(text, links=False, callback=None):
    """Visible heading/label text; paired simple styles never nest."""
    result, i = [], 0
    while i < len(text):
        c = text[i]
        if c == "\\" and i + 1 < len(text) and text[i + 1] in PUNCT:
            result.append(text[i + 1]); i += 2
        elif c == "`":
            i, visible = code_end(text, i)
            result.append(visible)
        elif c == "&" and ENTITY.match(text, i):
            raise Problem("Unsupported HTML entity in heading/label")
        elif (c == "<" and re.match(r"<(?:[A-Za-z/!?]|[^\s<>]*[@:])", text[i:])) or c in "[]" or (c == "!" and text[i:i+2] == "!["):
            if links and (c == "[" or text[i:i+2] == "!["):
                end, label, dest, kind = inline_link(text, i)
                result.append(plain_inline(label))
                if callback:
                    callback(i, kind, dest)
                i = end
            else:
                raise Problem("Unsupported nested link or HTML in heading/label")
        elif c in "*_~" and not (c == "_" and i > 0 and i + 1 < len(text) and
                                     text[i-1].isalnum() and text[i+1].isalnum()):
            marker = c * (2 if text[i:i+2] == c*2 else 1)
            if marker == "~":
                raise Problem("Unpaired formatting in heading/label")
            end = i + len(marker)
            # Find an unescaped, non-code matching maximal delimiter run.
            start = end
            while end < len(text):
                if text[end] == "\\" and end + 1 < len(text) and text[end+1] in PUNCT:
                    end += 2; continue
                if text[end] == "`":
                    end, _ = code_end(text, end); continue
                if text.startswith(marker, end):
                    break
                end += 1
            require(end < len(text) and end > start, "Unpaired or empty heading/label formatting")
            body = text[start:end]
            # Even individually valid styles/code/links cannot nest inside a style.
            j = 0
            while j < len(body):
                if body[j] == "\\" and j+1 < len(body) and body[j+1] in PUNCT:
                    j += 2; continue
                intraword = body[j] == "_" and j > 0 and j+1 < len(body) and body[j-1].isalnum() and body[j+1].isalnum()
                require(body[j] not in "`[]<>*~" and (body[j] != "_" or intraword),
                        "Nested heading/label formatting")
                j += 1
            result.append(plain_inline(body))
            i = end + len(marker)
        else:
            result.append(c); i += 1
    return "".join(result)


def inline_link(text, pos):
    image = text.startswith("![", pos)
    start = pos + (2 if image else 1)
    i = start
    while i < len(text):
        if text[i] == "\\" and i+1 < len(text) and text[i+1] in PUNCT:
            i += 2; continue
        if text[i] == "`":
            i, _ = code_end(text, i); continue
        require(text[i] != "[", "Nested link/image label")
        if text[i] == "]":
            break
        i += 1
    require(i < len(text) and text[i:i+2] == "](", "Unsupported or incomplete link/reference")
    label = text[start:i]
    require(image or bool(label), "Empty link label")
    plain_inline(label)
    start = i + 2
    if text[start:start+1] == "<":
        end = text.find(">", start+1)
        require(end != -1 and text[end+1:end+2] == ")", "Malformed angle destination or optional title")
        dest = text[start+1:end]
        require(dest and not any(c in "<>\\" or ord(c) < 32 or ord(c) == 127 for c in dest),
                "Unsupported angle destination")
        end += 2
    else:
        end = text.find(")", start)
        require(end != -1, "Unclosed or multiline destination")
        dest = text[start:end]
        require(dest and not any(c.isspace() or c in '()<>"\'\\' or ord(c) < 32 or ord(c) == 127 for c in dest),
                "Unsupported bare destination or optional title")
        end += 1
    require(not ENTITY.search(dest), "Unsupported HTML entity in destination")
    return end, label, dest, "image" if image else "link"


def slug(text):
    result = []
    for c in text.lower().replace("\t", " "):
        cat = unicodedata.category(c)
        require(c == " " or not (c.isspace() or cat[0] in "CZ"), "Unsupported heading whitespace/control")
        if c == " ":
            result.append("-")
        elif cat[0] in "LMN" or c in "-_":
            result.append(c)
    require(result, "Empty heading slug")
    return "".join(result)


def payload_span(lines, start):
    """Return bracket span endpoints only after a complete exact payload match."""
    line = lines[start]
    opening = re.match(r"( {4,})data[ \t]*=[ \t]*(\[)", line)
    if not opening:
        return None
    begin = opening.start(2)
    single = re.fullmatch(rf" {{4,}}data{HWS}={HWS}\[{HWS}{WORD}(?:{HWS},{HWS}{WORD})+{HWS}\](?:\){{0,2}}){HWS}", line)
    if single:
        return start, begin, start, line.rfind("]") + 1
    if line[begin+1:].strip(" \t"):
        return None
    indent = opening.group(1)
    j, word_indent, words = start + 1, None, []
    while j < len(lines):
        s = lines[j]
        if re.fullmatch(re.escape(indent) + r"\]\){0,2}[ \t]*", s):
            if len(words) >= 2 and all(words[:-1]) and not words[-1]:
                return start, begin, j, len(indent)+1
            return None
        m = re.fullmatch(rf"( +)({WORD}){HWS}(,?){HWS}", s)
        if not m or len(m[1]) <= len(indent) or (word_indent is not None and m[1] != word_indent):
            return None
        word_indent = m[1]
        words.append(bool(m[3]))
        j += 1
    return None


def container_prefix(text):
    """Return the offset after leading container markers, or zero if absent.

    This lexical walk only locates potentially unsupported container syntax; it
    does not render containers or exempt their contents from ordinary scanning.
    """
    pos = len(re.match(r"[ \t]*", text)[0])
    found = False
    while pos < len(text):
        # A thematic break is not a sequence of empty list items.
        if re.fullmatch(r"(?:(?:\*[ \t]*){3,}|(?:-[ \t]*){3,}|(?:_[ \t]*){3,})", text[pos:]):
            break
        if text[pos] == ">":
            pos += 1
        else:
            marker = re.match(r"(?:[-+*]|[0-9]+[.)])(?=[ \t]|$)", text[pos:])
            if not marker:
                break
            pos += len(marker[0])
        found = True
        pos += len(re.match(r"[ \t]*", text[pos:])[0])
    return pos if found else 0


def fence_run(body):
    match = FENCE.match(body)
    if match and not (match[1][0] == "`" and "`" in match[2]):
        return match[1]
    return None


def indented_significant(text):
    text = re.sub(r"\\[!\"#$%&'()*+,\-./:;<=>?@\[\\\]\^_`{|}~]", "  ", text)
    return re.search(r"[\[\]`<>#]", text)


class Markdown:
    def __init__(self, path, raw, evidence):
        self.path, self.e = path, evidence
        self.lines = [line_text(s) for s in physical_lines(raw)]
        self.heading_complete = True
        self.active = [True] * len(self.lines)
        self.containers = [False] * len(self.lines)
        self.blocked = False
        self.literal = {}  # (physical line, column) -> (end line, end column)
        self.used = set()
        self.multiline = {}

    def issue(self, reason, line, column=1, headings=True):
        self.blocked = True
        if headings:
            self.heading_complete = False
        doc_issue(self.e, "I2-DOC-SCAN", "BLOCKED", reason, self.path, line+1, column)

    def link(self, line, column, kind, dest):
        self.e["links"].append(dict(path=self.path, line=line+1, column=column+1, kind=kind,
                                    destination=dest, target=None, fragment=None,
                                    target_outcome="BLOCKED", anchor_outcome="BLOCKED",
                                    reason="Resolution pending"))

    def metadata_end(self):
        if not self.lines or self.lines[0] != "---":
            return 0
        keys = set()
        for n in range(1, len(self.lines)):
            line = self.lines[n]
            if line == "---":
                require(keys, "Leading metadata requires at least one field")
                return n + 1
            field = METADATA_FIELD.fullmatch(line)
            require(field, "Unsupported field in leading metadata")
            require(field[1] not in keys, "Duplicate key in leading metadata")
            keys.add(field[1])
        raise Problem("Unclosed leading metadata")

    def ordered_fence_end(self, n, width, run):
        closer = re.compile(re.escape(run[0]) + "{" + str(len(run)) + r",}[ \t]*")
        margin = " " * width
        for i in range(n + 1, len(self.lines)):
            line = self.lines[i]
            # Only ASCII spaces can precede a closer. Tabs may be literal payload.
            body = line.lstrip(" ")
            if closer.fullmatch(body):
                require(len(line) - len(body) == width, "Unsupported ordered fence closer margin")
                return i + 1
            require(not line.strip(" \t") or line.startswith(margin),
                    "Unsupported ordered fence payload margin")
        raise Problem("Unclosed ordered fence")

    def contexts(self):
        try:
            n = self.metadata_end()
        except Problem as exc:
            self.issue(str(exc), 0)
            self.active[:] = [False] * len(self.lines)
            return
        self.active[:n] = [False] * n
        fence, container, owner = None, False, None
        blank, block_start = False, True
        previous_prose = False
        while n < len(self.lines):
            s = self.lines[n]
            if fence:
                self.active[n] = False
                if re.fullmatch(r" {0,3}" + re.escape(fence[0]) + "{" + str(fence[1]) + r",}[ \t]*", s):
                    fence = None
                    block_start = True
                    previous_prose = False
                n += 1
                continue

            indent = len(s) - len(s.lstrip(" "))
            body = s[indent:]
            prefix = container_prefix(s)
            run = fence_run(s.lstrip(" \t"))
            unindented = not s.startswith((" ", "\t"))
            boundary = unindented and (ATX.match(s) or THEMATIC.fullmatch(s) or run)
            new_item = re.match(r"[1-9][0-9]{0,8}\. (?=[^ \t])", s)
            if new_item:
                header_body = s[new_item.end():]
                if (container_prefix(header_body) or ATX.match(header_body)
                        or fence_run(header_body)):
                    new_item = None

            # Only a proven owner can exempt a continuation fence. The inherited
            # container check below still rejects every other nested fence.
            if (run and owner is not None and blank and indent == owner
                    and not prefix and not body.startswith("\t")):
                try:
                    end = self.ordered_fence_end(n, owner, run)
                except Problem as exc:
                    self.issue(str(exc), n)
                    self.active[n:] = [False] * (len(self.lines) - n)
                    return
                self.active[n:end] = [False] * (end - n)
                blank = False
                previous_prose = False
                n = end
                continue
            if not s.strip(" \t"):
                blank = True
                previous_prose = False
            else:
                if new_item and (owner is not None or block_start or blank):
                    owner = new_item.end()
                elif (owner is None or indent != owner or prefix or ATX.match(body)
                      or THEMATIC.fullmatch(body) or SETEXT.fullmatch(body)
                      or body.startswith("\t") or (ANGLE.match(body) and not AUTOLINK.match(body))
                      or (indent >= 4 and indented_significant(s))):
                    owner = None

            if prefix:
                container = True
            elif s.strip() and unindented and (not container or n == 0 or
                                               not self.lines[n-1].strip() or boundary):
                container = False
            self.containers[n] = container
            if s.strip(" \t"):
                blank = False
                atx = not container and ATX.match(s)
                thematic = THEMATIC.fullmatch(s)
                block_start = bool(not container and
                                   (atx or thematic and not (SETEXT.fullmatch(s) and previous_prose)))
                previous_prose = not (atx or thematic)

            if run and not prefix and indent <= 3 and not body.startswith("\t"):
                if not container:
                    fence = (run[0], len(run), n)
                    self.active[n] = False
                    n += 1
                    continue
            nested = fence_run(s[prefix:]) if prefix else run
            if nested and (container or s.startswith(("    ", "\t"))):
                self.issue("Unsupported nested/indented fence context", n, prefix+1 if prefix else 1)
                self.active[n:] = [False] * (len(self.lines) - n)
                return
            if re.match(r"\s*(?:>\s*)?(?:<!--|<![A-Za-z]|<\?|</?[A-Za-z][^>]*>)", s) and not re.match(r"\s*<https?://", s, re.I):
                self.issue("Unsupported HTML block; remaining context uncertain", n)
                self.active[n:] = [False] * (len(self.lines) - n)
                return
            if not container:
                span = payload_span(self.lines, n)
                if span:
                    self.literal[(n, span[1])] = (span[2], span[3])
            n += 1
        if fence:
            self.issue("Unclosed top-level code fence", fence[2])

    def paragraphs(self):
        """Build lexical paragraph bounds from original, unmasked lines."""
        ends = {}
        members = []
        start, previous_prose = True, False
        for n, line in enumerate(self.lines):
            body = line.lstrip(" ")
            blank = not line.strip(" \t")
            atx = not self.containers[n] and ATX.match(line)
            thematic = THEMATIC.fullmatch(line)
            setext = SETEXT.fullmatch(line)
            member = (self.active[n] and not self.containers[n] and not blank
                      and len(line) - len(body) <= 3 and not body.startswith("\t")
                      and not atx and not thematic and not setext
                      and not fence_run(body) and "|" not in line
                      and not (ANGLE.match(body) and not AUTOLINK.match(body)))
            block_start = not self.containers[n] and (atx or thematic and not (setext and previous_prose))
            previous_prose = bool(self.active[n] and not blank and not atx and not thematic)
            if member and start:
                members.append(n)
                continue
            for i in members:
                ends[i] = n
            members.clear()
            start = bool(not self.active[n] or blank or block_start)
        for i in members:
            ends[i] = len(self.lines)
        return ends

    def multiline_end(self, n, i, limit):
        opening = BACKTICKS.match(self.lines[n], i)
        for last in range(n + 1, limit):
            close = code_close(self.lines[last], 0, opening.end() - i)
            if close:
                # A synthetic LF stands for either supported physical terminator.
                content = "\n".join([self.lines[n][opening.end():],
                                     *self.lines[n+1:last], self.lines[last][:close.start()]])
                return last, close.end(), code_text(content)
        return None

    def references(self):
        # Exclude exactly the common code intervals, then apply the inherited
        # definition protection to all other active content, including suffixes.
        masked = {}
        for (first, column), (last, end) in self.multiline.items():
            for n in range(first, last + 1):
                a = column if n == first else 0
                b = end if n == last else len(self.lines[n])
                masked.setdefault(n, []).append((a, b))
        for n, s in enumerate(self.lines):
            if not self.active[n]:
                continue
            for a, b in masked.get(n, ()):
                s = s[:a] + " " * (b-a) + s[b:]
            visible, i = [], 0
            while i < len(s):
                if s[i] == "\\" and i+1 < len(s) and s[i+1] in PUNCT:
                    visible.extend("  "); i += 2
                elif s[i] == "`":
                    try:
                        end, _ = code_end(s, i)
                    except Problem:
                        break
                    visible.extend(" " * (end-i)); i = end
                else:
                    visible.append(s[i]); i += 1
            if re.search(r"\[[^\[\]]*\][ \t]*:", "".join(visible)):
                self.issue("Unsupported reference definition (document-wide protection)", n)

    def continuation(self, n, end):
        tail = self.lines[n][end:]
        if tail.startswith(("[", "(", "]", ":")):
            return True
        if not tail.strip() and n+1 < len(self.lines) and self.active[n+1]:
            following = self.lines[n+1].lstrip(" \t")
            if following.startswith("["):
                # A complete independent inline link keeps precedence; a bare or
                # malformed reference continuation must still prevent literal fallback.
                try:
                    inline_link(following, 0)
                except Problem:
                    return True
                return False
            return bool(following) and following.startswith(("(", "]", ":"))
        return False

    def scan(self):
        self.contexts()
        paragraphs = self.paragraphs()
        if paragraphs:
            active = self.active[:]
            self.scan_body(paragraphs)
            self.active = active
        self.references()
        self.scan_body()
        return not self.blocked

    def scan_body(self, paragraphs=None):
        # Discovery follows the same token precedence and uncertainty rules
        # as reporting, without allocating anchors or recording findings.
        discovering = paragraphs is not None

        def issue(reason, line, column=1):
            if not discovering:
                self.issue(reason, line, column)

        n, skip_until, previous = 0, None, None
        while n < len(self.lines):
            s = self.lines[n]
            if not self.active[n]:
                previous = None; n += 1; continue
            i = 0
            if skip_until:
                if n < skip_until[0]:
                    n += 1; continue
                i = skip_until[1]; skip_until = None
            heading = ATX.match(s)
            prefix = container_prefix(s)
            nested_heading = prefix and re.match(r"#{1,6}(?:[ \t]|$)", s[prefix:])
            thematic = THEMATIC.fullmatch(s)
            if SETEXT.fullmatch(s) and previous == "prose":
                issue("Unsupported Setext heading", n)
            if nested_heading:
                issue("Unsupported container heading", n)
            if heading and self.containers[n]:
                issue("Unsupported container heading", n)
                heading = None
            if heading and not discovering:
                body = re.sub(r"[ \t]+#+[ \t]*$", "", heading[2]).strip(" \t")
                try:
                    # Normal scanner below records links once, including headings.
                    base = slug(plain_inline(body, links=True))
                    allocated, suffix = base, 0
                    while allocated in self.used:
                        suffix += 1; allocated = base + "-" + str(suffix)
                    self.used.add(allocated)
                    self.e["anchors"].append(dict(path=self.path, line=n+1, slug=allocated))
                except Problem as exc:
                    issue(str(exc), n)
            if not heading and (s.startswith("    ") or s.startswith("\t")):
                # A payload overrides indentation only for its bracket span, not nearby syntax.
                masked = s
                for (ln, col), (last, end) in self.literal.items():
                    if ln == n:
                        masked = s[:col] + (s[end:] if last == n else "")
                if i:
                    masked = s[i:]
                if indented_significant(masked):
                    issue("Unsupported significant syntax on indented line", n)
                    previous = "prose"; n += 1; continue
            inline_start = prefix or len(s) - len(s.lstrip(" \t"))
            allow_break = not (heading or nested_heading or ATX.match(s) or thematic)
            content = i > 0  # A proven earlier span ends here on this physical line.
            while i < len(s):
                c = s[i]
                if c == "\\" and i+1 < len(s) and s[i+1] in PUNCT:
                    content = content or i >= inline_start
                    i += 2; continue
                if (n, i) in self.literal:
                    last, end = self.literal[(n, i)]
                    if self.continuation(last, end):
                        issue("Unsupported payload continuation", n, i+1)
                    else:
                        if last != n:
                            skip_until = (last, end); break
                        content = True
                        i = end; continue
                if c == "`":
                    try:
                        i, _ = code_end(s, i)
                    except Problem as exc:
                        if discovering and n in paragraphs:
                            match = self.multiline_end(n, i, paragraphs[n])
                            if match:
                                last, end, _ = match
                                self.multiline[(n, i)] = (last, end)
                        skip_until = self.multiline.get((n, i))
                        if not skip_until:
                            issue(str(exc), n, i+1)
                            self.active[n+1:] = [False] * (len(self.lines)-n-1)
                        break
                    content = True
                    continue
                if c == "<":
                    m = AUTOLINK.match(s, i)
                    if m:
                        if not discovering:
                            self.link(n, i, "autolink", m[0][1:-1])
                        i = m.end()
                        content = True
                        continue
                    if allow_break and content and s.startswith("<br>", i):
                        i += 4
                        continue
                    if ANGLE.match(s, i):
                        issue("Unsupported HTML/URI/email angle construct", n, i+1)
                        # Unsupported HTML can change the interpretation of later physical lines.
                        self.active[n+1:] = [False] * (len(self.lines)-n-1)
                        break
                if c == "]":
                    issue("Unconsumed closing bracket", n, i+1)
                    allow_break = False
                    i += 1; continue
                if c == "[" or s[i:i+2] == "![":
                    try:
                        end, _, dest, kind = inline_link(s, i)
                    except Problem as exc:
                        # Genuine inline links have precedence over task-shaped
                        # labels. A non-link task marker needs a complete token,
                        # a whitespace/end boundary and no reference continuation.
                        if (c == "[" and
                                re.fullmatch(r" {0,3}(?:>\s*)*(?:[-+*]|[0-9]+[.)]) ", s[:i]) and
                                s[i:i+3] in ("[ ]", "[x]", "[X]") and
                                (i+3 == len(s) or s[i+3] in " \t") and
                                not self.continuation(n, i+3)):
                            i += 3; continue
                        # Literal fallback is allowed only absent apparent link/reference continuations.
                        close = s.find("]", i+1)
                        apparent = close >= 0 and self.continuation(n, close+1)
                        image = s[i:i+2] == "!["
                        interval = INTERVAL.match(s, i) if not image else None
                        numeric = re.match(r"\[[0-9]+\]", s[i:]) if not image else None
                        ident_before = re.search(r"(?<![A-Za-z0-9_])" + IDENT + r"$", s[:i])
                        if interval and not self.continuation(n, interval.end()):
                            # A later independent link must not be mistaken for this label's continuation.
                            if not apparent or "[" in s[interval.end():close]:
                                content = True
                                i = interval.end(); continue
                        if numeric and ident_before and not apparent:
                            content = True
                            i += len(numeric[0]); continue
                        if not image and not s[:i].strip(" \t"):
                            joined, last = s[i:], n
                            while last+1 < len(self.lines) and self.active[last+1] and self.lines[last+1].strip():
                                if "]" in joined:
                                    break
                                last += 1; joined += "\n" + self.lines[last]
                            array = ARRAY.fullmatch(joined.rstrip(" \t"))
                            if array and not any(x.startswith(("    ", "\t")) for x in self.lines[n:last+1]) and not self.continuation(last, len(self.lines[last].rstrip(" \t"))):
                                if last != n:
                                    skip_until = (last, len(self.lines[last])); break
                                i = len(s); continue
                        issue(str(exc), n, i+1)
                        # An apparent multiline construct can consume subsequent nonblank lines.
                        following = n + 1
                        while following < len(self.lines) and self.lines[following].strip():
                            self.active[following] = False
                            following += 1
                        break
                    else:
                        if not discovering:
                            self.link(n, i, kind, dest)
                        content = True
                        i = end; continue
                content = content or (i >= inline_start and c not in " \t|")
                i += 1
            previous = None if not s.strip() else "heading" if heading else "break" if thematic else "prose"
            n += 1


def decoded_token(token, path=False):
    require(not re.search(r"%(?![0-9A-Fa-f]{2})", token), "Invalid percent triplet")
    require(not re.search(r"%(?:2f|3f|23)", token, re.I), "Encoded slash/query/fragment delimiter")
    value = urllib.parse.unquote_to_bytes(token).decode("utf-8", "strict")
    require(not any(ord(c) < 32 or ord(c) == 127 or c in "\\%" for c in value),
            "Unsupported decoded control/backslash/residual percent")
    if path:
        for raw, decoded in zip(token.split("/"), value.split("/")):
            require(not ("%" in raw and decoded in (".", "..")), "Encoded dot segment")
    return value


def source_lines(link, blob, store):
    fragment = SOURCE_FRAGMENT.fullmatch(link["fragment"])
    reason = f"Source lines: blob={blob}; "
    if not fragment:
        raise Problem(reason + "result=unsupported-fragment")
    raw = store.get(blob, "blob")
    try:
        raw.decode("utf-8", "strict")
    except UnicodeDecodeError:
        raise Problem(reason + "result=unsupported-text; cause=invalid-utf8") from None
    require(b"\0" not in raw, reason + "result=unsupported-text; cause=nul")
    require(not re.search(rb"\r(?!\n)", raw), reason + "result=unsupported-text; cause=bare-cr")
    total = str(raw.count(b"\n") + bool(raw and not raw.endswith(b"\n")))
    first, last = fragment[1], fragment[2] or fragment[1]
    # Canonical positive decimal strings can be ordered without unbounded
    # integer conversion. A reversed range takes precedence over its bounds.
    first_key, last_key = (len(first), first), (len(last), last)
    if first_key > last_key:
        result = "reversed"
    elif last_key > (len(total), total):
        result = "out-of-range"
    else:
        result = "in-range"
    link.update(anchor_outcome="PASS" if result == "in-range" else "FAIL",
                reason=reason + f"first={first}; last={last}; total={total}; result={result}")


def resolve_link(link, entries, directories, headings, store):
    dest = link["destination"]
    if re.match(r"https?://", dest, re.I):
        parsed = urllib.parse.urlsplit(dest)
        require(parsed.netloc and not any(c.isspace() or ord(c) < 32 or ord(c) == 127 for c in dest),
                "Invalid external HTTP(S) destination")
        link.update(target_outcome="NOT RUN", anchor_outcome="NOT APPLICABLE", reason="External availability disabled")
        return
    require(not re.match(r"[A-Za-z][A-Za-z0-9+.-]*:", dest) and not dest.startswith("/"),
            "Unsupported scheme or absolute destination")
    require("?" not in dest and "\\" not in dest and dest.count("#") <= 1, "Unsupported relative destination")
    raw, sep, fragment = dest.partition("#")
    if sep:
        require(fragment, "Empty fragment")
        link["fragment"] = decoded_token(fragment)
    path = decoded_token(raw, path=True)
    require(path or sep, "Empty destination")
    parts = link["path"].split("/")[:-1]
    target = link["path"] if not path else None
    if path:
        segments = path.split("/")
        require(all(segments[:-1]), "Empty interior path segment")
        for i, segment in enumerate(segments):
            if segment == "" and i == len(segments)-1:
                continue
            require(segment != "", "Empty interior path segment")
            if segment == ".":
                continue
            if segment == "..":
                require(parts, "Destination escapes candidate root")
                parts.pop(); continue
            parts.append(segment)
            current = relpath("/".join(parts))
            if current in entries and entries[current][0] == "120000":
                raise Problem("Symlink target or ancestor")
            if current not in entries and current not in directories:
                link["target"] = current if i == len(segments)-1 else None
                raise Problem("Missing candidate target/prefix", "FAIL")
            if current in entries and (i < len(segments)-1 or path.endswith("/")):
                raise Problem("File used as directory/ancestor", "FAIL")
        target = "/".join(parts)
    link["target"] = target
    if target in entries and entries[target][0] == "120000":
        raise Problem("Symlink target")
    link["target_outcome"] = "PASS"
    if not sep:
        link.update(anchor_outcome="NOT APPLICABLE", reason="Candidate target included; no fragment")
        return
    require(link["kind"] != "image" and target in entries,
            "Fragment on image, directory or non-Markdown target")
    if target not in headings:
        mode, blob = entries[target]
        require(link["kind"] == "link" and mode in {"100644", "100755"},
                "Unsupported source fragment target")
        source_lines(link, blob, store)
        return
    complete, anchors = headings[target]
    require(complete, "Target heading inventory incomplete")
    link["anchor_outcome"] = "PASS" if link["fragment"] in anchors else "FAIL"
    link["reason"] = "Referenced anchor included" if link["anchor_outcome"] == "PASS" else "Missing referenced anchor"


def scan_documentation(e, base, candidate, store):
    headings = {}
    for path, (mode, blob) in sorted(candidate.items()):
        if not re.search(r"\.(?:md|markdown)$", path, re.I | re.ASCII):
            continue
        entry = dict(path=path, mode=mode, blob=blob, scan_outcome="BLOCKED", reason="Scan unavailable",
                     heading_complete=False, whitespace_applicable=False, added_lines_checked=0)
        e["paths"].append(entry)
        old = base.get(path)
        entry["whitespace_applicable"] = mode != "120000" and (old != (mode, blob) and (old is None or old[1] != blob or old[0] == "120000"))
        if mode == "120000":
            doc_issue(e, "I2-DOC-SCAN", "BLOCKED", "Markdown symlink is unsupported", path)
            headings[path] = (False, set())
            continue
        try:
            raw = store.get(blob, "blob")
            new_lines = physical_lines(raw)
            parser = Markdown(path, raw, e)
            supported = parser.scan()
            entry.update(scan_outcome="PASS" if supported else "BLOCKED",
                         reason="Supported grammar scanned" if supported else "Unsupported Markdown syntax/context",
                         heading_complete=parser.heading_complete)
            headings[path] = (parser.heading_complete, parser.used)
        except (Problem, UnicodeError) as exc:
            doc_issue(e, "I2-DOC-SCAN", "BLOCKED", "Unsupported Markdown encoding/content: " + (str(exc) if isinstance(exc, Problem) else "invalid UTF-8"), path)
            headings[path] = (False, set())
            if entry["whitespace_applicable"]:
                doc_issue(e, "I2-DOC-WHITESPACE", "BLOCKED", "Candidate lines unavailable", path)
            continue
        if not entry["whitespace_applicable"]:
            continue
        try:
            old_lines = physical_lines(store.get(old[1], "blob")) if old and old[0] != "120000" else []
        except (Problem, UnicodeError):
            doc_issue(e, "I2-DOC-WHITESPACE", "BLOCKED", "Baseline Markdown encoding/line endings unsupported", path)
            continue
        added = []
        for tag, _, _, start, end in difflib.SequenceMatcher(None, old_lines, new_lines, autojunk=False).get_opcodes():
            if tag in ("insert", "replace"):
                added.extend(range(start, end))
        entry["added_lines_checked"] = len(added)
        eof = len(new_lines)
        while eof and not line_text(new_lines[eof-1]).strip(" \t"):
            eof -= 1
        for n in added:
            s = line_text(new_lines[n])
            rules = []
            trailing = re.search(r"[ \t]+$", s)
            if trailing:
                rules.append((trailing.start()+1, "trailing-whitespace"))
            indent = re.match(r"[ \t]*", s)[0]
            for match in re.finditer(r" (?=\t)", indent):
                rules.append((match.start()+1, "space-before-tab"))
            if n >= eof:
                rules.append((1, "blank-at-eof"))
            for column, rule in rules:
                e["whitespace"].append(dict(path=path, line=n+1, column=column, rule=rule))
                doc_issue(e, "I2-DOC-WHITESPACE", "FAIL", rule, path, n+1, column)
    directories = {""}
    for path in candidate:
        parts = path.split("/")
        directories.update("/".join(parts[:n]) for n in range(1, len(parts)))
    for link in e["links"]:
        try:
            resolve_link(link, candidate, directories, headings, store)
        except (Problem, ValueError, UnicodeError) as exc:
            outcome = exc.outcome if isinstance(exc, Problem) else "BLOCKED"
            # Target inclusion may already be proved while fragment resolution is blocked.
            if link["target_outcome"] != "PASS":
                link["target_outcome"] = outcome
            link["anchor_outcome"] = "BLOCKED" if "#" in link["destination"] else "NOT APPLICABLE"
            link["reason"] = str(exc)
        for key, cid in (("target_outcome", "I2-DOC-TARGETS"), ("anchor_outcome", "I2-DOC-ANCHORS")):
            if link[key] not in ("PASS", "NOT APPLICABLE"):
                doc_issue(e, "I2-DOC-EXTERNAL" if link[key] == "NOT RUN" else cid,
                          link[key], link["reason"], link["path"], link["line"], link["column"])
    e["anchors"].sort(key=lambda x: (x["path"], x["line"], x["slug"]))
    e["links"].sort(key=lambda x: (x["path"], x["line"], x["column"], x["kind"], x["destination"]))
    e["whitespace"].sort(key=lambda x: (x["path"], x["line"], x["column"], x["rule"]))
    e["counts"] = dict(markdown_paths=len(e["paths"]), scanned_paths=sum(x["scan_outcome"] == "PASS" for x in e["paths"]),
                       added_lines_checked=sum(x["added_lines_checked"] for x in e["paths"]),
                       local_links=sum(x["target_outcome"] != "NOT RUN" for x in e["links"]),
                       external_links=sum(x["target_outcome"] == "NOT RUN" for x in e["links"]),
                       fragment_links=sum(x["target_outcome"] != "NOT RUN" and x["fragment"] is not None for x in e["links"]),
                       anchors=len(e["anchors"]), whitespace_violations=len(e["whitespace"]))


def documentation_checks(e):
    """Reduce complete item evidence, retaining failures even when blocked."""
    scan_complete = not any(x["check_id"] == "I2-DOC-SCAN" and x["outcome"] == "BLOCKED" for x in e["issues"])
    identity = not any(x["check_id"] == "I2-IDENTITY" for x in e["issues"]) and e["candidate_tree"] is not None
    applicable = {"I2-DOC-SCAN": len(e["paths"]),
                  "I2-DOC-WHITESPACE": sum(x["whitespace_applicable"] for x in e["paths"]),
                  "I2-DOC-TARGETS": e["counts"]["local_links"],
                  "I2-DOC-ANCHORS": e["counts"]["fragment_links"]}
    checks = []
    for cid in DOC_IDS:
        items = [x["outcome"] for x in e["issues"] if x["check_id"] == cid]
        if cid == "I2-DOC-EXTERNAL":
            outcome, reason = "NOT RUN", "External availability disabled; %d discovered links" % e["counts"]["external_links"]
        elif cid == "I2-IDENTITY" and not identity and not items:
            outcome, reason = "BLOCKED", "Verified identity unavailable"
        elif cid != "I2-IDENTITY" and not identity:
            outcome, reason = "BLOCKED", "Identity precondition unavailable; category not attempted"
        else:
            # Incomplete grammar leaves target/anchor coverage incomplete, even if known links resolve.
            dependency = cid in ("I2-DOC-TARGETS", "I2-DOC-ANCHORS") and not scan_complete
            blocked = sum(x in ("BLOCKED", "NOT RUN") for x in items) + int(dependency)
            failed = items.count("FAIL")
            if blocked or failed:
                outcome = "BLOCKED" if blocked else "FAIL"
                reason = "%d blocked/unperformed and %d failed items" % (blocked, failed)
                if dependency:
                    reason += "; incomplete grammar scan prevents complete coverage"
            elif cid == "I2-IDENTITY":
                outcome, reason = "PASS", "Validated I1 identity, baseline, assignment, source and authorized scope"
            elif not applicable[cid]:
                outcome, reason = "NOT APPLICABLE", "Complete relevant coverage establishes zero applicable items"
            else:
                outcome, reason = "PASS", "All %d applicable items checked" % applicable[cid]
        checks.append(dict(id=cid, outcome=outcome, reason=reason, evidence=["documentation.json"]))
    return checks


def validate_documentation(e):
    """Validate mandatory evidence before sealing a result, including empty coverage."""
    keys(e, ("schema_version", "command", "mission", "baseline", "candidate_tree", "expected_tree",
             "complete", "issues", "unicode_version", "paths", "anchors", "links", "whitespace", "counts"))
    require(type(e["schema_version"]) is int and e["schema_version"] == 1 and e["command"] == "docs",
            "Invalid documentation evidence version/command")
    require(type(e["complete"]) is bool and isinstance(e["unicode_version"], str) and e["unicode_version"],
            "Invalid documentation completeness/Unicode version")
    require(e["mission"] is None or isinstance(e["mission"], str) and e["mission"].strip(), "Invalid evidence mission")
    for k in ("candidate_tree", "expected_tree"):
        if e[k] is not None:
            oid(e[k])
    if e["baseline"] is not None:
        keys(e["baseline"], ("commit", "tree"))
        oid(e["baseline"]["commit"]); oid(e["baseline"]["tree"])
    require((e["candidate_tree"] is None) == (e["baseline"] is None), "Incomplete verified identity")
    if e["candidate_tree"] is not None:
        require(e["candidate_tree"] == e["expected_tree"], "Conflicting evidence identity")

    def count(value):
        require(type(value) is int and value >= 0, "Invalid evidence count")

    def reason(value):
        require(isinstance(value, str) and value.strip(), "Missing evidence reason")

    for k in ("paths", "anchors", "links", "whitespace", "issues"):
        require(type(e[k]) is list, "Invalid evidence array")
    for row in e["paths"]:
        keys(row, ("path", "mode", "blob", "scan_outcome", "reason", "heading_complete",
                   "whitespace_applicable", "added_lines_checked"))
        relpath(row["path"]); oid(row["blob"])
        require(row["mode"] in MODES and row["scan_outcome"] in ("PASS", "BLOCKED"), "Invalid scan entry")
        reason(row["reason"]); count(row["added_lines_checked"])
        require(type(row["heading_complete"]) is bool and type(row["whitespace_applicable"]) is bool,
                "Invalid scan applicability")
    require([x["path"] for x in e["paths"]] == sorted({x["path"] for x in e["paths"]}), "Invalid path coverage ordering")
    for row in e["anchors"]:
        keys(row, ("path", "line", "slug"))
        relpath(row["path"]); count(row["line"])
        require(row["line"] > 0 and isinstance(row["slug"], str) and row["slug"], "Invalid anchor")
    for row in e["links"]:
        keys(row, ("path", "line", "column", "kind", "destination", "target", "fragment",
                   "target_outcome", "anchor_outcome", "reason"))
        relpath(row["path"]); count(row["line"]); count(row["column"]); reason(row["reason"])
        require(row["line"] > 0 and row["column"] > 0 and row["kind"] in ("link", "image", "autolink") and
                isinstance(row["destination"], str) and row["destination"] and
                row["target_outcome"] in OUTCOMES and row["anchor_outcome"] in OUTCOMES,
                "Invalid link record")
        require(row["fragment"] is None or isinstance(row["fragment"], str) and row["fragment"], "Invalid fragment record")
        if row["target"] not in (None, ""):
            relpath(row["target"])
    for row in e["whitespace"]:
        keys(row, ("path", "line", "column", "rule"))
        relpath(row["path"]); count(row["line"]); count(row["column"])
        require(row["line"] > 0 and row["column"] > 0 and row["rule"] in
                ("trailing-whitespace", "space-before-tab", "blank-at-eof"), "Invalid whitespace violation")
    for row in e["issues"]:
        keys(row, ("check_id", "outcome", "reason", "path", "line", "column", "configuration", "target", "endpoint"))
        require(row["check_id"] in DOC_IDS and row["outcome"] in OUTCOMES and row["outcome"] != "PASS",
                "Invalid issue classification")
        reason(row["reason"])
        if row["path"] is not None:
            relpath(row["path"])
        for k in ("line", "column"):
            if row[k] is not None:
                count(row[k]); require(row[k] > 0, "Invalid issue location")
        require(all(row[k] is None for k in ("configuration", "target", "endpoint")), "Invalid documentation issue context")
    actual = dict(markdown_paths=len(e["paths"]), scanned_paths=sum(x["scan_outcome"] == "PASS" for x in e["paths"]),
                  added_lines_checked=sum(x["added_lines_checked"] for x in e["paths"]),
                  local_links=sum(x["target_outcome"] != "NOT RUN" for x in e["links"]),
                  external_links=sum(x["target_outcome"] == "NOT RUN" for x in e["links"]),
                  fragment_links=sum(x["target_outcome"] != "NOT RUN" and x["fragment"] is not None for x in e["links"]),
                  anchors=len(e["anchors"]), whitespace_violations=len(e["whitespace"]))
    keys(e["counts"], actual)
    for value in e["counts"].values():
        count(value)
    require(e["counts"] == actual, "Evidence counts disagree with recorded coverage")


def reduce_docs(checks, evidence, evidence_present=True):
    """Fail closed on required inventory/evidence before any result can be PASS."""
    try:
        validate_documentation(evidence)
        require(checks == documentation_checks(evidence), "Checks disagree with mandatory evidence")
    except (Problem, ValueError, TypeError, KeyError):
        return "BLOCKED"
    if not evidence_present or [x.get("id") for x in checks] != list(DOC_IDS):
        return "BLOCKED"
    for c in checks:
        if (set(c) != {"id", "outcome", "reason", "evidence"} or c["outcome"] not in OUTCOMES or
                not isinstance(c["reason"], str) or not c["reason"].strip() or
                c["evidence"] != ["documentation.json"]):
            return "BLOCKED"
    if any(c["outcome"] == "BLOCKED" or (c["outcome"] == "NOT RUN" and c["id"] != "I2-DOC-EXTERNAL") for c in checks):
        return "BLOCKED"
    if not evidence["complete"]:
        return "BLOCKED"
    return "FAIL" if any(c["outcome"] == "FAIL" for c in checks) else "PASS"


def documentation_error(exc):
    if isinstance(exc, OSError):
        return "Required local input/capability unavailable (%s, errno %s)" % (type(exc).__name__, exc.errno)
    if isinstance(exc, UnicodeError):
        return "Required input encoding is unsupported"
    reason = str(exc)
    if reason.startswith("Git failed ("):
        return reason.split(":", 1)[0] + "; required Git operation unavailable"
    return reason


def i2_requirements():
    require(sys.version_info >= (3, 11) and sys.platform == "linux", "Requires Python 3.11+ on Linux")
    version = subprocess.run(["git", "--version"], capture_output=True, check=True).stdout.decode()
    match = re.search(r"git version (\d+)\.(\d+)", version)
    require(match and tuple(map(int, match.groups())) >= (2, 43), "Requires Git 2.43+")


def i2_snapshot(snap, tree, store, a, base_tree, command):
    s, saved, base, candidate = retained(snap, tree, store)
    require(saved == a and s["baseline"] == {"commit": a["repository"]["base_commit"], "tree": base_tree},
            "Snapshot assignment/base mismatch", "FAIL")
    require(tree == s["candidate_tree"], command + " requires candidate identity", "FAIL")
    return s["baseline"], base, candidate


def i2_scope(a, base, candidate, actual_base):
    require(actual_base == base, "Baseline contents mismatch", "FAIL")
    scope_ok(a, changes(a, base, candidate))


def execute_docs(args):
    result = dict(schema_version=1, command="docs", mission=None, derived=True, verifier=None,
                  baseline=None, candidate_tree=None, checks=[], mechanical_outcome="BLOCKED", evidence=[],
                  limitations=["Mechanical documentation subset only; no semantic review or acceptance.",
                               "Raw snapshot is not publication equivalence; external links are not fetched."])
    e = documentation()
    out, scratch_dir = None, None
    try:
        repo, snap = absolute(args.repo), absolute(args.snapshot)
        # Establish destination safety before input validation so safe partial evidence can be retained.
        out = newdir(args.out, [repo, snap, absolute(args.assignment)])
        try:
            e["expected_tree"] = oid(args.tree)
            i2_requirements()
            a = assignment(args.assignment)
            e["mission"] = result["mission"] = a["mission"]
            base_tree = repo_check(repo, a, live=False)
            scratch_dir = Path(tempfile.mkdtemp(prefix="scratch-", dir=out))
            store = Store(scratch_dir / "objects.git", create=True)
            result["verifier"] = verifier(store)
            baseline, base, candidate = i2_snapshot(snap, args.tree, store, a, base_tree, "docs")
            i2_scope(a, base, candidate, base_entries(repo, a["repository"]["base_commit"], store))
            e["baseline"] = result["baseline"] = baseline
            e["candidate_tree"] = result["candidate_tree"] = args.tree
            result["evidence"].append(str(snap))
        except (Problem, OSError, ValueError, UnicodeError, KeyError, TypeError) as exc:
            outcome = exc.outcome if isinstance(exc, Problem) else "BLOCKED"
            doc_issue(e, "I2-IDENTITY", outcome, documentation_error(exc))
            print(str(exc), file=sys.stderr)
        else:
            scan_documentation(e, base, candidate, store)
        checks = documentation_checks(e)
        e["complete"] = not any(c["outcome"] == "BLOCKED" or (c["outcome"] == "NOT RUN" and c["id"] != "I2-DOC-EXTERNAL") for c in checks)
        order = {cid: n for n, cid in enumerate(DOC_IDS)}
        e["issues"].sort(key=lambda x: (order[x["check_id"]], x["path"] or "", x["line"] or 0, x["column"] or 0, x["reason"]))
        validate_documentation(e)
        write(out / "documentation.json", jsonbytes(e))
        result["evidence"].append("documentation.json")
        result["checks"] = checks
        result["mechanical_outcome"] = reduce_docs(checks, e, readfile(out / "documentation.json") == jsonbytes(e))
        write(out / "result.pending", jsonbytes(result))
        os.link(out / "result.pending", out / "result.json", follow_symlinks=False)
        os.unlink(out / "result.pending")
        print(json.dumps(dict(result=str(out / "result.json"), mechanical_outcome=result["mechanical_outcome"])))
        return {"PASS": 0, "FAIL": 1, "BLOCKED": 2}[result["mechanical_outcome"]]
    except (Problem, OSError, ValueError, UnicodeError, KeyError, TypeError) as exc:
        print(str(exc), file=sys.stderr)
        # Unsafe output or incomplete exclusive writes cannot promise completion.
        print(json.dumps(dict(command="docs", mechanical_outcome="BLOCKED", reason=str(exc))))
        return 2
    finally:
        if scratch_dir is not None:
            shutil.rmtree(scratch_dir)


TEST_IDS = ("I2-IDENTITY", "I2-TEST-MATRIX", "I2-TEST-BASELINE", "I2-TEST-CANDIDATE",
            "I2-TEST-LISTING", "I2-TEST-EXECUTION", "I2-TEST-PRESERVATION")
IDENTITY, MATRIX, BASELINE, CANDIDATE, LISTING, EXECUTION, PRESERVATION = TEST_IDS
TEST_ENDPOINTS = ("baseline", "candidate")
TEST_COMMANDS = ("listing", "execution")
TEST_INPUTS = {"matrix": MATRIX, "baseline_inventory": BASELINE, "candidate_inventory": CANDIDATE}
TEST_EVIDENCE = "test-inventory.json"
ABSENT = object()


def inventory_evidence():
    return dict(schema_version=1, command="test-inventory", mission=None, baseline=None, candidate_tree=None,
                expected_tree=None, complete=False, issues=[], inputs=dict.fromkeys(TEST_INPUTS),
                configurations=[], commands=[], targets=[], comparisons=[], differences=[],
                counts=dict(baseline_tests=0, candidate_tests=0, lost=0, added=0,
                            compared_targets=0, expected_targets=0))


def inventory_issue(e, check_id, outcome, reason, configuration=None, target=None, endpoint=None):
    e["issues"].append(dict(check_id=check_id, outcome=outcome, reason=reason, path=None, line=None, column=None,
                            configuration=configuration, target=target, endpoint=endpoint))


def inventory_json(data):
    def invalid_constant(_):
        raise Problem("Non-JSON numeric constant")

    try:
        return json.loads(data.decode("utf-8"), object_pairs_hook=unique, parse_constant=invalid_constant)
    except Problem as exc:
        # Duplicate key diagnostics must not copy arbitrary input field names into evidence.
        raise Problem("Duplicate JSON key or invalid numeric constant") from exc
    except (ValueError, RecursionError) as exc:
        raise Problem("Malformed or unsupported UTF-8 JSON") from exc


def inventory_text(value, label, trimmed=False):
    require(type(value) is str and value.strip(), label + " must be a nonblank string")
    require(not trimmed or value == value.strip(), label + " has surrounding whitespace")
    require(not any(unicodedata.category(c) in ("Cc", "Cs") for c in value),
            label + " contains a control character or lone surrogate")
    return value


def inventory_version(value):
    require(type(value) is int and value == 1, "Expected integer schema version 1")


def inventory_argv(value):
    require(type(value) is list and value, "Expected a nonempty argv array")
    for arg in value:
        inventory_text(arg, "Argument")


def inventory_nonnegative(value):
    return type(value) is int and value >= 0


def matrix_targets(value):
    require(type(value) is list and value, "Expected a nonempty matrix target list")
    targets = {}
    for row in value:
        keys(row, ("id", "empty_reason"))
        target = inventory_text(row["id"], "Target ID", trimmed=True)
        require(target not in targets, "Duplicate matrix target ID")
        if row["empty_reason"] is not None:
            inventory_text(row["empty_reason"], "Empty target reason")
        targets[target] = row
    return targets


def inventory_matrix(value):
    keys(value, ("schema_version", "configurations"))
    inventory_version(value["schema_version"])
    require(type(value["configurations"]) is list and value["configurations"],
            "Expected a nonempty matrix configuration list")
    matrix = {}
    for row in value["configurations"]:
        keys(row, ("id", "list_argv", "run_argv", "listing_only_reason", "baseline_targets", "candidate_targets"))
        config = inventory_text(row["id"], "Configuration ID", trimmed=True)
        require(config not in matrix, "Duplicate matrix configuration ID")
        inventory_argv(row["list_argv"])
        if row["run_argv"] is None:
            inventory_text(row["listing_only_reason"], "Listing-only reason")
        else:
            inventory_argv(row["run_argv"])
            require(row["listing_only_reason"] is None, "Execution requires a null listing-only reason")
        matrix[config] = dict(row, **{field: matrix_targets(row[field])
                                    for field in ("baseline_targets", "candidate_targets")})
    return matrix


def inventory_records(value, expected, label, report):
    """Index only unambiguous records; a duplicate invalidates that ID."""
    records, duplicates = {}, set()
    if type(value) is not list:
        report("Expected an array of " + label + " records")
        return records
    for row in value:
        try:
            require(type(row) is dict, "Expected a " + label + " record object")
            ident = inventory_text(row.get("id"), label + " ID", trimmed=True)
        except Problem as exc:
            report(str(exc))
            continue
        if ident not in expected:
            report("Unexpected " + label + " record")
        elif ident in records:
            duplicates.add(ident)
            report("Duplicate " + label + " record", ident)
        else:
            records[ident] = row
    for ident in duplicates:
        del records[ident]
    for ident in sorted(expected.keys() - records.keys() - duplicates):
        report("Missing " + label + " record", ident)
    return records


def inventory_command(value, argv, reason):
    if argv is None:
        require(value is None, "Listing-only execution requires an explicit null record")
        return "NOT APPLICABLE", reason
    require(value is not ABSENT, "Required command record unavailable")
    keys(value, ("argv", "state", "exit_code"))
    inventory_argv(value["argv"])
    require(value["argv"] == argv, "Recorded argv differs from matrix")
    state, code = value["state"], value["exit_code"]
    if state == "completed":
        require(type(code) is int, "Completed command requires an integer exit code")
        return ("FAIL", "Recorded command exited nonzero") if code else ("PASS", "Recorded command exited zero")
    require(state in ("not_run", "unavailable") and code is None, "Invalid command state or exit code")
    return ("NOT RUN", "Required command was not run") if state == "not_run" else (
        "BLOCKED", "Required command outcome unavailable")


def inventory_target_record(value):
    require(value is not None, "Target record missing or ambiguous")
    keys(value, ("id", "complete", "count", "tests"))
    count, tests = value["count"], value["tests"]
    require(inventory_nonnegative(count) and type(tests) is list and count == len(tests),
            "Target count must be a nonnegative integer matching the test array")
    return count, tests


def scan_inventory_endpoint(e, endpoint, raw, tree, matrix):
    check_id = BASELINE if endpoint == "baseline" else CANDIDATE
    configs = {}
    if raw is not None:
        try:
            value = inventory_json(raw)
            keys(value, ("schema_version", "tree", "configurations"))
            inventory_version(value["schema_version"])
            require(oid(value["tree"]) == tree, "Inventory tree does not match the verified endpoint")
            require(type(value["configurations"]) is list, "Inventory configurations must be an array")
        except Problem as exc:
            inventory_issue(e, check_id, "BLOCKED", str(exc), endpoint=endpoint)
        else:
            if matrix:
                configs = inventory_records(value["configurations"], matrix, "configuration",
                                            lambda reason, config=None: inventory_issue(
                                                e, check_id, "BLOCKED", reason, config, endpoint=endpoint))
    validated = {}
    for config, expected in sorted(matrix.items()):
        record = configs.get(config, {})
        if record and set(record) != {"id", "listing", "execution", "targets"}:
            inventory_issue(e, check_id, "BLOCKED", "Missing/unknown configuration fields", config, endpoint=endpoint)
        listing_ok = False
        for kind, cid, argv in (("listing", LISTING, expected["list_argv"]),
                                ("execution", EXECUTION, expected["run_argv"])):
            command = record.get(kind, ABSENT)
            try:
                outcome, reason = inventory_command(command, argv, expected["listing_only_reason"])
            except Problem as exc:
                outcome, reason, command = "BLOCKED", str(exc), None
            e["commands"].append(dict(endpoint=endpoint, configuration=config, kind=kind, outcome=outcome,
                                      reason=reason, **(command or dict.fromkeys(("argv", "state", "exit_code")))))
            if outcome != "PASS":
                inventory_issue(e, cid, outcome, reason, config, endpoint=endpoint)
            if kind == "listing":
                listing_ok = outcome == "PASS"
        if not listing_ok:
            inventory_issue(e, check_id, "BLOCKED", "Successful listing required for endpoint completeness",
                            config, endpoint=endpoint)
        expected_targets = expected[endpoint + "_targets"]
        records = {}
        if record:
            records = inventory_records(record.get("targets"), expected_targets, "target",
                                        lambda reason, target=None: inventory_issue(
                                            e, check_id, "BLOCKED", reason, config, target, endpoint))
        for target, expectation in sorted(expected_targets.items()):
            count = None
            record = records.get(target)
            try:
                count, tests = inventory_target_record(record)
                require(record["complete"] is True, "Target completeness must be literal true")
                for name in tests:
                    inventory_text(name, "Test name", trimmed=True)
                require((count == 0) == (expectation["empty_reason"] is not None),
                        "Target count conflicts with the matrix empty-target policy")
                require(listing_ok, "Target names lack a successful recorded listing")
            except Problem as exc:
                outcome, reason = "BLOCKED", str(exc)
                inventory_issue(e, check_id, outcome, reason, config, target, endpoint)
            else:
                outcome, reason = "PASS", "Complete target recording and successful listing"
                validated[config, target] = Counter(tests)
            e["targets"].append(dict(endpoint=endpoint, configuration=config, target=target,
                                     complete=outcome == "PASS", count=count, outcome=outcome, reason=reason))
    if matrix and not any(x["check_id"] == check_id for x in e["issues"]):
        require(bool(configs), "Internal error: missing endpoint coverage")
        if not any(counts for counts in validated.values()):
            inventory_issue(e, check_id, "BLOCKED", "Entire endpoint has zero recorded tests", endpoint=endpoint)
    return validated


def compare_inventories(e, matrix, baseline, candidate):
    for config, row in sorted(matrix.items()):
        old, new = row["baseline_targets"], row["candidate_targets"]
        for target in sorted(old.keys() | new.keys()):
            before, after = baseline.get((config, target)), candidate.get((config, target))
            removed = target not in new
            if removed:
                inventory_issue(e, MATRIX, "FAIL", "Baseline target removed from candidate matrix", config, target)
                inventory_issue(e, PRESERVATION, "FAIL", "Baseline target removed", config, target)
                if before is not None:
                    after = Counter()
            elif target not in old and after is not None:
                before = Counter()
            old_count = before.total() if before is not None else None
            new_count = after.total() if after is not None else None
            lost_count = added_count = None
            if before is None or after is None:
                outcome, reason = "BLOCKED", "Comparison requires complete authoritative target recordings"
                inventory_issue(e, PRESERVATION, outcome, reason, config, target)
            else:
                lost, added = before - after, after - before
                lost_count, added_count = lost.total(), added.total()
                for name in sorted(lost.keys() | added.keys()):
                    e["differences"].append(dict(configuration=config, target=target, name=name,
                                                 lost=lost[name], added=added[name]))
                if removed:
                    outcome, reason = "FAIL", "Baseline target removed"
                elif lost:
                    outcome, reason = "FAIL", "Baseline test occurrences lost"
                    inventory_issue(e, PRESERVATION, outcome, reason, config, target)
                else:
                    outcome, reason = "PASS", "All baseline test occurrences preserved"
            e["comparisons"].append(dict(configuration=config, target=target, baseline_count=old_count,
                                         candidate_count=new_count, lost_count=lost_count, added_count=added_count,
                                         outcome=outcome, reason=reason))


def inventory_counts(e):
    return dict(
        baseline_tests=sum(x["count"] for x in e["targets"] if x["endpoint"] == "baseline" and x["complete"]),
        candidate_tests=sum(x["count"] for x in e["targets"] if x["endpoint"] == "candidate" and x["complete"]),
        lost=sum(x["lost"] for x in e["differences"]), added=sum(x["added"] for x in e["differences"]),
        compared_targets=sum(x["outcome"] in ("PASS", "FAIL") for x in e["comparisons"]),
        expected_targets=len(e["comparisons"]))


def scan_test_inventories(e, raw):
    matrix = {}
    if raw["matrix"] is not None:
        try:
            matrix = inventory_matrix(inventory_json(raw["matrix"]))
        except Problem as exc:
            inventory_issue(e, MATRIX, "BLOCKED", str(exc))
    for config, row in sorted(matrix.items()):
        e["configurations"].append(dict(id=config, listing_only_reason=row["listing_only_reason"],
                                        baseline_targets=sorted(row["baseline_targets"].values(), key=lambda x: x["id"]),
                                        candidate_targets=sorted(row["candidate_targets"].values(), key=lambda x: x["id"])))
    baseline = scan_inventory_endpoint(e, "baseline", raw["baseline_inventory"], e["baseline"]["tree"], matrix)
    candidate = scan_inventory_endpoint(e, "candidate", raw["candidate_inventory"], e["candidate_tree"], matrix)
    compare_inventories(e, matrix, baseline, candidate)
    e["counts"] = inventory_counts(e)
    if not matrix:
        for cid in (BASELINE, CANDIDATE, LISTING, EXECUTION, PRESERVATION):
            inventory_issue(e, cid, "BLOCKED", "Validated matrix unavailable; expected coverage cannot be determined")
    elif any(row["check_id"] in (BASELINE, CANDIDATE) and row["outcome"] == "BLOCKED" for row in e["issues"]):
        inventory_issue(e, PRESERVATION, "BLOCKED", "Incomplete endpoint evidence; comparison totals are partial")


def test_inventory_checks(e):
    issues = {cid: Counter() for cid in TEST_IDS}
    for row in e["issues"]:
        issues[row["check_id"]][row["outcome"]] += 1
    checks = []
    for cid, outcomes in issues.items():
        blocked = outcomes["BLOCKED"] + outcomes["NOT RUN"]
        failed = outcomes["FAIL"]
        if blocked or failed:
            outcome = "BLOCKED" if blocked else "FAIL"
            reason = f"{blocked} blocked/unperformed and {failed} failed items"
        elif cid == EXECUTION and all(row["outcome"] == "NOT APPLICABLE"
                                      for row in e["commands"] if row["kind"] == "execution"):
            outcome, reason = "NOT APPLICABLE", "All endpoint configurations are explicitly listing-only"
        else:
            outcome, reason = "PASS", "All required items validated"
        checks.append(dict(id=cid, outcome=outcome, reason=reason, evidence=[TEST_EVIDENCE]))
    return checks


def validate_inventory_evidence(e):
    """Check the required evidence inventory and its internal consistency before sealing."""
    keys(e, ("schema_version", "command", "mission", "baseline", "candidate_tree", "expected_tree",
             "complete", "issues", "inputs", "configurations", "commands", "targets", "comparisons",
             "differences", "counts"))
    inventory_version(e["schema_version"])
    require(e["command"] == "test-inventory" and type(e["complete"]) is bool, "Invalid evidence command/completeness")
    require(e["mission"] is None or type(e["mission"]) is str and e["mission"].strip(), "Invalid evidence mission")
    for field in ("candidate_tree", "expected_tree"):
        if e[field] is not None:
            oid(e[field])
    if e["baseline"] is not None:
        keys(e["baseline"], ("commit", "tree"))
        oid(e["baseline"]["commit"])
        oid(e["baseline"]["tree"])
    keys(e["inputs"], TEST_INPUTS)
    for field in ("issues", "configurations", "commands", "targets", "comparisons", "differences"):
        require(type(e[field]) is list, "Invalid evidence array")

    issue_items = set()
    unmatched_applicability = set()
    for row in e["issues"]:
        keys(row, ("check_id", "outcome", "reason", "path", "line", "column", "configuration", "target", "endpoint"))
        require(row["check_id"] in TEST_IDS and row["outcome"] in OUTCOMES - {"PASS"} and
                row["endpoint"] in (*TEST_ENDPOINTS, None) and all(row[k] is None for k in ("path", "line", "column")),
                "Invalid inventory issue")
        inventory_text(row["reason"], "Issue reason")
        for field in ("configuration", "target"):
            if row[field] is not None:
                inventory_text(row[field], field, trimmed=True)
        item = (row["check_id"], row["outcome"], row["reason"], row["endpoint"],
                row["configuration"], row["target"])
        if row["outcome"] == "NOT APPLICABLE":
            require(row["check_id"] == EXECUTION and item not in issue_items,
                    "Invalid or duplicate inventory applicability issue")
            unmatched_applicability.add(item)
        issue_items.add(item)

    def has_issue(cid, outcomes):
        return any(row["check_id"] == cid and row["outcome"] in outcomes for row in e["issues"])

    def issue_for(row, cid):
        if row["outcome"] != "PASS":
            item = (cid, row["outcome"], row["reason"], row.get("endpoint"),
                    row.get("configuration"), row.get("target"))
            require(item in issue_items, "Missing non-PASS item issue")
            unmatched_applicability.discard(item)

    for field, cid in TEST_INPUTS.items():
        digest = e["inputs"][field]
        require(has_issue(cid, {"BLOCKED"}) if digest is None else
                type(digest) is str and re.fullmatch(r"[0-9a-f]{64}", digest), "Invalid input hash")
    if e["candidate_tree"] is None:
        require(has_issue(IDENTITY, {"FAIL", "BLOCKED"}) and not e["configurations"] and
                all(has_issue(cid, {"BLOCKED"}) for cid in TEST_IDS[1:]), "Missing identity dependency issues")
    else:
        require(e["baseline"] is not None and e["candidate_tree"] == e["expected_tree"] and e["mission"] is not None and
                not has_issue(IDENTITY, OUTCOMES), "Conflicting evidence identity")
    require(bool(e["configurations"]) != has_issue(MATRIX, {"BLOCKED"}), "Missing or inconsistent matrix evidence")
    if not e["configurations"]:
        require(all(has_issue(cid, {"BLOCKED"}) for cid in TEST_IDS[2:]), "Missing matrix dependency issues")
    configs, expected_targets = {}, {endpoint: {} for endpoint in TEST_ENDPOINTS}
    for row in e["configurations"]:
        keys(row, ("id", "baseline_targets", "candidate_targets", "listing_only_reason"))
        config = inventory_text(row["id"], "Configuration ID", trimmed=True)
        require(config not in configs, "Duplicate configuration evidence")
        configs[config] = row["listing_only_reason"]
        if configs[config] is not None:
            inventory_text(configs[config], "Listing-only reason")
        for endpoint in TEST_ENDPOINTS:
            targets = matrix_targets(row[endpoint + "_targets"])
            require(list(targets) == sorted(targets), "Invalid matrix target ordering")
            expected_targets[endpoint].update({(config, target): info["empty_reason"] for target, info in targets.items()})
    require(list(configs) == sorted(configs), "Invalid evidence configuration ordering")

    commands = []
    listings = set()
    for row in e["commands"]:
        keys(row, ("endpoint", "configuration", "kind", "argv", "state", "exit_code", "outcome", "reason"))
        endpoint, config, kind = row["endpoint"], row["configuration"], row["kind"]
        require(kind in TEST_COMMANDS and config in configs, "Unexpected command evidence")
        commands.append((endpoint, config, kind))
        inventory_text(row["reason"], "Command reason")
        listing_only = kind == "execution" and configs[config] is not None
        if row["argv"] is None:
            require(row["state"] is None and row["exit_code"] is None and
                    (row["outcome"] == "BLOCKED" or listing_only and row["outcome"] == "NOT APPLICABLE" and
                     row["reason"] == configs[config]), "Invalid absent command evidence")
        else:
            require(not listing_only, "Unexpected recorded execution for listing-only configuration")
            record = {key: row[key] for key in ("argv", "state", "exit_code")}
            require((row["outcome"], row["reason"]) == inventory_command(record, row["argv"], None),
                    "Inconsistent command classification")
        issue_for(row, LISTING if kind == "listing" else EXECUTION)
        if kind == "listing" and row["outcome"] == "PASS":
            listings.add((endpoint, config))
    require(commands == [(endpoint, config, kind) for endpoint in TEST_ENDPOINTS
                         for config in configs for kind in TEST_COMMANDS], "Incomplete command row inventory")
    require(not unmatched_applicability, "Applicability issue lacks a matching listing-only execution record")

    target_order, totals = [], {endpoint: {} for endpoint in TEST_ENDPOINTS}
    for row in e["targets"]:
        keys(row, ("endpoint", "configuration", "target", "complete", "count", "outcome", "reason"))
        endpoint, key = row["endpoint"], (row["configuration"], row["target"])
        target_order.append((endpoint, key))
        require(key in expected_targets[endpoint], "Unexpected target evidence")
        inventory_text(row["reason"], "Target reason")
        require(type(row["complete"]) is bool and row["outcome"] == ("PASS" if row["complete"] else "BLOCKED"),
                "Inconsistent target completeness")
        count = row["count"]
        if count is not None:
            require(inventory_nonnegative(count), "Invalid recorded target count")
        if row["complete"]:
            require(count is not None and (count == 0) == (expected_targets[endpoint][key] is not None) and
                    (endpoint, key[0]) in listings, "Complete target requires a successful listing and empty policy")
            totals[endpoint][key] = count
        issue_for(row, BASELINE if endpoint == "baseline" else CANDIDATE)
    require(target_order == [(endpoint, key) for endpoint in TEST_ENDPOINTS
                             for key in sorted(expected_targets[endpoint])], "Incomplete target row inventory")
    if configs:
        for endpoint, cid in zip(TEST_ENDPOINTS, (BASELINE, CANDIDATE)):
            if not any(totals[endpoint].values()):
                require(has_issue(cid, {"BLOCKED"}), "Zero-test endpoint lacks a blocker")

    difference_order, lost, added = [], Counter(), Counter()
    for row in e["differences"]:
        keys(row, ("configuration", "target", "name", "lost", "added"))
        key = (row["configuration"], row["target"])
        name = inventory_text(row["name"], "Test name", trimmed=True)
        difference_order.append((*key, name))
        require(all(inventory_nonnegative(row[k]) for k in ("lost", "added")) and
                (row["lost"] > 0) != (row["added"] > 0), "Invalid identity difference")
        lost[key] += row["lost"]
        added[key] += row["added"]
    require(difference_order == sorted(set(difference_order)), "Invalid identity difference ordering")
    comparisons, compared = [], set()
    for row in e["comparisons"]:
        keys(row, ("configuration", "target", "baseline_count", "candidate_count", "lost_count", "added_count",
                   "outcome", "reason"))
        key = (row["configuration"], row["target"])
        comparisons.append(key)
        inventory_text(row["reason"], "Comparison reason")
        before, after = (totals[endpoint].get(key) for endpoint in TEST_ENDPOINTS)
        removed = key not in expected_targets["candidate"]
        if removed and before is not None:
            after = 0
        if key not in expected_targets["baseline"] and after is not None:
            before = 0
        for field in ("baseline_count", "candidate_count", "lost_count", "added_count"):
            require(row[field] is None or inventory_nonnegative(row[field]), "Invalid comparison count")
        require((row["baseline_count"], row["candidate_count"]) == (before, after), "Inconsistent comparison coverage")
        if before is None or after is None:
            require(row["outcome"] == "BLOCKED" and row["lost_count"] is None and row["added_count"] is None,
                    "Incomplete comparison cannot report differences")
        else:
            compared.add(key)
            require(lost[key] <= before and added[key] <= after and before - lost[key] == after - added[key] and
                    (row["lost_count"], row["added_count"]) == (lost[key], added[key]) and
                    row["outcome"] == ("FAIL" if removed or lost[key] else "PASS"), "Inconsistent comparison result")
        issue_for(row, PRESERVATION)
        if removed:
            require((MATRIX, "FAIL", "Baseline target removed from candidate matrix", None, *key) in issue_items and
                    (PRESERVATION, "FAIL", "Baseline target removed", None, *key) in issue_items,
                    "Missing removal findings")
    require(comparisons == sorted(expected_targets["baseline"].keys() | expected_targets["candidate"].keys())
            and lost.keys() <= compared and added.keys() <= compared, "Incomplete comparison row inventory")
    require(all(inventory_nonnegative(x) for x in e["counts"].values()) and e["counts"] == inventory_counts(e),
            "Invalid inventory evidence totals")


def reduce_test_inventory(checks, evidence, evidence_present=True):
    """Only a complete, consistent check and evidence inventory can pass."""
    try:
        validate_inventory_evidence(evidence)
        require(checks == test_inventory_checks(evidence) and [x["id"] for x in checks] == list(TEST_IDS),
                "Invalid required check inventory")
        require(evidence_present and evidence["complete"] and
                all(x["outcome"] not in ("BLOCKED", "NOT RUN") for x in checks), "Required evidence incomplete")
    except (Problem, ValueError, TypeError, KeyError, AttributeError):
        return "BLOCKED"
    return "FAIL" if any(x["outcome"] == "FAIL" for x in checks) else "PASS"


def execute_test_inventory(args):
    e = inventory_evidence()
    result = dict(schema_version=1, command="test-inventory", mission=None, derived=True, verifier=None,
                  baseline=None, candidate_tree=None, checks=[], mechanical_outcome="BLOCKED", evidence=[],
                  limitations=["Mechanical comparison of recorded evidence only; argv is never executed.",
                               "Recordings do not establish execution truth, collection completeness, test body "
                               "or semantic preservation, or acceptance.",
                               "Raw snapshot is not publication equivalence."])
    scratch_dir = None
    try:
        repo, snap = absolute(args.repo), absolute(args.snapshot)
        input_paths = {key: getattr(args, key) for key in TEST_INPUTS}
        out = newdir(args.out, [repo, snap, absolute(args.assignment), *map(os.path.abspath, input_paths.values())])
        phase = "Expected candidate tree"
        try:
            e["expected_tree"] = oid(args.tree)
            phase = "Python/Git prerequisites"
            i2_requirements()
            phase = "Assignment input"
            a = assignment(args.assignment)
            e["mission"] = result["mission"] = a["mission"]
            phase = "Repository baseline binding"
            base_tree = repo_check(repo, a, live=False)
            phase = "Verifier identity"
            scratch_dir = Path(tempfile.mkdtemp(prefix="scratch-", dir=out))
            store = Store(scratch_dir / "objects.git", create=True)
            result["verifier"] = verifier(store)
            phase = "Pinned baseline reconstruction"
            commit = a["repository"]["base_commit"]
            actual_base = base_entries(repo, commit, store)
            require(store.tree(actual_base) == base_tree, "Baseline reconstruction mismatch", "FAIL")
            e["baseline"] = result["baseline"] = dict(commit=commit, tree=base_tree)
            phase = "Retained snapshot and authorized scope"
            _, base, candidate = i2_snapshot(snap, args.tree, store, a, base_tree, "test-inventory")
            i2_scope(a, base, candidate, actual_base)
            e["candidate_tree"] = result["candidate_tree"] = args.tree
            result["evidence"].append(str(snap))
        except (Problem, OSError, ValueError, KeyError, TypeError, RecursionError, subprocess.SubprocessError) as exc:
            outcome = exc.outcome if isinstance(exc, Problem) else "BLOCKED"
            reason = phase + " unavailable or invalid"
            if isinstance(exc, Problem) and outcome == "FAIL":
                reason = str(exc)
            inventory_issue(e, IDENTITY, outcome, reason)
            for cid in TEST_IDS[1:]:
                inventory_issue(e, cid, "BLOCKED", "Identity precondition unavailable; category not attempted")
        raw = dict.fromkeys(TEST_INPUTS)
        for key, path in input_paths.items():
            try:
                raw[key] = readfile(path)
            except (Problem, OSError, ValueError) as exc:
                endpoint = {"baseline_inventory": "baseline", "candidate_inventory": "candidate"}.get(key)
                inventory_issue(e, TEST_INPUTS[key], "BLOCKED", "Required input unreadable or unsafe", endpoint=endpoint)
                print(documentation_error(exc), file=sys.stderr)
            else:
                e["inputs"][key] = hashlib.sha256(raw[key]).hexdigest()
        if e["candidate_tree"] is not None:
            scan_test_inventories(e, raw)
        e["issues"].sort(key=lambda x: (TEST_IDS.index(x["check_id"]),
                                       (None, *TEST_ENDPOINTS).index(x["endpoint"]),
                                       x["configuration"] or "", x["target"] or "", x["reason"]))
        checks = test_inventory_checks(e)
        e["complete"] = all(row["outcome"] not in ("BLOCKED", "NOT RUN") for row in checks)
        validate_inventory_evidence(e)
        payload = jsonbytes(e)
        write(out / TEST_EVIDENCE, payload)
        result["evidence"].append(TEST_EVIDENCE)
        result["checks"] = checks
        result["mechanical_outcome"] = reduce_test_inventory(checks, e, readfile(out / TEST_EVIDENCE) == payload)
        write(out / "result.pending", jsonbytes(result))
        os.link(out / "result.pending", out / "result.json", follow_symlinks=False)
        os.unlink(out / "result.pending")
        print(json.dumps(dict(result=str(out / "result.json"), mechanical_outcome=result["mechanical_outcome"])))
        return {"PASS": 0, "FAIL": 1, "BLOCKED": 2}[result["mechanical_outcome"]]
    except (Problem, OSError, ValueError, KeyError, TypeError) as exc:
        print(str(exc), file=sys.stderr)
        print(json.dumps(dict(command="test-inventory", mechanical_outcome="BLOCKED", reason=documentation_error(exc))))
        return 2
    finally:
        if scratch_dir is not None:
            shutil.rmtree(scratch_dir)


I3_ERRORS = (Problem, OSError, ValueError, TypeError, KeyError, RecursionError, subprocess.SubprocessError)
I3_IDS = ("I3-IDENTITY", "I3-RECORD", "I3-REFERENCES", "I3-ANCHOR", "I3-PRODUCERS")
I3_ID = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]*")
I3_TRANSFERS = ("upload", "retain", "on-request")
I3_ENDPOINTS = ("diff", "replay")
I3_I1 = {
    "freeze": ("I1-INPUT", "I1-SCOPE", "I1-STABILITY", "I1-OPERATION"),
    "scope": ("I1-INPUT", "I1-RETAINED", "I1-OPERATION"),
    "validate": ("I1-INPUT", "I1-RETAINED", "I1-OPERATION"),
    "diff": ("I1-INPUT", "I1-REPLAY", "I1-OPERATION"),
    "replay": ("I1-INPUT", "I1-REPLAY", "I1-OPERATION"),
}
I3_COMPANIONS = {"docs": ("documentation.json", DOC_IDS), "test-inventory": (TEST_EVIDENCE, TEST_IDS)}
I3_FREEZE_FILES = ("assignment.json", "snapshot.json", "objects.git")
I3_DIR = os.O_PATH | os.O_DIRECTORY | os.O_NOFOLLOW


def object_id(kind, data):
    digest = hashlib.sha1(f"{kind} {len(data)}\0".encode("ascii"))
    digest.update(data)
    return digest.hexdigest()


class ReadOnlyGitHashes:
    """Reconstruct canonical Git identity in memory, with no writable Git store."""

    def put(self, kind, data):
        return object_id(kind, data)

    def tree(self, entries):
        dirs = {}
        for path, entry in entries.items():
            parent, _, name = path.rpartition("/")
            dirs.setdefault(parent, {})[name.encode("utf-8")] = entry
            while parent:
                parent, _, name = parent.rpartition("/")
                row = dirs.setdefault(parent, {})
                key = name.encode("utf-8") + b"/"
                if key in row:
                    break
                require(name.encode("utf-8") not in row, "File/directory collision")
                row[key] = None

        def build(parent):
            data = bytearray()
            for name, entry in sorted(dirs.get(parent, {}).items()):
                if entry is None:
                    component = name[:-1].decode("utf-8")
                    mode, identity = "40000", build(parent + "/" + component if parent else component)
                    name = name[:-1]
                    require(name not in dirs[parent], "File/directory collision")
                else:
                    mode, identity = entry
                data.extend(mode.encode("ascii") + b" " + name + b"\0" + bytes.fromhex(identity))
            return object_id("tree", data)

        return build("")


def handoff_path(value):
    inventory_text(value, "Path")
    require(value.startswith("/") and all(p not in ("", ".", "..") for p in value[1:].split("/")),
            "Expected an absolute Linux path with ordinary components")
    return Path(value)


def mount_path(raw):
    escapes = {b"040": b" ", b"011": b"\t", b"012": b"\n", b"134": b"\\"}

    def decode(match):
        code = match[1]
        require(code in escapes, "Unsupported mountinfo escape")
        return escapes[code]

    value = os.fsdecode(re.sub(rb"\\([0-7]{3}|.?)", decode, raw))
    require(value == "/" or (value.startswith("/") and
            all(p not in ("", ".", "..") for p in value[1:].split("/"))),
            "Malformed mountinfo path")
    return Path(value)


def mount_table():
    table = {}
    with open("/proc/self/mountinfo", "rb") as stream:
        raw = stream.read()
    for row in raw.split(b"\n")[:-1]:
        fields = row.split(b" ")
        require(b"-" in fields[6:] and all(fields), "Malformed mountinfo fields")
        sep = fields.index(b"-", 6)
        require(sep >= 6 and len(fields) == sep + 4 and
                all(re.fullmatch(rb"[0-9]+", s) for s in fields[:2]) and
                re.fullmatch(rb"[0-9]+:[0-9]+", fields[2]), "Malformed mountinfo record")
        mid, parent = map(int, fields[:2])
        require(mid > 0 and parent > 0 and mid not in table, "Ambiguous mount IDs")
        device = tuple(map(int, fields[2].split(b":")))
        table[mid] = (parent, device, mount_path(fields[3]), mount_path(fields[4]),
                      fields[sep + 1].decode("ascii"), b"rw" in fields[5].split(b","))
    require(table and raw.endswith(b"\n"), "Incomplete mountinfo")
    return table


def descriptor_identity(fd):
    info = os.fstat(fd)
    with open(f"/proc/self/fdinfo/{fd}", "rb") as stream:
        ids = re.findall(rb"^mnt_id:[ \t]+([0-9]+)$", stream.read(), re.MULTILINE)
    require(len(ids) == 1, "Descriptor mount ID unavailable")
    return (int(ids[0]), (os.major(info.st_dev), os.minor(info.st_dev)), info.st_ino, info.st_mode)


def observe_path(path, kind, stack):
    """Keep the terminal descriptor open and record actual component identities."""
    fd = os.open("/", I3_DIR)
    try:
        chain = [(Path("/"), descriptor_identity(fd))]
        parts = path.parts[1:]
        position = Path("/")
        for i, part in enumerate(parts):
            leaf = i == len(parts) - 1
            flags = os.O_PATH | os.O_NOFOLLOW if leaf and kind == "file" else I3_DIR
            try:
                child = os.open(part, flags, dir_fd=fd)
            except FileNotFoundError:
                stack.callback(os.close, fd)
                return fd, tuple(chain), False
            os.close(fd)
            fd = child
            position /= part
            identity = descriptor_identity(fd)
            require(stat.S_ISREG(identity[3]) if leaf and kind == "file" else stat.S_ISDIR(identity[3]),
                    "Unsafe input type or symlink")
            chain.append((position, identity))
        stack.callback(os.close, fd)
        return fd, tuple(chain), True
    except BaseException:
        os.close(fd)
        raise


def checked_route(table, inputs, parent):
    """Prove isolation using mount metadata and descriptors, without directory enumeration."""
    presentations = {}
    for mid, mount in table.items():
        presentations.setdefault(mount[3], []).append(mid)

    def check_chain(chain):
        previous = None
        for path, (mid, device, _, _) in chain:
            require(mid in table and table[mid][1] == device, "Descriptor/mount device mismatch")
            record = table[mid]
            require(path.is_relative_to(record[3]), "Descriptor outside observed mount")
            if mid != previous:
                require(record[3] == path and presentations[path] == [mid] and
                        (previous is None or record[0] == previous), "Ambiguous mount ancestry")
            else:
                require(path not in presentations, "Hidden mount in descriptor ancestry")
            previous = mid

    check_chain(parent)
    write_id, write_device, _, _ = parent[-1][1]
    write = table[write_id]
    require(write[2] == Path("/") and sum(m[1] == write_device for m in table.values()) == 1,
            "Write device must have a single direct mount presentation")
    require(write[5], "Output mount is read-only")
    roots = set()
    missing_ancestors = set()
    input_ids = set()
    for chain, kind in inputs:
        check_chain(chain)
        _, identity = chain[-1]
        input_ids.add(identity[0])
        if kind == "directory":
            roots.add((chain[-1][0], identity[:3]))
        elif kind == "missing":
            missing_ancestors.add(chain[-1][0])
    # Ignore mount ID for inode alias comparison across presentations.
    root_inodes = {identity[1:] for _, identity in roots}
    require(all(identity[1:3] not in root_inodes for _, identity in parent),
            "Output ancestry overlaps an input directory")

    protected = {path for path, _ in roots}
    if input_ids == {write_id}:
        protected.update(missing_ancestors)
    descendants = set()
    for mid, mount in table.items():
        point = mount[3]
        if not any(point != root and point.is_relative_to(root) for root in protected):
            continue
        require(len(presentations[point]) == 1, "Stacked mount beneath an input")
        ancestor = next((presentations[p] for p in point.parents if p in presentations), [])
        require(ancestor == [mount[0]], "Hidden or inconsistent mount beneath an input")
        descendants.add(mid)

    if input_ids == {write_id}:
        require(write[4] in {"ext4", "xfs", "tmpfs"} and not descendants,
                "Unsupported single-mount output route")
        return "A"
    require(write[4] == "tmpfs" and all(table[m][1] != write_device and
            table[m][4] in {"ext4", "xfs", "btrfs", "tmpfs"} for m in input_ids | descendants),
            "Unsupported separate tmpfs output route")
    return "B"


def output_absent(fd, name):
    try:
        os.stat(name, dir_fd=fd, follow_symlinks=False)
    except FileNotFoundError:
        return
    raise Problem("Output already exists")


class HandoffIsolation:
    def __init__(self, output, paths, stack):
        self.output, self.paths = output, paths
        require(".git" not in output.parts, "Output is inside Git metadata")
        for path in paths:
            require(not output.is_relative_to(path) and not path.is_relative_to(output),
                    "Output overlaps an explicit input")
        self.parent, self.observed = self.observe(stack)
        self.topology = mount_table()
        self.check(self.parent, self.observed, self.topology)
        probe = git(output.parent, "rev-parse", "--absolute-git-dir", allow_failure=True, cross_mounts=True)
        require(probe.returncode != 0 and b"not a git repository" in probe.stderr,
                "Output parent is inside Git or its isolation cannot be established")
        output_absent(self.parent[0], output.name)

    def observe(self, stack):
        parent = observe_path(self.output.parent, "directory", stack)
        require(parent[2], "Output parent must already exist")
        observed = {p: observe_path(p, kind, stack) for p, (kind, _) in self.paths.items()}
        return parent, observed

    def check(self, parent, observed, topology):
        seen = set()
        for path, (_, chain, exists) in observed.items():
            if exists:
                native = chain[-1][1][1:3]
                require(native not in seen, "Explicit input or fixed evidence inode alias")
                seen.add(native)
            elif self.paths[path][1]:
                raise Problem("Required isolation input is missing")
        checked_route(topology, [(chain, self.paths[p][0] if exists else "missing")
                                 for p, (_, chain, exists) in observed.items()], parent[1])
        require(os.access(".", os.W_OK | os.X_OK, dir_fd=parent[0], effective_ids=True),
                "Output parent write capability unavailable")

    def create(self, stack):
        with contextlib.ExitStack() as recheck:
            parent, observed = self.observe(recheck)
            topology = mount_table()
            require(topology == self.topology and parent[1:] == self.parent[1:] and
                    all(row[1:] == self.observed[p][1:] for p, row in observed.items()) and
                    descriptor_identity(self.parent[0]) == parent[1][-1][1] and
                    all(descriptor_identity(self.observed[p][0]) == row[1][-1][1]
                        for p, row in observed.items()), "Input ancestry or mount topology changed")
            self.check(parent, observed, topology)
            fd = self.parent[0]
            name = self.output.name
            output_absent(fd, name)
            os.mkdir(name, 0o700, dir_fd=fd)
            created = os.open(name, I3_DIR, dir_fd=fd)
            stack.callback(os.close, created)
            actual = descriptor_identity(created)
            target = os.stat(name, dir_fd=fd, follow_symlinks=False)
            require(actual[:2] == parent[1][-1][1][:2] and target.st_ino == actual[2] and
                    stat.S_IMODE(actual[3]) == 0o700, "New output directory identity or mode mismatch")
            return created

    def confirm_output(self, directory):
        with contextlib.ExitStack() as stack:
            _, chain, exists = observe_path(self.output, "directory", stack)
            require(exists and chain[:-1] == self.parent[1] and
                    chain[-1][1] == descriptor_identity(directory), "Output identity changed before seal")


def handoff_write(directory, name, data):
    fd = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=directory)
    with os.fdopen(fd, "wb") as stream:
        require(stat.S_IMODE(os.fstat(stream.fileno()).st_mode) == 0o600, "Private output mode unavailable")
        stream.write(data)


def handoff_seal(directory, report, result, confirm_output, record_commit):
    handoff_write(directory, "handoff.json", jsonbytes(report))
    handoff_write(directory, "handoff.txt", handoff_text(report).encode("utf-8"))
    payload = jsonbytes(result)
    handoff_write(directory, "result.pending", payload)
    confirm_output(directory)
    pending = os.stat("result.pending", dir_fd=directory, follow_symlinks=False)
    require(stat.S_ISREG(pending.st_mode) and stat.S_IMODE(pending.st_mode) == 0o600 and
            pending.st_size == len(payload) and pending.st_nlink == 1, "Invalid pending handoff result")
    output_absent(directory, "result.json")
    try:
        os.link("result.pending", "result.json", src_dir_fd=directory, dst_dir_fd=directory, follow_symlinks=False)
        record_commit()
    except (KeyboardInterrupt, InterruptedError) as exc:
        # The link may have succeeded before Python delivered the interrupt.
        # Only the new link to our pending inode in the held directory proves it.
        try:
            final = os.stat("result.json", dir_fd=directory, follow_symlinks=False)
        except FileNotFoundError:
            raise exc from None
        except OSError as error:
            raise Problem("Cannot establish handoff publication after interruption") from error
        require((final.st_dev, final.st_ino, final.st_mode, final.st_size, final.st_mtime_ns, final.st_nlink) ==
                (pending.st_dev, pending.st_ino, pending.st_mode, pending.st_size, pending.st_mtime_ns, 2),
                "Cannot establish handoff publication after interruption")
        record_commit()
    # The final link now seals the result. Only its redundant pending name
    # remains eligible for cleanup.
    with contextlib.suppress(OSError, KeyboardInterrupt):
        os.unlink("result.pending", dir_fd=directory)


def handoff_json(path):
    value = inventory_json(readfile(path))

    def check(item):
        if type(item) is str:
            item.encode("utf-8", "strict")
        elif type(item) is float:
            require(math.isfinite(item), "Nonfinite JSON value")
        elif type(item) is dict:
            for k, v in item.items():
                check(k)
                check(v)
        elif type(item) is list:
            for v in item:
                check(v)

    check(value)
    return value


def handoff_id(value):
    require(type(value) is str and I3_ID.fullmatch(value), "Invalid handoff ID")


def handoff_human(value):
    inventory_text(value, "Human text", trimmed=True)
    require(not any(unicodedata.category(c) in ("Zl", "Zp") for c in value), "Expected single-line human text")


def named_rows(value, fields):
    require(type(value) is list, "Expected array of records")
    for row in value:
        keys(row, fields.split())
        yield row


def inventory_digests(value):
    keys(value, TEST_INPUTS)
    for digest in value.values():
        require(digest is None or (type(digest) is str and re.fullmatch(r"[0-9a-f]{64}", digest)),
                "Invalid inventory digest")


def handoff_descriptor(path):
    r = handoff_json(path)
    keys(r, ("schema_version", "actor", "results", "references", "review", "observations",
             "pending", "next_gate", "git_state", "copy_authorized"))
    inventory_version(r["schema_version"])
    require(type(r["copy_authorized"]) is bool, "Invalid recipient copy authorization type")
    actor = r["actor"]
    keys(actor, ("id", "role", "overlap", "risk", "context"))
    handoff_id(actor["id"])
    require(actor["role"] in ("architect", "implementer", "verifier", "independent-reviewer", "owner", "investigator")
            and actor["risk"] in ("Low", "Moderate", "High"), "Invalid actor role or risk")
    for field in ("overlap", "context"):
        handoff_human(actor[field])
    handoff_human(r["next_gate"])
    require(type(r["pending"]) is list, "Pending must be an array")
    for item in r["pending"]:
        handoff_human(item)
    keys(r["git_state"], ("branch", "head", "index", "worktree", "publication_authority", "publication_result"))
    for value in r["git_state"].values():
        handoff_human(value)
    oid(r["git_state"]["head"])

    ids = set()
    for row in named_rows(r["results"], "id command directory verifier_tree from_tree inventory_inputs "
                          "legacy_patch_binding invocation transfer disclose_path"):
        handoff_id(row["id"])
        require(row["id"] not in ids, "Duplicate selection ID")
        ids.add(row["id"])
        command = row["command"]
        require(command in I3_I1 or command in I3_COMPANIONS, "Unsupported producer command")
        handoff_path(row["directory"])
        oid(row["verifier_tree"])
        if command in I3_ENDPOINTS:
            oid(row["from_tree"])
        else:
            require(row["from_tree"] is None, "Unexpected endpoint selector")
        if command == "test-inventory":
            inventory_digests(row["inventory_inputs"])
        else:
            require(row["inventory_inputs"] is None, "Unexpected inventory selector")
        legacy = row["legacy_patch_binding"]
        if legacy is not None:
            keys(legacy, ("record_ref", "source_kind", "actor", "command", "from_tree", "to_tree", "patch_blob"))
            require(command in I3_ENDPOINTS and legacy["command"] == command and
                    legacy["source_kind"] in ("production", "independent"), "Invalid legacy byte binding")
            handoff_human(legacy["actor"])
            handoff_id(legacy["record_ref"])
            for field in ("from_tree", "to_tree", "patch_blob"):
                oid(legacy[field])
        invocation = row["invocation"]
        if invocation is not None:
            keys(invocation, ("id", "reference"))
            for value in invocation.values():
                handoff_id(value)
        require(row["transfer"] in I3_TRANSFERS and type(row["disclose_path"]) is bool,
                "Invalid producer transfer or disclosure")
    ref_paths = set()
    for row in named_rows(r["references"], "id path kind required transfer disclose_path"):
        handoff_id(row["id"])
        require(row["id"] not in ids, "Duplicate selection ID")
        ids.add(row["id"])
        path = handoff_path(row["path"])
        require(path not in ref_paths, "Duplicate reference path")
        ref_paths.add(path)
        require(row["kind"] in ("file", "directory") and type(row["required"]) is bool and
                type(row["disclose_path"]) is bool and row["transfer"] in I3_TRANSFERS and
                (row["kind"] == "file" or row["transfer"] != "upload"), "Invalid reference type or transfer")

    def observation_ref(value):
        if value is not None:
            handoff_id(value)
            require(value in ids, "Unknown observation reference")

    for row in named_rows(r["observations"], "kind statement reference"):
        require(row["kind"] in ("local", "ci", "independent", "injected", "owner-native",
                               "owner-decision", "limitation", "other"), "Unknown observation kind")
        handoff_human(row["statement"])
        observation_ref(row["reference"])
    review = r["review"]
    keys(review, ("anchor", "delta", "observations"))
    for row in named_rows(review["observations"], "finding_id statement reference"):
        handoff_id(row["finding_id"])
        handoff_human(row["statement"])
        observation_ref(row["reference"])
    anchor = review["anchor"]
    delta = review["delta"]
    if anchor is None:
        require(delta is None, "A delta requires an explicit prior reviewed candidate")
    else:
        keys(anchor, ("tree", "mission", "specification", "assignment_ref", "snapshot", "record", "findings"))
        oid(anchor["tree"])
        handoff_human(anchor["mission"])
        keys(anchor["specification"], ("path", "revision"))
        relpath(anchor["specification"]["path"])
        require(type(anchor["specification"]["revision"]) is str and anchor["specification"]["revision"],
                "Invalid prior specification revision")
        for field in ("assignment_ref", "snapshot", "record"):
            handoff_id(anchor[field])
        seen = set()
        for finding in named_rows(anchor["findings"], "id severity status statement"):
            handoff_id(finding["id"])
            require(finding["id"] not in seen and finding["status"] in ("open", "closed", "deferred", "rejected"),
                    "Duplicate finding or invalid finding status")
            seen.add(finding["id"])
            for field in ("severity", "statement"):
                handoff_human(finding[field])
        keys(delta, ("result_id", "patch_ref"))
        for value in delta.values():
            handoff_id(value)
    return r


def handoff_selectors(record):
    references = {row["id"]: row for row in record["references"]}
    results = {row["id"]: row for row in record["results"]}
    anchor = record["review"]["anchor"]
    delta = record["review"]["delta"]
    roles = {}

    def reference(identity, kind, role, retain=False):
        row = references.get(identity)
        require(row is not None and row["required"] and row["kind"] == kind and
                (not retain or row["transfer"] == "retain"), "Typed selector requires a matching required reference")
        require(roles.setdefault(identity, role) == role, "Conflicting reference roles")

    if anchor is not None:
        reference(anchor["assignment_ref"], "file", "prior assignment")
        reference(anchor["snapshot"], "directory", "prior snapshot", retain=True)
        reference(anchor["record"], "file", "prior review")
        reference(delta["patch_ref"], "file", "delta patch")
        require(delta["result_id"] in results and results[delta["result_id"]]["command"] in I3_ENDPOINTS,
                "Delta requires a selected diff or replay")
    for row in results.values():
        if row["invocation"] is not None:
            reference(row["invocation"]["reference"], "file", "invocation")
        if row["legacy_patch_binding"] is not None:
            reference(row["legacy_patch_binding"]["record_ref"], "file", "legacy byte binding")
    return references, results


def handoff_inputs(repo, assignment_path, record_path, snapshot, record, references):
    paths = {}

    def add(path, kind, required=False):
        require(path not in paths, "Duplicate explicit input or fixed evidence path")
        paths[path] = (kind, required)

    add(repo, "directory", True)
    add(repo / ".git", "directory", True)
    add(assignment_path, "file")
    add(record_path, "file", True)
    source = Path(__file__).absolute()
    if not source.is_relative_to(repo):
        add(source, "file", True)

    anchor = record["review"]["anchor"]
    prior = Path(references[anchor["snapshot"]]["path"]) if anchor is not None else None
    require(prior != snapshot, "Prior and current snapshot directories must differ")
    snapshots = {snapshot} if prior is None else {snapshot, prior}
    for path in snapshots:
        add(path, "directory")
        for name in (*I3_FREEZE_FILES, "result.json"):
            add(path / name, "directory" if name == "objects.git" else "file")

    selected = set()
    for row in record["results"]:
        directory = Path(row["directory"])
        require(directory not in selected, "Duplicate producer directory")
        selected.add(directory)
        if directory in snapshots:
            require(row["command"] == "freeze" and row["transfer"] == "retain",
                    "A shared snapshot selector must retain the corresponding freeze evidence")
        else:
            add(directory, "directory")
            add(directory / "result.json", "file")
        if row["command"] in I3_COMPANIONS:
            add(directory / I3_COMPANIONS[row["command"]][0], "file")
    for row in record["references"]:
        path = Path(row["path"])
        if path in snapshots:
            require(row["kind"] == "directory" and row["required"] and row["transfer"] == "retain",
                    "A shared snapshot reference must retain the corresponding directory")
        else:
            add(path, row["kind"])
    return paths


def producer_strings(value):
    require(type(value) is list and all(type(s) is str for s in value), "Invalid producer string array")


def producer_identity(value):
    require(value["mission"] is None or type(value["mission"]) is str, "Invalid producer mission")
    if value["baseline"] is not None:
        keys(value["baseline"], ("commit", "tree"))
        for item in value["baseline"].values():
            oid(item)
    if value["candidate_tree"] is not None:
        oid(value["candidate_tree"])


def producer_common(raw, selector, row):
    common = {"schema_version", "derived", "command", "mission", "verifier", "baseline",
              "candidate_tree", "checks", "mechanical_outcome", "evidence", "limitations"}
    require(type(raw) is dict and common <= raw.keys(), "Incomplete producer common record")
    inventory_version(raw["schema_version"])
    command = selector["command"]
    outcome = raw["mechanical_outcome"]
    require(raw["derived"] is True and (type(raw["command"]) is str or raw["command"] is None) and
            outcome in ("PASS", "FAIL", "BLOCKED"), "Invalid producer header")
    row["recorded_outcome"] = outcome
    producer_identity(raw)
    ident = raw["verifier"]
    if ident is not None:
        keys(ident, ("version", "schema_version", "source_tree", "source_paths", "source_head", "git", "python"))
        inventory_version(ident["schema_version"])
        oid(ident["source_tree"])
        if ident["source_head"] is not None:
            oid(ident["source_head"])
        require(ident["source_paths"] == ["tools/verification/verify.py"] and
                all(type(ident[k]) is str for k in ("version", "git", "python")), "Invalid verifier identity")
    producer_strings(raw["evidence"])
    producer_strings(raw["limitations"])
    known = I3_COMPANIONS[command][1] if command in I3_COMPANIONS else (*I3_I1[command], "I1-REMOTE")
    states = {}
    for check in named_rows(raw["checks"], "id outcome reason evidence"):
        cid = check["id"]
        require(cid in known and cid not in states and check["outcome"] in OUTCOMES and
                type(check["reason"]) is str and check["reason"], "Invalid producer check")
        producer_strings(check["evidence"])
        states[cid] = check["outcome"]
    row["checks"] = raw["checks"]
    return states


def i1_projection(raw, selector, row, states, snapshot, tree):
    command = selector["command"]
    outcome = row["recorded_outcome"]
    endpoint = command in I3_ENDPOINTS
    require(states.get("I1-OPERATION") == outcome and all(not c["evidence"] for c in raw["checks"]),
            "Inconsistent finalized I1 checks")
    require(states.get("I1-REMOTE", "NOT RUN") == "NOT RUN", "Unexpected I1 remote outcome")
    # I1 records completed phases as PASS and reports the first error in
    # I1-OPERATION. A partial result can end before any phase, but cannot
    # record a later phase without its prerequisites.
    prerequisites_met = True
    for phase in I3_I1[command][:-1]:
        if phase in states:
            require(prerequisites_met and states[phase] == "PASS", "Inconsistent I1 phase or prerequisite")
        else:
            prerequisites_met = False
    if endpoint:
        for field in ("from_tree", "to_tree"):
            if raw.get(field) is not None:
                oid(raw[field])
        require((raw.get("from_tree") is None or raw["from_tree"] == selector["from_tree"]) and
                (raw.get("to_tree") is None or raw["to_tree"] == tree), "Recorded endpoint mismatch")
        if "patch_blob" in raw:
            row["patch_blob"] = oid(raw["patch_blob"])
            require(outcome == "PASS" and selector["legacy_patch_binding"] is None,
                    "Conflicting or unexpected applied-byte binding")
    legacy = selector["legacy_patch_binding"]
    if legacy is not None:
        require(outcome == "PASS" and legacy["from_tree"] == selector["from_tree"] and
                legacy["to_tree"] == tree, "Legacy byte binding endpoint mismatch")
    if outcome == "PASS":
        require(states == dict.fromkeys(I3_I1[command], "PASS") | {"I1-REMOTE": "NOT RUN"},
                "Invalid I1 PASS check profile")
        evidence = raw["evidence"]
        if command == "freeze":
            expected = list(I3_FREEZE_FILES)
        elif command in ("scope", "validate"):
            expected = [str(snapshot)]
        elif command == "diff":
            expected = ["candidate.patch"]
        else:
            require(len(evidence) == 1, "Replay requires one explicit patch path")
            expected = [str(handoff_path(evidence[0]))]
        require(evidence == expected, "Unexpected I1 PASS evidence references")
    if endpoint:
        require(raw.get("from_tree") == selector["from_tree"] and raw.get("to_tree") == tree,
                "Recorded endpoints unavailable")
    return "Legacy endpoint outcome has no independently identified applied bytes" if (
        endpoint and outcome == "PASS" and row["patch_blob"] is None and legacy is None) else None


I3_ISSUE_KEYS = ("check_id", "outcome", "reason", "path", "line", "column", "configuration", "target", "endpoint")
I3_DOC_COUNTS = ("markdown_paths", "scanned_paths", "added_lines_checked", "local_links", "external_links",
                 "fragment_links", "anchors", "whitespace_violations")


def projection_issues(companion, row, ids):
    issues = []
    counts = dict.fromkeys(sorted(OUTCOMES), 0)
    by_check = {cid: dict(counts) for cid in ids}
    malformed = False
    for issue in companion["issues"]:
        try:
            keys(issue, I3_ISSUE_KEYS)
            cid, outcome = issue["check_id"], issue["outcome"]
            require(cid in ids and outcome in OUTCOMES - {"PASS"} and
                    type(issue["reason"]) is str and issue["reason"], "Invalid issue classification")
            if issue["path"] is not None:
                relpath(issue["path"])
            for k in ("line", "column"):
                require(issue[k] is None or (type(issue[k]) is int and issue[k] > 0), "Invalid issue coordinate")
            for k in ("configuration", "target"):
                if issue[k] is not None:
                    inventory_text(issue[k], k, trimmed=True)
            require(issue["endpoint"] in (*TEST_ENDPOINTS, None), "Invalid issue endpoint")
        except I3_ERRORS:
            malformed = True
        else:
            issues.append(issue)
            counts[outcome] += 1
            by_check[cid][outcome] += 1
    row.update(issue_counts=counts, issue_counts_by_check=by_check,
               issue_counts_partial=malformed or companion.get("complete") is not True)
    return issues, malformed


def execution_projection(companion, issues, state):
    configs = {}
    malformed = False
    for row in companion["configurations"]:
        try:
            name = inventory_text(row["id"], "Configuration ID", trimmed=True)
            require(name not in configs, "Duplicate configuration ID")
            reason = row["listing_only_reason"]
            if reason is not None:
                inventory_text(reason, "Listing-only reason")
            configs[name] = reason
        except I3_ERRORS:
            malformed = True
    execution_issues = {}
    for item in issues:
        if item["check_id"] != EXECUTION:
            continue
        require(item["target"] is None, "Execution issues have no target")
        key = item["endpoint"], item["configuration"]
        # Identity and matrix precondition blockers describe the category.
        if key == (None, None):
            require(item["outcome"] == "BLOCKED", "Invalid execution dependency outcome")
            continue
        require(key[0] in TEST_ENDPOINTS and key[1] in configs and key not in execution_issues,
                "Unknown or repeated execution issue identity")
        execution_issues[key] = item
    seen = set()
    na_rows = 0
    for row in companion["commands"]:
        require(type(row) is dict and row.get("kind") in TEST_COMMANDS, "Invalid command kind")
        if row["kind"] != "execution":
            continue
        endpoint, config = row.get("endpoint"), row.get("configuration")
        require(endpoint in TEST_ENDPOINTS and config in configs and (endpoint, config) not in seen,
                "Unknown or repeated execution row identity")
        seen.add((endpoint, config))
        declared = configs[config]
        outcome = row.get("outcome")
        reason = inventory_text(row.get("reason"), "Execution reason")
        require(outcome in OUTCOMES, "Invalid execution row outcome")
        if declared is not None:
            require(all(row.get(k, ABSENT) is None for k in ("argv", "state", "exit_code")),
                    "Listing-only execution fields must exist and be null")
            require(outcome in ("NOT APPLICABLE", "BLOCKED"), "Invalid listing-only execution outcome")
        item = execution_issues.pop((endpoint, config), None)
        # Successful execution emits no issue. Every other readable execution
        # outcome has a direct issue for this endpoint and configuration.
        expected_issue = None if outcome == "PASS" else outcome
        require((item["outcome"] if item is not None else None) == expected_issue,
                "Execution row and corresponding issue disagree")
        if outcome == "NOT APPLICABLE":
            require(declared is not None and reason == declared, "Invalid listing-only execution reason")
            require(item["reason"] == reason, "Listing-only execution issue reason disagrees")
            na_rows += 1
        elif outcome in ("BLOCKED", "NOT RUN"):
            require(state == "BLOCKED", "Execution blocker contradicts execution check")
        elif outcome == "FAIL":
            require(state in ("FAIL", "BLOCKED"), "Execution failure contradicts execution check")
        if companion["complete"] and declared is not None:
            require(outcome == "NOT APPLICABLE", "Complete listing-only execution must be N/A")
    require(configs and not malformed, "Configuration applicability unavailable")
    require(not execution_issues, "Execution issue lacks a corresponding execution row")
    if companion["complete"] or state == "NOT APPLICABLE" or na_rows:
        require(seen == {(end, config) for end in TEST_ENDPOINTS for config in configs},
                "Incomplete endpoint execution inventory")
    if state == "NOT APPLICABLE" or companion["complete"]:
        require((state == "NOT APPLICABLE") == (na_rows == len(seen)),
                "Execution applicability contradicts category outcome")


def i2_projection(companion, raw, selector, row, states, snapshot, tree):
    command = selector["command"]
    sibling, ids = I3_COMPANIONS[command]
    docs = command == "docs"
    external = "I2-DOC-EXTERNAL"
    scan = "I2-DOC-SCAN"
    arrays = ("paths", "anchors", "links", "whitespace") if docs else (
        "configurations", "commands", "targets", "comparisons", "differences")
    count_keys = I3_DOC_COUNTS if docs else inventory_evidence()["counts"]
    require(type(companion) is dict and type(companion.get("issues")) is list, "Companion issues unavailable")
    issues, malformed = projection_issues(companion, row, ids)
    try:
        require(not malformed, "Malformed companion issues")
        if row["issue_counts"]["FAIL"]:
            require(row["recorded_outcome"] != "PASS", "Definitive issue contradicts recorded PASS")
        keys(companion, ("schema_version", "command", "mission", "baseline", "candidate_tree", "expected_tree",
                         "complete", "issues", "counts", "unicode_version" if docs else "inputs", *arrays))
        inventory_version(companion["schema_version"])
        producer_identity(companion)
        if companion["expected_tree"] is not None:
            oid(companion["expected_tree"])
        require(type(companion["complete"]) is bool and all(type(companion[k]) is list for k in arrays),
                "Invalid companion array or completeness")
        if docs:
            require(type(companion["unicode_version"]) is str, "Invalid documentation Unicode version")
        keys(companion["counts"], count_keys)
        require(all(inventory_nonnegative(n) for n in companion["counts"].values()), "Invalid companion counter")
        require(tuple(states) == ids and all(c["evidence"] == [sibling] for c in raw["checks"]),
                "Invalid ordered I2 check profile")
        established = raw["candidate_tree"] is not None
        require(raw["evidence"] == ([str(snapshot), sibling] if established else [sibling]),
                "Conflicting common companion references")
        require(companion["command"] == command and all(companion[k] == raw[k] for k in
                ("mission", "baseline", "candidate_tree")) and companion["expected_tree"] == tree,
                "Companion identity mismatch")
        for cid, outcome in states.items():
            allowed = {"PASS", "FAIL", "BLOCKED"}
            if cid == external:
                allowed = {"NOT RUN"}
            elif cid == scan:
                allowed = {"PASS", "BLOCKED", "NOT APPLICABLE"}
            elif cid == EXECUTION or (docs and cid != IDENTITY):
                allowed.add("NOT APPLICABLE")
            require(outcome in allowed, "Invalid I2 check outcome")
        if docs and states[scan] == "BLOCKED":
            require(all(states[cid] == "BLOCKED" for cid in ("I2-DOC-TARGETS", "I2-DOC-ANCHORS")),
                    "Incomplete documentation scan contradicts dependent checks")
        for item in issues:
            cid, outcome = item["check_id"], item["outcome"]
            if docs:
                require(all(item[k] is None for k in ("configuration", "target", "endpoint")),
                        "Invalid documentation issue context")
            else:
                require(all(item[k] is None for k in ("path", "line", "column")), "Invalid inventory issue context")
            if cid == external:
                require(outcome == "NOT RUN", "Invalid external availability issue")
            elif outcome in ("BLOCKED", "NOT RUN"):
                require(states[cid] == "BLOCKED", "Required issue contradicts category")
            elif outcome == "FAIL":
                require(cid != scan and states[cid] in ("FAIL", "BLOCKED"), "Definitive issue contradicts category")
            else:
                require(cid == EXECUTION and item["target"] is None, "Invalid applicability issue")
        for cid, outcome in states.items():
            if outcome == "FAIL":
                require(row["issue_counts_by_check"][cid]["FAIL"] > 0, "Check failure lacks a recorded issue")
        blocked = "BLOCKED" in states.values()
        reduced = "BLOCKED" if blocked else ("FAIL" if "FAIL" in states.values() else "PASS")
        require(companion["complete"] == (not blocked) and reduced == row["recorded_outcome"] and
                (blocked or states[IDENTITY] == "PASS"), "Contradictory I2 completeness or outcome")
        if not docs:
            inventory_digests(companion["inputs"])
            execution_projection(companion, issues, states[EXECUTION])
            missing = False
            for field, cid in TEST_INPUTS.items():
                actual = companion["inputs"][field]
                expected = selector["inventory_inputs"][field]
                if actual is None:
                    endpoint = {"baseline_inventory": "baseline", "candidate_inventory": "candidate"}.get(field)
                    require(blocked and any(i["check_id"] == cid and i["outcome"] == "BLOCKED" and
                            i["reason"] == "Required input unreadable or unsafe" and i["endpoint"] == endpoint and
                            all(i[k] is None for k in ("configuration", "target", "path", "line", "column"))
                            for i in issues), "Missing digest lacks its required unreadable-input issue")
                    missing = True
                else:
                    require(actual == expected, "Inventory input digest expectation mismatch")
            require(not missing, "Inventory input digest unavailable")
    except I3_ERRORS:
        row["issue_counts_partial"] = True
        raise


def project_producer(selector, snapshot, current, endpoints, references):
    row = dict(selector, binding="unbound", recorded_outcome=None, checks=None, issue_counts=None,
               issue_counts_by_check=None, issue_counts_partial=None, companion=None, patch_blob=None,
               reason="Producer projection unavailable")
    directory = Path(selector["directory"])
    command = selector["command"]
    raw = None
    diagnostic = []
    states = {}
    try:
        raw = handoff_json(directory / "result.json")
        states = producer_common(raw, selector, row)
    except I3_ERRORS as exc:
        diagnostic.append(documentation_error(exc))
    try:
        if command in I3_COMPANIONS:
            companion = directory / I3_COMPANIONS[command][0]
            payload = handoff_json(companion)
            row["companion"] = str(companion)
            i2_projection(payload, raw, selector, row, states, snapshot, current["expected_tree"])
        elif not diagnostic:
            limitation = i1_projection(raw, selector, row, states, snapshot, current["expected_tree"])
            if limitation is not None:
                row["reason"] = limitation
    except I3_ERRORS as exc:
        diagnostic.append(documentation_error(exc))
    if not diagnostic:
        try:
            require(raw["command"] == command and current["mission"] is not None and
                    raw["mission"] == current["mission"] and current["baseline"] is not None and
                    raw["baseline"] == current["baseline"] and current["candidate_tree"] is not None and
                    raw["candidate_tree"] == current["candidate_tree"] and raw["verifier"] is not None and
                    raw["verifier"]["source_tree"] == selector["verifier_tree"], "Unestablished or mismatched producer identity")
            if command in I3_ENDPOINTS:
                require(selector["from_tree"] in endpoints, "Endpoint is neither pinned base nor validated prior candidate")
            for selection, field in (("invocation", "reference"), ("legacy_patch_binding", "record_ref")):
                linkage = selector[selection]
                require(linkage is None or references[linkage[field]]["availability"] == "located",
                        "Required producer provenance reference is unavailable")
            row["binding"] = "bound"
            if row["reason"] == "Producer projection unavailable":
                row["reason"] = "Common identity and bounded projection agree"
        except I3_ERRORS as exc:
            diagnostic.append(documentation_error(exc))
    if diagnostic:
        row["reason"] = " | ".join(filter(None, diagnostic)) or "Producer projection unavailable"
    return row, raw


I3_LIMITATIONS = [
    "Producer outcomes are recorded claims. Assembly does not establish execution truth or recheck their work.",
    "Generic references are located by type and identity. Typed inputs use only the stated checks.",
    "Companion checks cover a bounded projection. Detailed companion payloads remain with the producer.",
    "Offline identity does not establish live worktree, index, staged, remote, CI or published state.",
    "The assignment governs applicable checks and completeness. Human roles, review and decisions remain attributed.",
    "Derived assembly grants no authority, independent review, acceptance or publication.",
]


def handoff_prior(anchor, current, references, hasher, actual_base):
    require(current["candidate_tree"] is not None, "Current candidate identity unavailable")
    for field in ("assignment_ref", "snapshot", "record"):
        require(references[anchor[field]]["availability"] == "located", "Required prior evidence unavailable")
    a = assignment(references[anchor["assignment_ref"]]["path"], read_json=handoff_json)
    require(a["mission"] == anchor["mission"] and a["specification"] == anchor["specification"],
            "Prior assignment mission or specification mismatch")
    require(a["repository"] == current["repository"], "Prior assignment repository or pinned commit mismatch")
    tree = anchor["tree"]
    require(tree != current["candidate_tree"], "Prior and current candidates must differ")
    path = Path(references[anchor["snapshot"]]["path"])
    saved, retained_a, base, _ = retained(path, tree, hasher, read_json=handoff_json)
    require(saved["candidate_tree"] == tree and retained_a == a and saved["baseline"] == current["baseline"] and
            base == actual_base, "Prior snapshot candidate, baseline or retained assignment mismatch")
    return tree


def handoff_delta(selector, row, raw, reference, prior):
    binding = dict(selector, expected_blob=None, observed_blob=None, source=None,
                   outcome="BLOCKED", reason="Correction linkage unavailable")
    if row["patch_blob"] is not None:
        binding.update(expected_blob=row["patch_blob"], source="producer")
    elif row["legacy_patch_binding"] is not None:
        binding.update(expected_blob=row["legacy_patch_binding"]["patch_blob"], source="legacy")
    try:
        require(prior is not None and row["binding"] == "bound" and row["recorded_outcome"] == "PASS" and
                row["from_tree"] == prior, "Required correction endpoint result is unavailable or unbound")
        patch = reference["path"]
        if row["command"] == "diff":
            require(patch == str(Path(row["directory"]) / "candidate.patch"), "Delta does not select the diff patch")
        else:
            require(raw["evidence"] == [patch], "Delta does not select the recorded replay input")
        require(reference["availability"] == "located", "Required delta bytes unavailable")
        binding["observed_blob"] = object_id("blob", readfile(patch))
        require(binding["expected_blob"] is not None, "Independent applied-byte identity unavailable")
        require(binding["expected_blob"] == binding["observed_blob"], "Delta patch differs from applied bytes")
    except I3_ERRORS as exc:
        binding["reason"] = documentation_error(exc)
    else:
        binding.update(outcome="PASS", reason="Authorized patch matches recorded applied bytes and endpoints")
    return binding


def handoff_invocations(records):
    groups = {}
    for row, raw in records:
        invocation = row["invocation"]
        if invocation is not None:
            groups.setdefault(invocation["id"], []).append((row, raw))
    for group in groups.values():
        def signature(row, raw):
            raw = raw if type(raw) is dict else {}
            return ([row[k] for k in ("command", "verifier_tree", "from_tree", "inventory_inputs",
                                      "recorded_outcome")],
                    [raw.get(k) for k in ("command", "mission", "baseline", "candidate_tree",
                                          "from_tree", "to_tree", "patch_blob")])

        signature0 = signature(*group[0])
        if any(signature(*item) != signature0 for item in group[1:]):
            for row, _ in group:
                row.update(binding="unbound", reason="Conflicting records for the same attributed invocation")


def handoff_text(h):
    if h["copy_authorized"] is not True:
        return "Transferable handoff unavailable.\n"

    actor = h["actor"]
    spec = h["specification"]
    baseline = h["baseline"]
    source = h["verifier"]
    unknown = "unavailable"
    lines = [
        "Derived local handoff (non-executable)",
        f"Mission {h['mission'] or unknown}",
        f"Specification {spec['path']} at {ascii(spec['revision'])}" if spec else "Specification unavailable",
        f"Reported actor {actor['id']} ({actor['role']}, {actor['risk']})",
        f"Reported overlap — {actor['overlap']}",
        f"Reported context — {actor['context']}",
        f"Baseline commit {baseline['commit'] if baseline else unknown}",
        f"Baseline tree {baseline['tree'] if baseline else unknown}",
        f"Expected candidate tree {h['expected_tree'] or unknown}",
        f"Verified candidate tree {h['candidate_tree'] or unknown}",
        f"Assembler verifier tree {source['source_tree'] if source else unknown}",
        "Local result — result.json",
    ]
    if source:
        lines.append(f"Assembler source HEAD {source['source_head'] or unknown}")
    paths = h["changed_paths"]
    if paths is None:
        lines.append("Changed paths unavailable")
    else:
        lines.append("Changed paths" if paths else "No changed paths")
        lines.extend(f"- {c['classification']} {c['path']}" for c in paths)
    lines.append(f"Assembly {h['mechanical_outcome']}")
    lines.extend(f"- {check['id']} {check['outcome']}" for check in h["checks"])
    if not h["results"]:
        lines.append("No producer results selected")
    for row in h["results"]:
        identity, command = row["id"], row["command"]
        lines.append(f"- Recorded {identity} ({command}) {row['recorded_outcome'] or unknown}; {row['binding']}")
        lines.append(f"  Expected producer verifier tree {row['verifier_tree']}")
        if row["from_tree"] is not None:
            lines.append(f"  Selected source tree {row['from_tree']}")
        if row["invocation"] is not None:
            inv = row["invocation"]
            lines.append(f"  Attributed invocation {inv['id']} via {inv['reference']}")
        if row["binding"] == "unbound":
            lines.append("  Required producer projection unavailable or inconsistent")
        elif command in I3_ENDPOINTS and row["recorded_outcome"] == "PASS" and (
                row["patch_blob"] is None and row["legacy_patch_binding"] is None):
            lines.append("  Legacy result has no independently identified applied bytes")
        for check in row["checks"] or []:
            if check["outcome"] != "PASS":
                lines.append(f"  {check['id']} {check['outcome']}")
        for cid, counts in (row["issue_counts_by_check"] or {}).items():
            visible = ", ".join(f"{k} {n}" for k, n in counts.items() if n)
            if visible:
                partial = " (partial)" if row["issue_counts_partial"] else ""
                lines.append(f"  {cid} recorded issues{partial} — {visible}")

    anchor = h["review"]["anchor"]
    if anchor is None:
        lines.append("No prior review anchor selected")
    else:
        lines.append(f"Reported prior review {anchor['record']} — {anchor['mission']}, tree {anchor['tree']}")
        prior_spec = anchor["specification"]
        lines.append(f"Prior specification {prior_spec['path']} at {ascii(prior_spec['revision'])}")
        if not anchor["findings"]:
            lines.append("No prior findings declared")
        for f in anchor["findings"]:
            lines.append(f"- Reported {f['id']} ({f['severity']}, {f['status']}) — {f['statement']}")
        d = h["delta_binding"]
        lines.append(f"Correction {d['outcome']} — {d['result_id']} and {d['patch_ref']}")
        lines.append(f"Applied-byte identity ({d['source'] or unknown}) {d['expected_blob'] or unknown}")
        lines.append(f"Located patch byte identity {d['observed_blob'] or unknown}")
    for obs in h["review"]["observations"]:
        lines.append(f"- {actor['id']} on {obs['finding_id']} [{obs['reference'] or 'unlinked'}] — {obs['statement']}")
    for obs in h["observations"]:
        lines.append(f"- {actor['id']} reports {obs['kind']} [{obs['reference'] or 'unlinked'}] — {obs['statement']}")
    if not h["pending"]:
        lines.append("No pending items declared; verify against assignment")
    lines.extend(f"- {actor['id']} reports pending — {item}" for item in h["pending"])
    lines.extend(h["limitations"])
    for field, value in h["git_state"].items():
        lines.append(f"{actor['id']} reports {field.replace('_', ' ')} — {value}")
    lines.append(f"{actor['id']} reports next gate — {h['next_gate']}")

    lines.extend(("Use direct authorized access first.", "COPY — this generated text."))
    actions = {action: [] for action in I3_TRANSFERS}
    for row in h["results"]:
        artifact = "result and fixed companion" if row["command"] in I3_COMPANIONS else "result"
        action = f"{row['id']} ({artifact})"
        if row["disclose_path"]:
            action += " " + row["directory"]
        if row["recorded_outcome"] is None or (row["command"] in I3_COMPANIONS and row["companion"] is None):
            action += " — unavailable"
        actions[row["transfer"]].append(action)
    for row in h["references"]:
        action = f"{row['id']} ({row['kind']} reference)"
        if row["disclose_path"]:
            action += " " + row["path"]
        actions[row["transfer"]].append(action + " — " + row["availability"])
    lines.append("UPLOAD — " + ("; ".join(actions["upload"]) if actions["upload"] else "none required"))
    retained_items = ["current snapshot", "reconstruction material", "input descriptor"]
    if anchor is not None:
        retained_items.append("prior snapshot")
    lines.append("RETAIN LOCALLY — " + "; ".join(retained_items + actions["retain"]))
    lines.append("AVAILABLE ON REQUEST — " + ("; ".join(actions["on-request"]) or "no additional selection"))
    return "\n".join(lines) + "\n"


def finalize_handoff(h, isolation, stack, record_commit):
    states = {c["outcome"] for c in h["checks"]}
    outcome = "BLOCKED" if states & {"BLOCKED", "NOT RUN"} else ("FAIL" if "FAIL" in states else "PASS")
    h.update(mechanical_outcome=outcome, complete=outcome != "BLOCKED")
    result = {k: h[k] for k in ("schema_version", "command", "mission", "derived", "verifier", "baseline",
                               "candidate_tree", "checks", "mechanical_outcome", "limitations")}
    result["evidence"] = ["handoff.json", "handoff.txt"]
    pointer = json.dumps(dict(result=h["local_result"], mechanical_outcome=outcome), ensure_ascii=True)
    receipt = (pointer, {"PASS": 0, "FAIL": 1, "BLOCKED": 2}[outcome])
    handoff_seal(isolation.create(stack), h, result, isolation.confirm_output, lambda: record_commit(receipt))


def handoff_notify(message):
    with contextlib.suppress(OSError, KeyboardInterrupt):
        stream = sys.stdout
        if stream is None or getattr(stream, "closed", False):
            return
        # A failed notification must not change the exit status at Python's
        # final buffer flush. Keep standard stdout notifications unbuffered.
        if stream is sys.__stdout__:
            payload = (message + "\n").encode("ascii")
            fd = stream.fileno()
            while payload:
                count = os.write(fd, payload)
                if not count:
                    break
                payload = payload[count:]
        else:
            print(message, file=stream)


def execute_handoff(args, *, cli=False):
    receipt = None

    def record_commit(committed):
        nonlocal receipt
        receipt = committed
        if guard_cli_interrupt:
            # Keep the committed exit protected during interpreter shutdown.
            signal.signal(signal.SIGINT, signal.SIG_IGN)

    def interrupt(signum, frame):
        if receipt is None:
            signal.default_int_handler(signum, frame)

    def refusal(reason):
        diagnostic = dict(command="handoff", mechanical_outcome="BLOCKED", reason=reason)
        handoff_notify(json.dumps(diagnostic, ensure_ascii=True))
        return 2

    try:
        guard_cli_interrupt = cli and signal.getsignal(signal.SIGINT) is signal.default_int_handler
        if guard_cli_interrupt:
            # The default interrupt drives reconciliation before receipt.
            # The receipt protects the transition to SIG_IGN.
            signal.signal(signal.SIGINT, interrupt)
        with contextlib.ExitStack() as stack:
            assemble_handoff(args, stack, record_commit)
    except (KeyboardInterrupt, OSError) as exc:
        if receipt is None:
            return refusal("Handoff interrupted" if isinstance(exc, KeyboardInterrupt) else documentation_error(exc))
        # Descriptor teardown runs after assembly and cannot revoke the receipt.
    except I3_ERRORS as exc:
        if receipt is not None:
            raise
        return refusal(documentation_error(exc))

    pointer, code = receipt
    handoff_notify(pointer)
    return code


def assemble_handoff(args, stack, record_commit):
    checks = {cid: dict(id=cid, outcome="BLOCKED", reason="Required dependency unavailable", evidence=[])
              for cid in I3_IDS}

    def check(cid, state, reason):
        checks["I3-" + cid].update(outcome=state, reason=reason)

    i2_requirements()
    repo, ap, snap, rp, output = (handoff_path(str(absolute(getattr(args, key))))
                                  for key in ("repo", "assignment", "snapshot", "record", "out"))
    descriptor = handoff_descriptor(rp)
    references, _ = handoff_selectors(descriptor)
    paths = handoff_inputs(repo, ap, rp, snap, descriptor, references)
    isolation = HandoffIsolation(output, paths, stack)
    h = dict(schema_version=1, command="handoff", derived=True, mission=None, specification=None,
             repository=None, baseline=None, candidate_tree=None, expected_tree=None, changed_paths=None,
             verifier=None, local_result=str(output / "result.json"), delta_binding=None,
             checks=list(checks.values()), limitations=I3_LIMITATIONS, **{
                 k: None for k in descriptor if k != "schema_version"
             })
    if descriptor["copy_authorized"] is not True:
        check("RECORD", "BLOCKED", "Explicit recipient copy authorization required")
        return finalize_handoff(h, isolation, stack, record_commit)
    h.update({k: v for k, v in descriptor.items() if k not in ("schema_version", "results", "references")})
    hasher = ReadOnlyGitHashes()
    a, actual_base = None, None
    try:
        h["expected_tree"] = oid(args.tree)
        a = assignment(ap, read_json=handoff_json)
        # Text carried into the transferable result must be single-line;
        # the I1 assignment retains its own schema and parser.
        handoff_human(a["mission"])
        h.update(mission=a["mission"], specification=a["specification"], repository=a["repository"])
        h["verifier"] = verifier(hasher)
        commit = a["repository"]["base_commit"]
        base_tree = repo_check(repo, a, live=False)
        actual_base = base_entries(repo, commit, hasher)
        require(hasher.tree(actual_base) == base_tree, "Pinned baseline reconstruction mismatch", "FAIL")
        h["baseline"] = dict(commit=commit, tree=base_tree)
        saved, retained_a, base, candidate = retained(
            snap, args.tree, hasher, check_scope=False, read_json=handoff_json)
        require(retained_a == a and saved["baseline"] == h["baseline"] and saved["candidate_tree"] == args.tree
                and base == actual_base, "Current snapshot candidate, assignment or baseline mismatch", "FAIL")
        h.update(candidate_tree=args.tree, changed_paths=changes(a, base, candidate))
        scope_ok(a, h["changed_paths"])
    except I3_ERRORS as exc:
        check("IDENTITY", exc.outcome if isinstance(exc, Problem) else "BLOCKED", documentation_error(exc))
    else:
        check("IDENTITY", "PASS", "Pinned baseline, candidate, verifier and authorized scope verified offline")

    state = descriptor["git_state"]
    if a is not None and (state["branch"], state["head"]) == (
            a["repository"]["branch"], a["repository"]["base_commit"]):
        check("RECORD", "PASS", "Descriptor, typed selectors and reported pinned branch and HEAD agree")
    else:
        check("RECORD", "BLOCKED", "Reported branch or HEAD cannot be bound to the pinned assignment")

    for identity, row in references.items():
        located = isolation.observed[Path(row["path"])][2]
        references[identity] = dict(row, availability="located" if located else "unavailable",
                                    reason="Safe location and type established" if located else "Input missing")
    h["references"] = list(references.values())
    missing = [r["id"] for r in h["references"] if r["availability"] != "located" and
               (r["required"] or r["transfer"] == "upload")]
    check("REFERENCES", "BLOCKED" if missing else "PASS",
          "Required references unavailable: " + ", ".join(missing) if missing else
          "Required references located; optional availability recorded")

    anchor, delta = descriptor["review"]["anchor"], descriptor["review"]["delta"]
    prior = None
    if anchor is None:
        check("ANCHOR", "NOT APPLICABLE", "Explicit initial handoff without prior anchor")
    else:
        try:
            prior = handoff_prior(anchor, h, references, hasher, actual_base)
        except I3_ERRORS as exc:
            check("ANCHOR", "BLOCKED", documentation_error(exc))
    endpoints = {prior}
    if h["baseline"] is not None:
        endpoints.add(h["baseline"]["tree"])
    records = [project_producer(row, snap, h, endpoints, references) for row in descriptor["results"]]
    handoff_invocations(records)
    h["results"] = [row for row, _ in records]
    outcomes = {row["recorded_outcome"] if row["binding"] == "bound" else "BLOCKED" for row, _ in records}
    if not records:
        check("PRODUCERS", "NOT APPLICABLE", "Explicit empty producer selection")
    elif "BLOCKED" in outcomes:
        check("PRODUCERS", "BLOCKED", "Required selected producer evidence unavailable, blocked or unbound")
    elif "FAIL" in outcomes:
        check("PRODUCERS", "FAIL", "Bound selected producer recorded FAIL")
    else:
        check("PRODUCERS", "PASS", "All selected producer projections bound with recorded PASS")
    if delta is not None:
        row, raw = next((row, raw) for row, raw in records if row["id"] == delta["result_id"])
        h["delta_binding"] = handoff_delta(delta, row, raw, references[delta["patch_ref"]], prior)
        if prior is not None:
            check("ANCHOR", h["delta_binding"]["outcome"], h["delta_binding"]["reason"])
    return finalize_handoff(h, isolation, stack, record_commit)


def parser():
    p = argparse.ArgumentParser(description=__doc__)
    subs = p.add_subparsers(dest="command", required=True)
    for command in ("status", "freeze", "scope", "validate", "diff", "replay", "docs", "test-inventory", "handoff"):
        q = subs.add_parser(command)
        q.add_argument("--out", required=True)
        if command in ("status", "freeze", "scope", "validate", "docs", "test-inventory", "handoff"):
            q.add_argument("--repo", required=True)
            q.add_argument("--assignment", required=True)
        if command == "status":
            q.add_argument("--remote", action="store_true")
        if command == "freeze":
            q.add_argument("--label", required=True)
        if command in ("scope", "validate", "docs", "test-inventory", "handoff"):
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
        if command == "handoff":
            q.add_argument("--record", required=True)
        if command == "test-inventory":
            q.add_argument("--matrix", required=True)
            q.add_argument("--baseline-inventory", required=True)
            q.add_argument("--candidate-inventory", required=True)
    return p


def execute(args, *, cli=False):
    if args.command == "handoff":
        return execute_handoff(args, cli=cli)
    if args.command == "docs":
        return execute_docs(args)
    if args.command == "test-inventory":
        return execute_test_inventory(args)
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
            result["patch_blob"] = object_id("blob", patch)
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
    return execute(parser().parse_args(), cli=True)


if __name__ == "__main__":
    sys.exit(main())
