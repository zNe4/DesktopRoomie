#!/usr/bin/env python3
"""DR-W02 I1/I2-A: raw candidate and documentation verification. No acceptance authority."""
import argparse
import difflib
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
            require(sys.version_info >= (3, 11) and sys.platform == "linux", "Requires Python 3.11+ on Linux")
            version = subprocess.run(["git", "--version"], capture_output=True, check=True).stdout.decode()
            match = re.search(r"git version (\d+)\.(\d+)", version)
            require(match and tuple(map(int, match.groups())) >= (2, 43), "Requires Git 2.43+")
            a = assignment(args.assignment)
            e["mission"] = result["mission"] = a["mission"]
            base_tree = repo_check(repo, a, live=False)
            scratch_dir = Path(tempfile.mkdtemp(prefix="scratch-", dir=out))
            store = Store(scratch_dir / "objects.git", create=True)
            result["verifier"] = verifier(store)
            s, saved, base, candidate = retained(snap, args.tree, store)
            require(saved == a and s["baseline"] == {"commit": a["repository"]["base_commit"], "tree": base_tree},
                    "Snapshot assignment/base mismatch", "FAIL")
            require(args.tree == s["candidate_tree"], "docs requires candidate identity", "FAIL")
            actual_base = base_entries(repo, a["repository"]["base_commit"], store)
            require(actual_base == base, "Baseline contents mismatch", "FAIL")
            scope_ok(a, changes(a, base, candidate))
            e["baseline"] = result["baseline"] = s["baseline"]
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


def parser():
    p = argparse.ArgumentParser(description=__doc__)
    subs = p.add_subparsers(dest="command", required=True)
    for command in ("status", "freeze", "scope", "validate", "diff", "replay", "docs"):
        q = subs.add_parser(command)
        q.add_argument("--out", required=True)
        if command in ("status", "freeze", "scope", "validate", "docs"):
            q.add_argument("--repo", required=True)
            q.add_argument("--assignment", required=True)
        if command == "status":
            q.add_argument("--remote", action="store_true")
        if command == "freeze":
            q.add_argument("--label", required=True)
        if command in ("scope", "validate", "docs"):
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
    if args.command == "docs":
        return execute_docs(args)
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
