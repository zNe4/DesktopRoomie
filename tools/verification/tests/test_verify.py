"""Synthetic I1 contract tests. Independent Git index/tree and filesystem oracles."""
import contextlib
from copy import deepcopy
import hashlib
import importlib.util
import io
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[1] / "verify.py"
spec = importlib.util.spec_from_file_location("verify", SCRIPT)
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)


class Contract(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory(prefix="dr-w02-fixture-")
        self.root = Path(self.tmp.name)
        self.repo = self.root / "repo"
        self.repo.mkdir()
        self.git("init", "-b", "mission")
        self.git("config", "user.name", "Synthetic Fixture")
        self.git("config", "user.email", "fixture@example.invalid")
        self.git("remote", "add", "origin", "https://example.invalid/fixture.git")
        (self.repo / "spec.md").write_text("# Synthetic authority\n")
        (self.repo / "one").write_bytes(b"one\n")
        (self.repo / "gone").write_bytes(b"delete me\n")
        (self.repo / ".gitignore").write_text("ignored\n")
        self.git("add", ".")
        self.git("commit", "-qm", "synthetic base")
        self.base = self.git("rev-parse", "HEAD").strip().decode()
        self.base_tree = self.git("rev-parse", "HEAD^{tree}").strip().decode()
        self.a = {"schema_version": 1, "mission": "SYNTHETIC-I1", "specification":
                  {"path": "spec.md", "revision": "synthetic-approved"}, "repository":
                  {"branch": "mission", "base_commit": self.base,
                   "origin_url": "https://example.invalid/fixture.git"},
                  "allowed_changes": ["one", "gone", "new", "binary", "link", "résumé space", "dir/child", ".gitattributes"],
                  "required_changes": [], "remote_required": False}
        self.ap = self.root / "assignment.json"
        self.save_assignment()
        self.serial = 0

    def tearDown(self):
        self.tmp.cleanup()

    def git(self, *args, data=None, env=None):
        e = os.environ.copy()
        e.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null", LC_ALL="C")
        if env:
            e.update(env)
        p = subprocess.run(["git", "-C", str(self.repo), *args], input=data,
                           capture_output=True, env=e)
        self.assertEqual(p.returncode, 0, p.stderr)
        return p.stdout

    def save_assignment(self):
        self.ap.write_text(json.dumps(self.a))

    def output(self):
        self.serial += 1
        return self.root / ("out-" + str(self.serial))

    def run_cli(self, command, *extra, expected=0, out=None, fresh=False):
        out = out or self.output()
        args = [command, "--out", str(out)]
        if command in ("status", "freeze", "scope", "validate"):
            args += ["--repo", str(self.repo), "--assignment", str(self.ap)]
        args += list(map(str, extra))
        if fresh:
            proc = subprocess.run([sys.executable, "-B", str(SCRIPT), *args], capture_output=True)
            code = proc.returncode
            stdout = proc.stdout.decode()
        else:
            stdout_stream = io.StringIO()
            with contextlib.redirect_stdout(stdout_stream), contextlib.redirect_stderr(io.StringIO()):
                code = v.execute(v.parser().parse_args(args))
            stdout = stdout_stream.getvalue()
        self.assertEqual(code, expected, stdout)
        pointer = json.loads(stdout)
        result = json.loads((out / "result.json").read_text()) if "result" in pointer else pointer
        self.assertEqual(result["mechanical_outcome"], {0: "PASS", 1: "FAIL", 2: "BLOCKED"}[expected])
        return out, result

    def freeze(self, label="candidate"):
        out, result = self.run_cli("freeze", "--label", label)
        return out, result["candidate_tree"]

    def oracle_tree(self):
        # Independent Git temporary-index oracle; never stages fixture live index.
        index = self.root / ("oracle-" + str(self.serial))
        env = {"GIT_INDEX_FILE": str(index)}
        self.git("read-tree", self.base_tree, env=env)
        tracked = self.git("ls-tree", "-rz", "--name-only", self.base).split(b"\0")
        others = self.git("ls-files", "--others", "--exclude-standard", "-z").split(b"\0")
        paths = sorted(set(filter(None, tracked + others)))
        for raw in paths:
            p = self.repo / os.fsdecode(raw)
            if p.is_symlink():
                mode, content = "120000", os.fsencode(os.readlink(p))
            elif p.exists():
                mode = "100755" if p.stat().st_mode & stat.S_IXUSR else "100644"
                content = p.read_bytes()
            else:
                self.git("update-index", "--force-remove", "--", str(p.relative_to(self.repo)), env=env)
                continue
            blob = self.git("hash-object", "-w", "--stdin", "--no-filters", data=content).strip().decode()
            self.git("update-index", "--add", "--cacheinfo", mode, blob, os.fsdecode(raw), env=env)
        return self.git("write-tree", env=env).strip().decode()

    def filesystem(self):
        # Includes live index bytes, refs, config, loose objects and ignored contents.
        result = {}
        for directory, dirs, files in os.walk(self.repo, followlinks=False):
            for name in dirs + files:
                p = Path(directory) / name
                s = p.lstat()
                rel = str(p.relative_to(self.repo))
                if p.is_symlink():
                    result[rel] = (s.st_mode, os.readlink(p))
                elif p.is_file():
                    result[rel] = (s.st_mode, p.read_bytes())
                else:
                    result[rel] = (s.st_mode, None)
        return result

    def test_T01_clean_inventory_and_nonmutation(self):
        before = self.filesystem()
        _, r = self.run_cli("status")
        self.assertEqual(r["candidate_tree"], self.base_tree)
        self.assertEqual([e["path"] for e in r["inventory"]], sorted(e["path"] for e in r["inventory"]))
        self.assertEqual(before, self.filesystem())

    def representative(self):
        (self.repo / "one").write_bytes(b"changed\n")
        (self.repo / "one").chmod(0o755)
        (self.repo / "gone").rename(self.repo / "new")
        (self.repo / "binary").write_bytes(bytes(range(256)))
        (self.repo / "link").symlink_to("/unreadable/outside")
        (self.repo / "résumé space").write_text("unicode\n")

    def test_T02_modes_raw_tree_and_cumulative_patch(self):
        self.representative()
        expected = self.oracle_tree()
        before = self.filesystem()
        snap, tree = self.freeze()
        self.assertEqual(tree, expected)
        self.assertEqual(before, self.filesystem())
        self.run_cli("validate", "--snapshot", snap, "--tree", tree, "--live")
        self.run_cli("scope", "--snapshot", snap, "--tree", tree)
        diff, _ = self.run_cli("diff", "--from", snap, "--from-tree", self.base_tree,
                               "--to", snap, "--to-tree", tree)
        self.run_cli("replay", "--from", snap, "--from-tree", self.base_tree,
                     "--to", snap, "--to-tree", tree, "--patch", diff / "candidate.patch")
        # Direct independent application with Git, not the toolkit's replay.
        index = self.root / "independent.index"
        env = {"GIT_INDEX_FILE": str(index)}
        self.git("read-tree", self.base_tree, env=env)
        self.git("apply", "--cached", "--binary", str(diff / "candidate.patch"), env=env)
        self.assertEqual(self.git("write-tree", env=env).strip().decode(), expected)

    def test_T03_ignored_and_tracked_ignored(self):
        (self.repo / "ignored").write_bytes(b"private untouched")
        _, r = self.run_cli("status")
        self.assertNotIn("ignored", [e["path"] for e in r["inventory"]])
        self.a["allowed_changes"].append("ignored")
        self.a["required_changes"] = ["ignored"]
        self.save_assignment()
        self.run_cli("freeze", "--label", "missing", expected=1)
        self.git("add", "-f", "ignored")
        self.git("commit", "-qm", "tracked ignored fixture")
        self.a["repository"]["base_commit"] = self.git("rev-parse", "HEAD").strip().decode()
        self.a["required_changes"] = []
        self.save_assignment()
        (self.repo / "ignored").write_text("tracked ignored change")
        _, r = self.run_cli("status")
        self.assertIn("ignored", [e["path"] for e in r["changes"]])

    def test_T03_unauthorized_untracked_never_read(self):
        (self.repo / "secret").write_text("do not read")
        original = v.readleaf
        calls = []
        def spy(root, name, **kw):
            calls.append(name)
            return original(root, name, **kw)
        with patch.object(v, "readleaf", side_effect=spy):
            self.run_cli("freeze", "--label", "blocked", expected=2)
        self.assertNotIn("secret", calls)

    def test_T04_branch_head_origin(self):
        for key, bad in (("branch", "other"), ("base_commit", "0" * 40), ("origin_url", "https://example.invalid/wrong")):
            with self.subTest(key=key):
                old = self.a["repository"][key]
                self.a["repository"][key] = bad
                self.save_assignment()
                self.run_cli("status", expected=2 if key == "base_commit" else 1)
                self.a["repository"][key] = old
        self.save_assignment()
        self.git("symbolic-ref", "HEAD", "refs/heads/other")
        self.git("update-ref", "refs/heads/other", self.base)
        self.run_cli("status", expected=1)

    def test_T04_staged_and_flags(self):
        (self.repo / "one").write_text("staged")
        self.git("add", "one")
        self.run_cli("status", expected=2)
        self.git("reset", "-q", "HEAD", "one")
        for flag, clear in (("--assume-unchanged", "--no-assume-unchanged"), ("--skip-worktree", "--no-skip-worktree")):
            self.git("update-index", flag, "one")
            self.run_cli("freeze", "--label", "flags", expected=2)
            self.git("update-index", clear, "one")

    def test_T04_unmerged_index(self):
        blob = self.git("rev-parse", "HEAD:one").strip().decode()
        self.git("update-index", "--index-info", data=("0 " + "0" * 40 + "\tone\n" +
                 f"100644 {blob} 1\tone\n100644 {blob} 2\tone\n").encode())
        self.run_cli("status", expected=2)

    def test_T04_sparse_and_nested(self):
        self.git("config", "core.sparseCheckout", "true")
        self.run_cli("status", expected=2)
        self.git("config", "core.sparseCheckout", "false")
        nested = self.repo / "new"
        nested.mkdir()
        subprocess.run(["git", "init", str(nested)], capture_output=True, check=True)
        (nested / "x").write_text("nested")
        self.run_cli("freeze", "--label", "nested", expected=2)

    def test_T04_gitlink_and_sha256(self):
        self.git("update-index", "--add", "--cacheinfo", "160000", self.base, "new")
        self.run_cli("status", expected=2)
        other = self.root / "sha256"
        subprocess.run(["git", "init", "--object-format=sha256", str(other)], capture_output=True, check=True)
        with self.assertRaises(v.Problem):
            v.repo_check(other, self.a)

    def test_T04_unsupported_paths_and_special(self):
        for name in ("bad\nname", "bad\\name"):
            p = self.repo / name
            p.write_text("bad")
            self.run_cli("status", expected=2)
            p.unlink()
        os.mkfifo(self.repo / "new")
        self.run_cli("freeze", "--label", "fifo", expected=2)

    def test_T05_protected_edits_deletes_and_modes(self):
        self.a["allowed_changes"] = []
        self.save_assignment()
        p = self.repo / "one"
        for case in ("edit", "mode", "delete"):
            with self.subTest(case=case):
                p.write_text("one\n")
                p.chmod(0o644)
                if case == "edit":
                    p.write_text("forbidden")
                elif case == "mode":
                    p.chmod(0o755)
                else:
                    p.unlink()
                _, r = self.run_cli("freeze", "--label", "protected", expected=1)
                self.assertFalse(r["changes"][0]["authorized"])

    def test_T06_filters_hooks_and_external_programs_not_executed(self):
        marker = self.root / "executed"
        hook = self.root / "forbidden.sh"
        hook.write_text("#!/bin/sh\ntouch '" + str(marker) + "'\nexit 1\n")
        hook.chmod(0o755)
        for key in ("filter.evil.clean", "filter.evil.smudge", "diff.external", "core.fsmonitor"):
            self.git("config", key, str(hook))
        self.git("config", "core.hooksPath", str(self.root))
        (self.repo / ".gitattributes").write_text("one filter=evil diff=evil text eol=lf\n")
        (self.repo / "one").write_bytes(b"raw\r\n")
        expected_blob = self.git("hash-object", "--stdin", "--no-filters", data=b"raw\r\n").strip().decode()
        snap, tree = self.freeze()
        self.assertEqual(json.loads((snap / "snapshot.json").read_text())["changes"][-1]["new_blob"], expected_blob)
        self.run_cli("diff", "--from", snap, "--from-tree", self.base_tree, "--to", snap, "--to-tree", tree)
        self.assertFalse(marker.exists())

    def test_T07_no_follow_and_output_isolation(self):
        outside = self.root / "outside"
        outside.mkdir()
        (outside / "child").write_text("private")
        (self.repo / "dir").symlink_to(outside, target_is_directory=True)
        self.a["allowed_changes"].append("dir")
        self.save_assignment()
        snap, tree = self.freeze()
        self.assertFalse(any(c["path"] == "dir/child" for c in json.loads((snap / "snapshot.json").read_text())["changes"]))
        with self.assertRaises(OSError):
            v.readleaf(self.repo, "dir/child")
        self.run_cli("status", out=self.repo / "illegal", expected=2)
        self.assertFalse((self.repo / "illegal").exists())
        link = self.root / "output-link"
        link.symlink_to(outside)
        self.run_cli("status", out=link / "illegal", expected=2)
        self.assertFalse((outside / "illegal").exists())
        self.run_cli("validate", "--snapshot", snap, "--tree", tree, out=snap / "illegal", expected=2)
        for bad in ("../escape", "/absolute", ".git/config", "a//b", "a/./b"):
            with self.assertRaises(v.Problem):
                v.relpath(bad)

    def test_T07_tracked_ancestor_replacement(self):
        (self.repo / "dir").mkdir()
        (self.repo / "dir/child").write_text("tracked")
        self.git("add", "dir/child")
        self.git("commit", "-qm", "directory fixture")
        self.a["repository"]["base_commit"] = self.git("rev-parse", "HEAD").strip().decode()
        self.a["allowed_changes"].append("dir")
        self.save_assignment()
        (self.repo / "dir/child").unlink()
        (self.repo / "dir").rmdir()
        (self.repo / "dir").symlink_to("/outside")
        snap, _ = self.freeze()
        self.assertEqual(len(json.loads((snap / "snapshot.json").read_text())["changes"]), 2)

    def test_T08_retained_alteration(self):
        (self.repo / "one").write_text("candidate")
        snap, tree = self.freeze()
        for case in ("blob", "missing_tree", "metadata", "result", "assignment", "mode", "path"):
            with self.subTest(case=case):
                copy = self.root / ("altered-" + case)
                shutil.copytree(snap, copy)
                s = json.loads((copy / "snapshot.json").read_text())
                if case == "blob":
                    blob = next(c["new_blob"] for c in s["changes"] if c["path"] == "one")
                    obj = copy / "objects.git/objects" / blob[:2] / blob[2:]
                    obj.chmod(0o600)
                    obj.write_bytes(b"altered")
                elif case == "missing_tree":
                    (copy / "objects.git/objects" / tree[:2] / tree[2:]).unlink()
                elif case == "result":
                    (copy / "result.json").unlink()
                elif case == "assignment":
                    x = json.loads((copy / "assignment.json").read_text())
                    x["repository"]["base_commit"] = "0" * 40
                    (copy / "assignment.json").write_text(json.dumps(x))
                elif case == "metadata":
                    s["baseline"]["commit"] = "0" * 40
                elif case == "mode":
                    s["changes"][0]["new_mode"] = "100755"
                else:
                    s["changes"][0]["path"] = "new"
                (copy / "snapshot.json").write_text(json.dumps(s))
                self.run_cli("validate", "--snapshot", copy, "--tree", tree, expected=2)
        self.run_cli("validate", "--snapshot", snap, "--tree", "0" * 40, expected=1)

    def test_T08_actual_retained_paths_and_modes_changed(self):
        (self.repo / "one").write_text("frozen candidate")
        snap, tree = self.freeze()
        blob = self.git("rev-parse", "HEAD:gone").strip().decode()
        for case in ("added-path", "removed-path", "changed-mode"):
            with self.subTest(case=case):
                altered = self.root / case
                shutil.copytree(snap, altered)
                env = os.environ.copy()
                env.update(GIT_INDEX_FILE=str(self.root / (case + ".index")),
                           GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL="/dev/null")
                prefix = ["git", "--git-dir=" + str(altered / "objects.git")]
                def primitive(*args, data=None):
                    proc = subprocess.run(prefix + list(args), input=data, capture_output=True, env=env)
                    self.assertEqual(proc.returncode, 0, proc.stderr)
                    return proc.stdout.strip().decode()
                primitive("read-tree", tree)
                if case == "added-path":
                    primitive("update-index", "--add", "--cacheinfo", "100644", blob, "new")
                elif case == "removed-path":
                    primitive("update-index", "--index-info", data=("0 " + "0" * 40 + "\tgone\n").encode())
                else:
                    primitive("update-index", "--cacheinfo", "100755", blob, "gone")
                changed_tree = primitive("write-tree")
                self.assertNotEqual(tree, changed_tree)
                for name in ("snapshot.json", "result.json"):
                    data = json.loads((altered / name).read_text())
                    data["candidate_tree"] = changed_tree
                    (altered / name).write_text(json.dumps(data))
                # The independently retained expected identity controls even if
                # editable metadata is relabeled to a different valid Git tree.
                _, result = self.run_cli("validate", "--snapshot", altered, "--tree", tree, expected=1)
                self.assertIn("Expected identity mismatch", next(c["reason"] for c in result["checks"] if c["id"] == "I1-OPERATION"))

    def test_T09_drift_and_reused_label(self):
        snap, tree = self.freeze("same-label")
        (self.repo / "one").write_text("later")
        self.run_cli("validate", "--snapshot", snap, "--tree", tree, "--live", expected=1)
        self.run_cli("validate", "--snapshot", snap, "--tree", tree)  # Offline remains valid.
        newer, other = self.freeze("same-label")
        self.assertNotEqual(tree, other)
        self.run_cli("validate", "--snapshot", newer, "--tree", tree, expected=1)
        self.git("update-index", "--assume-unchanged", "one")
        self.run_cli("validate", "--snapshot", snap, "--tree", tree, "--live", expected=2)

    def test_T09_during_capture_no_retry(self):
        original = v.capture
        calls = []
        def changing(*args):
            result = original(*args)
            calls.append(1)
            if len(calls) == 1:
                (self.repo / "one").write_text("raced")
            return result
        with patch.object(v, "capture", side_effect=changing):
            out, _ = self.run_cli("freeze", "--label", "raced", expected=1)
        self.assertFalse((out / "snapshot.json").exists())
        self.assertEqual(len(calls), 2)

    def test_T10_incremental_empty_and_incorrect_reconstruction(self):
        first, ft = self.freeze()
        self.representative()
        second, st = self.freeze()
        delta, _ = self.run_cli("diff", "--from", first, "--from-tree", ft, "--to", second, "--to-tree", st)
        self.run_cli("replay", "--from", first, "--from-tree", ft, "--to", second,
                     "--to-tree", st, "--patch", delta / "candidate.patch")
        empty, _ = self.run_cli("diff", "--from", second, "--from-tree", st, "--to", second, "--to-tree", st)
        self.assertEqual((empty / "candidate.patch").read_bytes(), b"")
        self.run_cli("replay", "--from", first, "--from-tree", ft, "--to", second,
                     "--to-tree", st, "--patch", empty / "candidate.patch", expected=1)
        bad = self.root / "bad.patch"
        bad.write_bytes(b"not a patch\n")
        self.run_cli("replay", "--from", first, "--from-tree", ft, "--to", second,
                     "--to-tree", st, "--patch", bad, expected=2)
        # A valid patch to the wrong target must fail even if application succeeds.
        (self.repo / "one").write_text("third\n")
        third, tt = self.freeze()
        self.run_cli("replay", "--from", first, "--from-tree", ft, "--to", third,
                     "--to-tree", tt, "--patch", delta / "candidate.patch", expected=1)

    def test_T11_schema_duplicate_invalid_and_output_collision(self):
        valid = self.ap.read_text()
        for content in ('{"schema_version":1,"schema_version":1}', '{}', '[]', '{',
                        valid[:-1] + ',"unknown":true}'):
            self.ap.write_text(content)
            self.run_cli("status", expected=2)
        self.ap.write_text(valid)
        self.a["repository"]["base_commit"] = self.base[:8]
        self.save_assignment()
        self.run_cli("status", expected=2)
        self.a["repository"]["base_commit"] = self.base
        self.save_assignment()
        out = self.output()
        out.mkdir()
        (out / "keep").write_text("retain")
        self.run_cli("status", out=out, expected=2)
        self.assertEqual((out / "keep").read_text(), "retain")
        self.assertFalse((out / "result.json").exists())

    def test_T11_interrupt_and_git_failure(self):
        out = self.output()
        with patch.object(v, "capture", side_effect=KeyboardInterrupt):
            with self.assertRaises(KeyboardInterrupt), contextlib.redirect_stdout(io.StringIO()):
                v.execute(v.parser().parse_args(["freeze", "--repo", str(self.repo), "--assignment", str(self.ap),
                                                "--label", "interrupt", "--out", str(out)]))
        self.assertFalse((out / "result.json").exists())
        self.assertFalse((out / "snapshot.json").exists())
        with patch.object(v.subprocess, "run", side_effect=FileNotFoundError("injected Git unavailable")):
            self.run_cli("status", expected=2)

    def test_T12_all_operations_nonmutation_and_modes(self):
        (self.repo / "ignored").write_bytes(b"ignored-data")
        self.representative()
        before = self.filesystem()
        snap, tree = self.freeze()
        for c in ("scope", "validate"):
            self.run_cli(c, "--snapshot", snap, "--tree", tree)
        self.run_cli("status")
        diff, _ = self.run_cli("diff", "--from", snap, "--from-tree", self.base_tree, "--to", snap, "--to-tree", tree)
        self.run_cli("replay", "--from", snap, "--from-tree", self.base_tree, "--to", snap,
                     "--to-tree", tree, "--patch", diff / "candidate.patch")
        self.run_cli("validate", "--snapshot", snap, "--tree", "0" * 40, expected=1)
        self.assertEqual(before, self.filesystem())
        self.assertEqual(stat.S_IMODE(snap.stat().st_mode), 0o700)
        self.assertEqual(stat.S_IMODE((snap / "snapshot.json").stat().st_mode), 0o600)
        self.assertFalse((snap / "objects.git/objects/info/alternates").exists())
        self.assertEqual(list((snap / "objects.git/refs/heads").iterdir()), [])

    def test_T13_optional_required_and_injected_remote(self):
        self.run_cli("status")
        self.a["remote_required"] = True
        self.save_assignment()
        self.run_cli("status", expected=2)
        # Explicitly controlled ls-remote outcomes; normal transport syntax remains in use.
        original = v.git
        def remote_result(root, *args, **kw):
            if args[0] == "ls-remote":
                return (self.base + "\trefs/heads/mission\n").encode()
            return original(root, *args, **kw)
        with patch.object(v, "git", side_effect=remote_result):
            self.run_cli("status", "--remote")
        def mismatch(root, *args, **kw):
            if args[0] == "ls-remote":
                return ("0" * 40 + "\trefs/heads/mission\n").encode()
            return original(root, *args, **kw)
        with patch.object(v, "git", side_effect=mismatch):
            self.run_cli("status", "--remote", expected=1)
        def unavailable(root, *args, **kw):
            if args[0] == "ls-remote":
                raise v.Problem("Injected remote unavailable")
            return original(root, *args, **kw)
        with patch.object(v, "git", side_effect=unavailable):
            self.run_cli("status", "--remote", expected=2)
        self.git("config", "url.https://other.invalid/.insteadOf", "https://example.invalid/")
        self.run_cli("status", "--remote", expected=2)

    def test_T04_linked_worktree_and_partial_clone_envelope(self):
        self.git("config", "remote.origin.promisor", "true")
        self.run_cli("status", expected=2)
        self.git("config", "--unset", "remote.origin.promisor")
        (self.repo / ".git").rename(self.repo / "metadata")
        (self.repo / ".git").write_text("gitdir: metadata\n")
        self.run_cli("status", expected=2)

    def test_T06_porcelain_clean_raw_difference(self):
        (self.repo / ".gitattributes").write_text("one text eol=lf\n")
        self.git("add", ".gitattributes")
        self.git("commit", "-qm", "attribute fixture")
        self.a["repository"]["base_commit"] = self.git("rev-parse", "HEAD").strip().decode()
        self.save_assignment()
        (self.repo / "one").write_bytes(b"one\r\n")
        self.git("diff", "--exit-code", "--", "one")  # Git normalization hides raw bytes.
        _, r = self.run_cli("status")
        self.assertEqual([c["path"] for c in r["changes"]], ["one"])
        self.git("config", "core.filemode", "false")
        (self.repo / "one").write_bytes(b"one\n")
        (self.repo / "one").chmod(0o755)
        _, r = self.run_cli("status")
        self.assertEqual(r["changes"][0]["new_mode"], "100755")

    def test_T08_evidence_symlink_and_missing_checks(self):
        snap, tree = self.freeze()
        external = self.root / "external.json"
        external.write_bytes((snap / "snapshot.json").read_bytes())
        (snap / "snapshot.json").unlink()
        (snap / "snapshot.json").symlink_to(external)
        self.run_cli("validate", "--snapshot", snap, "--tree", tree, expected=2)
        (snap / "snapshot.json").unlink()
        (snap / "snapshot.json").write_bytes(external.read_bytes())
        result = json.loads((snap / "result.json").read_text())
        result["checks"] = []
        (snap / "result.json").write_text(json.dumps(result))
        self.run_cli("validate", "--snapshot", snap, "--tree", tree, expected=2)

    def test_T10_mode_only_and_symlink_target_patch(self):
        first, ft = self.freeze()
        (self.repo / "one").chmod(0o755)
        (self.repo / "link").symlink_to("outside-one")
        second, st = self.freeze()
        diff, _ = self.run_cli("diff", "--from", first, "--from-tree", ft, "--to", second, "--to-tree", st)
        self.assertIn(b"old mode 100644\nnew mode 100755", (diff / "candidate.patch").read_bytes())
        (self.repo / "link").unlink()
        (self.repo / "link").symlink_to("outside-two")
        third, tt = self.freeze()
        self.run_cli("diff", "--from", second, "--from-tree", st, "--to", third, "--to-tree", tt)
        self.assertEqual(tt, self.oracle_tree())

    def test_T11_interruption_recovery_and_ambient_git_overrides(self):
        out = self.output()
        with patch.object(v, "capture", side_effect=KeyboardInterrupt):
            with self.assertRaises(KeyboardInterrupt):
                v.execute(v.parser().parse_args(["freeze", "--repo", str(self.repo), "--assignment", str(self.ap),
                                                "--label", "interrupted", "--out", str(out)]))
        self.run_cli("freeze", "--label", "no-resume", out=out, expected=2)
        # A fresh output recovers; ambient object/index/repository paths cannot redirect Git.
        before = self.filesystem()
        with patch.dict(os.environ, {"GIT_DIR": "/not/a/repository", "GIT_INDEX_FILE": "/not/an/index",
                                     "GIT_OBJECT_DIRECTORY": "/not/objects"}):
            self.freeze("recovered")
        self.assertEqual(before, self.filesystem())

    def test_F01_diff_replay_reject_metadata_and_bare_outputs(self):
        snap, tree = self.freeze()
        empty = self.root / "empty.patch"
        empty.write_bytes(b"")
        bare = self.root / "bare.git"
        subprocess.run(["git", "init", "--bare", "--template=", str(bare)], capture_output=True, check=True)
        def bare_state():
            return {str(p.relative_to(bare)): (p.stat().st_mode, p.read_bytes() if p.is_file() else None)
                    for p in bare.rglob("*")}
        locations = [self.repo / ".git", self.repo / ".git/objects", bare, bare / "objects"]
        for command in ("diff", "replay"):
            for location in locations:
                with self.subTest(command=command, location=str(location)):
                    before, before_bare = self.filesystem(), bare_state()
                    out = location / ("forbidden-" + command)
                    args = ["--from", snap, "--from-tree", tree, "--to", snap, "--to-tree", tree]
                    if command == "replay":
                        args += ["--patch", empty]
                    _, result = self.run_cli(command, *args, out=out, expected=2, fresh=True)
                    self.assertFalse(out.exists())
                    self.assertEqual(before, self.filesystem())
                    self.assertEqual(before_bare, bare_state())
                    self.assertIsNone(result["verifier"])

    def test_F02_absent_ancestors_authorized_and_unauthorized_deletions(self):
        directory = self.repo / "dir"
        (directory / "nested").mkdir(parents=True)
        (directory / "child").write_text("tracked child\n")
        (directory / "nested/second").write_text("tracked grandchild\n")
        self.git("add", "dir")
        self.git("commit", "-qm", "directory deletion fixture")
        self.base = self.git("rev-parse", "HEAD").strip().decode()
        self.base_tree = self.git("rev-parse", "HEAD^{tree}").strip().decode()
        deleted = ["dir/child", "dir/nested/second"]
        self.a["repository"]["base_commit"] = self.base
        self.a["allowed_changes"].append(deleted[1])
        self.save_assignment()
        prior, prior_tree = self.freeze("before-deletion")
        for name in deleted:
            (self.repo / name).unlink()
        (directory / "nested").rmdir()
        directory.rmdir()
        expected = self.oracle_tree()
        before = self.filesystem()
        snap, tree = self.freeze("after-deletion")
        self.assertEqual(tree, expected)
        self.assertEqual(before, self.filesystem())
        self.assertEqual([c["path"] for c in json.loads((snap / "snapshot.json").read_text())["changes"]], deleted)
        diff, _ = self.run_cli("diff", "--from", prior, "--from-tree", prior_tree,
                               "--to", snap, "--to-tree", tree)
        self.run_cli("replay", "--from", prior, "--from-tree", prior_tree,
                     "--to", snap, "--to-tree", tree, "--patch", diff / "candidate.patch")
        # Independently apply the patch through native Git's fixture-only index.
        env = {"GIT_INDEX_FILE": str(self.root / "deleted.index")}
        self.git("read-tree", prior_tree, env=env)
        self.git("apply", "--cached", "--binary", str(diff / "candidate.patch"), env=env)
        self.assertEqual(self.git("write-tree", env=env).strip().decode(), expected)
        self.a["allowed_changes"] = [p for p in self.a["allowed_changes"] if p not in deleted]
        self.save_assignment()
        before = self.filesystem()
        out, result = self.run_cli("freeze", "--label", "unauthorized-deletion", expected=1)
        self.assertEqual([c["path"] for c in result["changes"] if not c["authorized"]], deleted)
        self.assertFalse((out / "snapshot.json").exists())
        self.assertEqual(before, self.filesystem())
        with self.assertRaises(FileNotFoundError):
            v.readleaf(self.repo, "dir/child")  # Missing is allowed only for tracked deletion capture.

    def test_F03_symlink_entry_point_rejected_without_false_identity(self):
        link = self.root / "verify-link.py"
        link.symlink_to(SCRIPT)
        out = self.output()
        before = self.filesystem()
        proc = subprocess.run([sys.executable, "-B", str(link), "status", "--repo", str(self.repo),
                               "--assignment", str(self.ap), "--out", str(out)], capture_output=True)
        self.assertEqual(proc.returncode, 2, proc.stdout)
        result = json.loads((out / "result.json").read_text())
        self.assertEqual(result["mechanical_outcome"], "BLOCKED")
        self.assertIsNone(result["verifier"])
        self.assertIn("entry point", proc.stderr.decode())
        self.assertEqual(before, self.filesystem())

    def test_T14_fresh_process_schema_revision_and_help(self):
        snap, tree = self.freeze()
        _, result = self.run_cli("validate", "--snapshot", snap, "--tree", tree, fresh=True)
        required = {"schema_version", "command", "mission", "derived", "verifier", "baseline", "candidate_tree",
                    "checks", "mechanical_outcome", "evidence", "limitations"}
        self.assertTrue(required <= set(result))
        # Independently compute the actual executable source tree with Git's temporary index.
        index = self.root / "verifier.index"
        env = {"GIT_INDEX_FILE": str(index)}
        self.git("read-tree", "--empty", env=env)
        blob = self.git("hash-object", "-w", "--stdin", data=SCRIPT.read_bytes()).strip().decode()
        self.git("update-index", "--add", "--cacheinfo", "100644", blob, "tools/verification/verify.py", env=env)
        self.assertEqual(result["verifier"]["source_tree"], self.git("write-tree", env=env).strip().decode())
        for command in ("status", "freeze", "scope", "validate", "diff", "replay"):
            p = subprocess.run([sys.executable, "-B", str(SCRIPT), command, "--help"], capture_output=True)
            self.assertEqual(p.returncode, 0)
            self.assertIn(b"--out", p.stdout)

class Documentation(unittest.TestCase):
    """I2-A contract expectations, independent of the parser's own output."""

    def scan(self, files, old=None):
        data = {}
        def entries(items):
            result = {}
            for path, value in items.items():
                mode, raw = value if isinstance(value, tuple) else ("100644", value)
                raw = raw.encode() if isinstance(raw, str) else raw
                blob = __import__("hashlib").sha1(b"blob " + str(len(raw)).encode() + b"\0" + raw).hexdigest()
                data[blob] = raw
                result[path] = (mode, blob)
            return result
        baseline, candidate = entries(old or {}), entries(files)
        class Blobs:
            def get(self, blob, kind):
                self_kind = kind
                assert self_kind == "blob"
                return data[blob]
        e = v.documentation("fixture", "1" * 40)
        e.update(baseline={"commit": "2" * 40, "tree": "3" * 40}, candidate_tree="1" * 40)
        v.scan_documentation(e, baseline, candidate, Blobs())
        checks = v.documentation_checks(e)
        e["complete"] = not any(c["outcome"] == "BLOCKED" for c in checks)
        return e, checks, v.reduce_docs(checks, e)

    def assert_outcome(self, text, outcome="PASS", extra=None):
        files = {"source.md": text, **(extra or {})}
        e, checks, actual = self.scan(files)
        self.assertEqual(actual, outcome, e["issues"])
        self.assertEqual([c["id"] for c in checks], list(v.DOC_IDS))
        return e

    def test_I2_links_images_fragments_new_and_duplicates(self):
        e = self.assert_outcome('[**report**](report.md#result-x_y) ![a](a%20b.png)\n'
                                '[d](dir/) [root](./) [same](#here) <HTTPS://example.invalid/a>\n# Here\n',
                                extra={"report.md": '# **Result** `x_y`\n', "a b.png": b"x", "dir/file": b"y"})
        self.assertEqual(e["counts"]["local_links"], 5)
        self.assertEqual(e["counts"]["external_links"], 1)
        self.assertEqual(e["counts"]["fragment_links"], 2)
        self.assertEqual(e["links"][0]["target"], "report.md")
        self.assertEqual(e["links"][-1]["target_outcome"], "NOT RUN")
        for headings, expected in (("# Foo\n# Foo-1\n# Foo\n", ["foo", "foo-1", "foo-2"]),
                                   ("# Foo\n# Foo\n# Foo-1\n", ["foo", "foo-1", "foo-1-1"])):
            e = self.assert_outcome(headings)
            self.assertEqual([a["slug"] for a in e["anchors"]], expected)

    def test_I2_real_status_unicode_slug_and_formatting(self):
        e = self.assert_outcome('# 12. Final acceptance and DR-W01-F closeout — 2026-11-26\n'
                                '[status](#12-final-acceptance-and-dr-w01-f-closeout--2026-11-26)\n'
                                '# Résumé — Étape 2\n# **Result** `x_y`\n'
                                '# [**Report**](report.md) ![Alt](picture)\n'
                                '# *one* __two__ ~~three~~ a_b \\*literal\\*\n',
                                extra={"report.md": "", "picture": b"x"})
        self.assertEqual([a["slug"] for a in e["anchors"]], [
            '12-final-acceptance-and-dr-w01-f-closeout--2026-11-26', 'résumé--étape-2',
            'result-x_y', 'report-alt', 'one-two-three-a_b-literal'])
        # str.lower, no normalization, no whitespace/hyphen collapsing.
        e = self.assert_outcome('# İ A  B e\u0301\n')
        self.assertEqual(e['anchors'][0]['slug'], 'i\u0307-a--b-e\u0301')

    def test_I2_code_runs_fences_escape_context(self):
        cases = ['`[missing](gone)`\n', '``a ` [x](gone)``\n',
                 '~~~ lang\n[x](gone)\n~~~~\n', '````\n```\n[x](gone)\n````\n',
                 '\\[escaped\\] \\!\\[literal\\] a < b\n',
                 '- [x] task [ok](target)\n> [ok](target)\n',
                 '```same line``` [ok](target)\n']
        for text in cases:
            with self.subTest(text=text):
                self.assert_outcome(text, extra={"target": b"x"})
        for text in ('`unmatched\n', '```\n[x](missing)\n', '~~~\n```\n',
                     '> ```\n[x](missing)\n', '    ```\n[x](missing)\n'):
            with self.subTest(text=text):
                e = self.assert_outcome(text, "BLOCKED")
                self.assertFalse(e['links'])
        e = self.assert_outcome('``` a`\n', 'BLOCKED')
        self.assertTrue(e['issues'])

    def test_I2_unsupported_references_html_headings(self):
        for text in ('[a][id]\n', '[a][]\n', '[id]\n[id]: target\n',
                     '[id]: target\n[id]\n', 'name[0]\n[0]: target\n',
                     '[a, b]\n[a, b]: target\n', '[a]\n(target)\n',
                     '<a id="x">[bad](missing)</a>\n', '<!-- [bad](missing)\n# Hidden\n',
                     '<person@example.invalid>\n', 'Text\n===\n',
                     'Text\n---\n', '> # Nested\n', '- # Nested\n', '    # Indented\n',
                     '# unpaired *text\n', '# **nested _style_**\n', '# &amp;\n', '# 🎉\n',
                     '# a\u00a0b\n'):
            with self.subTest(text=text):
                self.assert_outcome(text, 'BLOCKED', extra={'target': b'x'})
        e = self.assert_outcome('<div>\n[bad](missing)\n# Hidden\n', 'BLOCKED')
        self.assertEqual(e['links'], [])
        e = self.assert_outcome('[x](#good)\n# Good\nText\n===\n', 'BLOCKED')
        self.assertEqual(e['links'][0]['anchor_outcome'], 'BLOCKED')

    def test_I2_destination_encoding_and_resolution(self):
        for dest in ('a%20b.md', '<a b.md>', 'r%C3%A9sum%C3%A9.md', 'folder/../a%20b.md', './a%20b.md'):
            with self.subTest(dest=dest):
                self.assert_outcome('[x](' + dest + ')\n', extra={
                    'a b.md': '', 'résumé.md': '', 'folder/item': b'x'})
        for dest in ('a%2Fb.md', 'a%2520b.md', '%2e/x', '%2E%2e/x', 'a%3fb', 'a%23b',
                     'a%00b', 'a%7fb', 'a%5cb', 'a%xx', 'a%FF', '//host/x', '/root',
                     'ftp://example/x', 'mailto:x@example', 'a?query', '#', '#a#b', '../escape',
                     'a//b', 'a\\b', 'a(b)', 'a "title"', 'a&amp;b', '<a\\b>'):
            with self.subTest(dest=dest):
                self.assert_outcome('[x](' + dest + ')\n', 'BLOCKED')
        for dest in ('absent', 'a/file', 'a/'):
            self.assert_outcome('[x](' + dest + ')\n', 'FAIL', extra={'a': b'file'})
        for dest in ('link', 'link/../a', 'link/child'):
            self.assert_outcome('[x](' + dest + ')\n', 'BLOCKED', extra={'link': ('120000', '../outside'), 'a': b'x'})
        for text in ('![x](source.md#x)\n# x\n', '[x](file#x)\n', '[x](dir/#x)\n'):
            self.assert_outcome(text, 'BLOCKED', extra={'file': b'x', 'dir/item': b'x'})
        self.assert_outcome('[x](source.md#missing)\n', 'FAIL')
        self.assert_outcome('[x](#Case)\n# Case\n', 'FAIL')
        self.assert_outcome('[x](#a%20b)\n# a b\n', 'FAIL')
        self.assert_outcome('[x](#a+b)\n# a+b\n', 'FAIL')
        self.assert_outcome('[x](#r%C3%A9sum%C3%A9)\n# Résumé\n')

    def test_I2_candidate_symlink_encoding_physical_locations(self):
        for raw in (b'\xff', b'a\0b', b'a\rb'):
            e, _, outcome = self.scan({'s.md': raw})
            self.assertEqual(outcome, 'BLOCKED')
            self.assertEqual(e['paths'][0]['added_lines_checked'], 0)
        e, _, outcome = self.scan({'s.MARKDOWN': ('120000', '/outside')})
        self.assertEqual(outcome, 'BLOCKED')
        self.assertFalse(e['paths'][0]['heading_complete'])
        e = self.assert_outcome('é [x](missing)\r\n', 'FAIL')
        self.assertEqual((e['links'][0]['line'], e['links'][0]['column']), (1, 3))
        e = self.assert_outcome('a\u2028b [x](missing)\n', 'FAIL')
        self.assertEqual(e['links'][0]['line'], 1)
        self.assertEqual(e['links'][0]['column'], 5)

    def test_I2_added_only_whitespace_exact_alignment(self):
        old = '# Title  \nuntouched \t\nlast\n'
        new = '# Title  \nuntouched \t\nlast\nnew \n \tindent\n\n'
        e, checks, outcome = self.scan({'s.md': new}, {'s.md': old})
        self.assertEqual(outcome, 'FAIL')
        self.assertEqual(e['paths'][0]['added_lines_checked'], 3)
        self.assertEqual([(w['line'], w['rule']) for w in e['whitespace']], [
            (4, 'trailing-whitespace'), (5, 'space-before-tab'), (6, 'blank-at-eof')])
        e, _, outcome = self.scan({'s.md': 'old  \nnew\n'}, {'s.md': 'old  \n'})
        self.assertEqual(outcome, 'PASS')
        self.assertEqual(e['whitespace'], [])
        e, _, outcome = self.scan({'s.md': 'a\r\nb\r\n'}, {'s.md': 'a\r\n'})
        self.assertEqual(outcome, 'PASS')
        self.assertEqual(e['paths'][0]['added_lines_checked'], 1)
        e, _, outcome = self.scan({'s.md': 'x\n'}, {'s.md': ('120000', 'elsewhere')})
        self.assertEqual(e['paths'][0]['added_lines_checked'], 1)
        e, checks, outcome = self.scan({'s.md': 'x\n'}, {'s.md': 'x\n', 'deleted.md': 'bad \n'})
        self.assertEqual(outcome, 'PASS')
        self.assertEqual(next(c['outcome'] for c in checks if c['id'] == 'I2-DOC-WHITESPACE'), 'NOT APPLICABLE')

    def test_I2_numeric_and_literal_array_precedence(self):
        for text in ('- data[0] = frozen destination;\n- data[1] = source indication 1;\n',
                     '[magic, version, screen_num, control_xid, epoch, lifecycle, body_xid]\n',
                     '[\n a,\n b\n]\n',
                     '[magic, version, control_xid, epoch,\n request_id_low, request_id_high, command]\n',
                     'data[0] [ok](target)\n', 'data[1] ![0](target)\n',
                     '[0](target)\n', '[a, b](target)\n', '![a, b](target)\n',
                     '`name[symbol]` \\[literal\\]\n'):
            self.assert_outcome(text, extra={'target': b'x'})
        for text in ('data[0] [x](missing)\n', '[a, b](missing)\n', '![0](missing)\n'):
            self.assert_outcome(text, 'FAIL')
        for text in ('name [0]\n', 'data[-1]\n', 'data[x]\n', '[unknown]\n',
                     '[a, b,]\n', '[[a,b]]\n', '[a, "b"]\n', '[a,b]\n[ref]\n',
                     'data[0](\n', 'data[0]\n(target)\n', 'data[0]\n[ref]\n',
                     '[a,b][ref]\n', '![a,b]\n', '[a,b]: target\n', '[a,b]\n[a,b]: target\n',
                     '[a,b]: target\n[a,b]\n', '[a,b]\n    [bad, context]\n',
                     '[a,\n    b]\n', '[a,\n\nb]\n'):
            self.assert_outcome(text, 'BLOCKED')

    def test_I2_seconds_intervals_and_real_formatted_prose(self):
        for text in ('measure over **[2 s, 12 s)**, so this does not establish strict readiness.\n',
                     '- sample the monotonic interval `[2s,12s)`;\n',
                     '**[2s,12s)** [ok](target)\n', '[2s,12s) ordinary prose\n',
                     '[2s,12s) text](target)\n', '![2s,12s) label](target)\n',
                     '[0 s , 0 s )\n', '\\[2s,12s) `![2s,12s)`\n'):
            self.assert_outcome(text, extra={'target': b'x'})
        self.assert_outcome('[2s,12s) [x](missing)\n', 'FAIL')
        self.assert_outcome('[2s,12s) label](missing)\n', 'FAIL')
        for text in ('[2s,12s]\n', '[a,b)\n', '[-2s,12s)\n', '[2.5s,12s)\n',
                     '[2ms,12ms)\n', '[2s,\n12s)\n', '![2s,12s)\n', '[[2s,12s)\n',
                     '[2s,12s)]\n', '[2s,12s)(target)\n', '[2s,12s)[ref]\n',
                     '[2s,12s)][]\n', '[2s,12s)]: target\n', '[2s,12s) label](\n'):
            self.assert_outcome(text, 'BLOCKED')

    def test_I2_protocol_actual_payloads_and_surrounding_links(self):
        request = ('SendEvent(false, control_xid, NO_EVENT,\n  ClientMessage(\n'
                   '    window = control_xid,\n    type = _DESKTOPROOMIE_REQUEST,\n'
                   '    format = 32,\n    data = [\n      (version << 16) | command,\n'
                   '      request_id_low,\n      request_id_high,\n      reply_xid,\n      epoch\n    ]))\n')
        response = request.replace('command,', 'status,').replace('reply_xid,\n      epoch', 'control_xid,\n      detail').replace('_REQUEST', '_REPLY')
        icccm = ('SendEvent(\n  false,\n  body_root,\n  SUBSTRUCTURE_NOTIFY | SUBSTRUCTURE_REDIRECT,\n'
                 '  ClientMessage(\n    window = body,\n    type = WM_CHANGE_STATE,\n'
                 '    format = 32,\n    data = [IconicState(3), 0, 0, 0, 0]\n  )\n)\n')
        for payload in (request, response, icccm,
                        '    data = [a, 2, Call(3), (version << 16) | status]))\n',
                        '    data = [\n       one,\n       two\n    ])\n',
                        '    data = [\n      one,\n      two\n    ]\n'):
            with self.subTest(payload=payload):
                e = self.assert_outcome('[before](target)\n' + payload + '[after](target)\n', extra={'target': b'x'})
                self.assertEqual(len(e['links']), 2)
                self.assert_outcome(payload + '[after](missing)\n', 'FAIL')
                self.assert_outcome('[before](missing)\n' + payload, 'FAIL')
        # Independent indented links stay unsupported; only a complete bracket payload is exempt.
        for text in ('    [ok](target)\n', '    [bad](missing)\n',
                     '- container\n    data = [one, two]\n',
                     '>     data = [one, two]\n',
                     '    data = [one, two]\n[id]: target\n',
                     '[id]: target\n    data = [one, two]\n'):
            self.assert_outcome(text, 'BLOCKED', extra={'target': b'x'})

    def test_I2_protocol_negative_layouts_no_partial_exemptions(self):
        for text in ('    data = [a, b\n', '    data = [a, b,]\n', '    data = [a b]\n',
                     '   data = [a, b]\n', '\tdata = [a,b]\n', '    data = [[a,b], c]\n',
                     '    data = ["a", b]\n', '    data = [a + 1, b]\n', '    data = [a, b])))\n',
                     '    data = [a,b] comment\n', '    data = [a,b](target)\n',
                     '    data = [a,b][ref]\n', '    data = [[x](target), b]\n',
                     '    data = [![x](target), b]\n', '    data = [a,b] [x](target)\n',
                     '    data = [\n      a,\n     b\n    ]\n',
                     '    data = [\n    a,\n    b\n    ]\n',
                     '    data = [\n      a,\n\n      b\n    ]\n',
                     '    data = [\n      a\n      b\n    ]\n',
                     '    data = [\n      a,\n      b,\n    ]\n',
                     '    data = [\n      a,\n      b\n     ]\n'):
            with self.subTest(text=text):
                self.assert_outcome(text, 'BLOCKED', extra={'target': b'x'})
        self.assert_outcome('```\n    data = ["a", b]\n```\n')
        self.assert_outcome('    data = \\[a,b\\]\n')

    def test_I2_evidence_reducer_zero_mixed_and_missing(self):
        e, checks, outcome = self.scan({'file': b'x'})
        self.assertEqual(outcome, 'PASS')
        self.assertTrue(e['complete'])
        self.assertEqual([c['outcome'] for c in checks], ['PASS'] + ['NOT APPLICABLE']*4 + ['NOT RUN'])
        self.assertEqual(v.reduce_docs(checks[:-1], e), 'BLOCKED')
        self.assertEqual(v.reduce_docs(checks + checks[:1], e), 'BLOCKED')
        self.assertEqual(v.reduce_docs(checks, e, evidence_present=False), 'BLOCKED')
        checks[0]['evidence'] = []
        self.assertEqual(v.reduce_docs(checks, e), 'BLOCKED')
        e, checks, outcome = self.scan({'a.md': '[broken](missing)\n', 'b.md': '[unsupported]\n'})
        self.assertEqual(outcome, 'BLOCKED')
        self.assertTrue(any(i['outcome'] == 'FAIL' for i in e['issues']))
        self.assertTrue(any(i['outcome'] == 'BLOCKED' for i in e['issues']))
        targets = next(c for c in checks if c['id'] == 'I2-DOC-TARGETS')
        self.assertIn('1 failed', targets['reason'])
        self.assertIn('blocked', targets['reason'])
        # Same category definitively fails one target and cannot resolve another.
        e, checks, outcome = self.scan({'a.md': '[broken](missing) [blocked](/absolute)\n'})
        self.assertEqual(outcome, 'BLOCKED')
        issues = [i['outcome'] for i in e['issues'] if i['check_id'] == 'I2-DOC-TARGETS']
        self.assertEqual(issues, ['FAIL', 'BLOCKED'])
        e, checks, outcome = self.scan({'a.md': 'new \n', 'b.md': '[unknown]\n'})
        self.assertEqual(outcome, 'BLOCKED')
        self.assertTrue(any(c['outcome'] == 'FAIL' for c in checks))

    def test_I2_evidence_schema_corruption_cannot_pass(self):
        e, checks, outcome = self.scan({'a.md': '# Header\n'})
        self.assertEqual(outcome, 'PASS')
        for field in e:
            altered = json.loads(json.dumps(e))
            del altered[field]
            self.assertEqual(v.reduce_docs(checks, altered), 'BLOCKED', field)
        for field in e['counts']:
            altered = json.loads(json.dumps(e))
            altered['counts'][field] = True
            self.assertEqual(v.reduce_docs(checks, altered), 'BLOCKED', field)
        altered = json.loads(json.dumps(e))
        altered['paths'][0]['reason'] = ''
        self.assertEqual(v.reduce_docs(checks, altered), 'BLOCKED')
        altered = json.loads(json.dumps(e))
        altered['paths'][0]['scan_outcome'] = 'BLOCKED'
        self.assertEqual(v.reduce_docs(checks, altered), 'BLOCKED')
        e, checks, outcome = self.scan({'a.md': 'bad \n', 'b.md': 'fixed\n'}, {'b.md': b'\xff'})
        self.assertEqual(outcome, 'BLOCKED')
        whitespace = next(c for c in checks if c['id'] == 'I2-DOC-WHITESPACE')
        self.assertIn('1 blocked/unperformed and 1 failed', whitespace['reason'])

    def test_I2_continuations_and_uncertain_context_fail_closed(self):
        for text in ('> ```same line``` [ok](target)\n', '- ``code ` text`` [ok](target)\n'):
            self.assert_outcome(text, extra={'target': b'x'})
        for text in ('prefix <!--\n[untrusted](missing)\n-->\n',
                     'prefix `unclosed\n[untrusted](missing)\n',
                     '[malformed](\n[untrusted](missing)\n'):
            e = self.assert_outcome(text, 'BLOCKED')
            self.assertEqual(e['links'], [])
        for text in ('data[0]\n(target)\n', '[a, b]\n(target)\n',
                     '[2s,12s)\n(target)\n', '[a, b]\n[ref]\n',
                     '[2s,12s)]\n[ref]\n', '![a, b]\n(target)\n'):
            self.assert_outcome(text, 'BLOCKED')
        e = self.assert_outcome('[bad](missing/../target)\n', 'FAIL', extra={'target': b'x'})
        v.validate_documentation(e)
        self.assertIsNone(e['links'][0]['target'])



class DocumentationCLI(unittest.TestCase):
    setUp = Contract.setUp
    tearDown = Contract.tearDown
    git = Contract.git
    save_assignment = Contract.save_assignment
    output = Contract.output
    run_cli = Contract.run_cli
    freeze = Contract.freeze
    filesystem = Contract.filesystem

    def docs(self, snap, tree, expected=0, **kwargs):
        return self.run_cli('docs', '--repo', self.repo, '--assignment', self.ap,
                            '--snapshot', snap, '--tree', tree, expected=expected, **kwargs)

    def add_doc(self, path, content):
        (self.repo / path).write_text(content)
        self.a['allowed_changes'].append(path)
        self.save_assignment()

    def test_I2_cli_frozen_only_and_full_evidence(self):
        self.add_doc('new.md', '[authority](spec.md#synthetic-authority)\n')
        snap, tree = self.freeze()
        (self.repo / 'new.md').write_text('[drift](missing)\n')
        before = self.filesystem()
        out, r = self.docs(snap, tree, fresh=True)
        self.assertEqual(before, self.filesystem())
        e = json.loads((out / 'documentation.json').read_text())
        self.assertEqual(e['candidate_tree'], tree)
        self.assertEqual(e['expected_tree'], tree)
        self.assertEqual(e['baseline'], {'commit': self.base, 'tree': self.base_tree})
        self.assertTrue(e['complete'])
        self.assertEqual([c['id'] for c in r['checks']], list(v.DOC_IDS))
        self.assertEqual(e['counts']['markdown_paths'], 2)
        expected = {'schema_version', 'command', 'mission', 'baseline', 'candidate_tree', 'expected_tree',
                    'complete', 'issues', 'unicode_version', 'paths', 'anchors', 'links', 'whitespace', 'counts'}
        self.assertEqual(set(e), expected)
        self.assertEqual(set(e['links'][0]), {'path','line','column','kind','destination','target','fragment',
                                            'target_outcome','anchor_outcome','reason'})
        for c in r['checks']:
            self.assertEqual(c['evidence'], ['documentation.json'])
        # Repetition has deterministic evidence bytes and no local-path leakage in command evidence.
        other, _ = self.docs(snap, tree)
        self.assertEqual((other / 'documentation.json').read_bytes(), (out / 'documentation.json').read_bytes())
        self.assertNotIn(str(self.root), (out / 'documentation.json').read_text())

    def test_I2_cli_unchanged_inbound_deleted_target_and_removed_anchor(self):
        (self.repo / 'inbound.md').write_text('[x](target.md#old)\n')
        (self.repo / 'target.md').write_text('# Old\n')
        self.git('add', '.')
        self.git('commit', '-qm', 'inbound fixture')
        self.base = self.git('rev-parse', 'HEAD').strip().decode()
        self.a['repository']['base_commit'] = self.base
        self.a['allowed_changes'] = ['target.md']
        self.save_assignment()
        (self.repo / 'target.md').write_text('# New\n')
        snap, tree = self.freeze()
        out, _ = self.docs(snap, tree, expected=1)
        e = json.loads((out / 'documentation.json').read_text())
        self.assertEqual(e['links'][0]['anchor_outcome'], 'FAIL')
        self.assertTrue(e['complete'])
        (self.repo / 'target.md').unlink()
        snap, tree = self.freeze()
        out, _ = self.docs(snap, tree, expected=2)
        e = json.loads((out / 'documentation.json').read_text())
        self.assertEqual(e['links'][0]['target_outcome'], 'FAIL')
        self.assertEqual(e['links'][0]['anchor_outcome'], 'BLOCKED')

    def test_I2_cli_excluded_file_and_required_scope(self):
        self.add_doc('new.md', '[local](ignored)\n')
        (self.repo / 'ignored').write_text('exists only locally')
        snap, tree = self.freeze()
        before = self.filesystem()
        out, _ = self.docs(snap, tree, expected=1)
        self.assertEqual(before, self.filesystem())
        self.assertEqual(json.loads((out / 'documentation.json').read_text())['links'][0]['target_outcome'], 'FAIL')
        self.a['allowed_changes'].remove('new.md')
        self.save_assignment()
        out, r = self.docs(snap, tree, expected=2)
        e = json.loads((out / 'documentation.json').read_text())
        self.assertIsNone(e['candidate_tree'])
        self.assertIsNone(e['baseline'])
        self.assertFalse(e['complete'])
        self.assertEqual(r['checks'][0]['outcome'], 'FAIL')

    def test_I2_cli_partial_invalid_inputs_and_no_mutation(self):
        snap, tree = self.freeze()
        for bad in ('abbreviated', '0'*40):
            before = self.filesystem()
            out, r = self.docs(snap, bad, expected=2)
            self.assertEqual(before, self.filesystem())
            e = json.loads((out / 'documentation.json').read_text())
            self.assertFalse(e['complete'])
            self.assertIsNone(e['candidate_tree'])
            self.assertIsNone(e['baseline'])
            self.assertEqual(e['expected_tree'], None if bad == 'abbreviated' else bad)
            self.assertEqual(len(r['checks']), 6)
        missing_assignment = self.root / 'missing-assignment.json'
        saved_ap, self.ap = self.ap, missing_assignment
        out, _ = self.docs(snap, tree, expected=2)
        self.assertNotIn(str(self.root), (out / 'documentation.json').read_text())
        self.ap = saved_ap
        original = self.ap.read_bytes()
        self.ap.write_text('{"schema_version":1,"schema_version":1}')
        out, _ = self.docs(snap, tree, expected=2)
        self.assertTrue((out / 'documentation.json').exists())
        self.ap.write_bytes(original)
        (snap / 'result.json').unlink()
        out, _ = self.docs(snap, tree, expected=2)
        self.assertFalse(json.loads((out / 'documentation.json').read_text())['complete'])

    def test_I2_cli_output_collision_unsafe_symlinks_and_interrupt(self):
        snap, tree = self.freeze()
        locations = [self.repo / 'forbidden', self.repo / '.git/forbidden', snap / 'forbidden']
        out = self.output()
        out.mkdir()
        (out / 'keep').write_text('keep')
        locations.append(out)
        linked = self.root / 'linked'
        linked.symlink_to(self.repo, target_is_directory=True)
        locations.append(linked / 'forbidden')
        before = self.filesystem()
        for where in locations:
            self.docs(snap, tree, expected=2, out=where)
            self.assertFalse((where / 'result.json').exists())
        self.assertEqual(before, self.filesystem())
        self.assertEqual((out / 'keep').read_text(), 'keep')
        interrupted = self.output()
        with patch.object(v, 'scan_documentation', side_effect=KeyboardInterrupt):
            with self.assertRaises(KeyboardInterrupt):
                self.docs(snap, tree, out=interrupted)
        self.assertFalse((interrupted / 'result.json').exists())
        self.docs(snap, tree, expected=2, out=interrupted)
        self.docs(snap, tree)

    def test_I2_cli_validated_zero_markdown_coverage(self):
        (self.repo / 'spec.md').rename(self.repo / 'spec.txt')
        self.git('add', '.')
        self.git('commit', '-qm', 'zero Markdown fixture')
        self.base = self.git('rev-parse', 'HEAD').strip().decode()
        self.a['repository']['base_commit'] = self.base
        self.a['specification']['path'] = 'spec.txt'
        self.save_assignment()
        snap, tree = self.freeze()
        out, result = self.docs(snap, tree)
        e = json.loads((out / 'documentation.json').read_text())
        self.assertTrue(e['complete'])
        self.assertEqual(e['counts']['markdown_paths'], 0)
        self.assertEqual(e['paths'], [])
        self.assertEqual([c['outcome'] for c in result['checks']],
                         ['PASS'] + ['NOT APPLICABLE'] * 4 + ['NOT RUN'])

    def test_I2_cli_help_and_no_premature_inventory(self):
        p = subprocess.run([sys.executable, '-B', str(SCRIPT), 'docs', '--help'], capture_output=True)
        self.assertEqual(p.returncode, 0)
        self.assertIn(b'--snapshot', p.stdout)
        p = subprocess.run([sys.executable, '-B', str(SCRIPT), 'test-inventory', '--help'], capture_output=True)
        self.assertEqual(p.returncode, 0)
        for option in (b'--matrix', b'--baseline-inventory', b'--candidate-inventory'):
            self.assertIn(option, p.stdout)
        p = subprocess.run([sys.executable, '-B', str(SCRIPT), 'test-inventory'], capture_output=True)
        self.assertEqual(p.returncode, 2)


class FocusedCorrections(unittest.TestCase):
    scan = Documentation.scan
    assert_outcome = Documentation.assert_outcome

    def test_F01_inline_links_precede_task_shaped_labels(self):
        for prefix in ('- ', '+ ', '* ', '1. ', '2) ', '> - '):
            for label in ('x', 'X', ' '):
                for destination, expected in (('target', 'PASS'), ('missing', 'FAIL')):
                    with self.subTest(prefix=prefix, label=label, destination=destination):
                        e = self.assert_outcome(prefix + '[' + label + '](' + destination + ')\n',
                                                expected, extra={'target': b'x'})
                        self.assertEqual(len(e['links']), 1)
                        self.assertEqual(e['links'][0]['destination'], destination)
                        self.assertEqual(e['links'][0]['target_outcome'], expected)

    def test_F01_task_marker_boundaries_and_supported_following_links(self):
        for text in ('- [ ] todo\n', '- [x] done\n', '- [X]\tfinished\n',
                     '- [x]\n', '> - [X] quoted task\n', '1. [ ] task\n'):
            e = self.assert_outcome(text)
            self.assertEqual(e['links'], [])
        for destination, expected in (('target', 'PASS'), ('missing', 'FAIL')):
            e = self.assert_outcome('- [x] [link](' + destination + ')\n', expected,
                                    extra={'target': b'x'})
            self.assertEqual(len(e['links']), 1)
        for text in ('- [x]text\n', '- [ ]text\n', '- [X]text\n', '- [x](\n',
                     '- [x](missing\n', '- [x](target "title")\n', '- [x](a(b))\n'):
            self.assert_outcome(text, 'BLOCKED', extra={'target': b'x'})

    def test_F01_references_and_malformed_continuations_cannot_be_tasks(self):
        for text in ('- [x][ref]\n', '- [x][]\n', '- [x]: target\n',
                     '[x]: target\n- [x]\n', '- [x]\n[x]: target\n',
                     '- [X]\n(target)\n', '- [ ]\n[ref]\n',
                     '- [x]\n: target\n', '- [x](\nmissing)\n'):
            self.assert_outcome(text, 'BLOCKED', extra={'target': b'x'})

    def test_F02_inherited_container_headings_have_no_allocated_anchor(self):
        cases = ['- item\n  # Hidden\n\n[link](#hidden)\n']
        cases += ['- item\n' + ' '*indent + '# Hidden\n\n[link](#hidden)\n'
                  for indent in (1, 2, 3)]
        cases += ['- item\nlazy continuation\n  # Hidden\n\n[link](#hidden)\n',
                  '> item\nlazy continuation\n  # Hidden\n\n[link](#hidden)\n',
                  '- item\n\n  # Hidden\n\n[link](#hidden)\n',
                  '> item\n  # Hidden\n\n[link](#hidden)\n',
                  '- # Hidden\n\n[link](#hidden)\n']
        for text in cases:
            with self.subTest(text=text):
                e = self.assert_outcome(text, 'BLOCKED')
                self.assertFalse(e['paths'][0]['heading_complete'])
                self.assertNotIn('hidden', [a['slug'] for a in e['anchors']])
                self.assertEqual(e['links'][-1]['anchor_outcome'], 'BLOCKED')

    def test_F02_inherited_nested_fences_never_exclude_links_as_supported_code(self):
        exact = '\n- item\n  ```\n  [link](missing)\n  ```\n\n'
        cases = [exact]
        cases += ['- item\n' + ' '*indent + marker + '\n  [link](missing)\n' +
                  ' '*indent + marker + '\n' for indent in (1, 2, 3) for marker in ('```', '~~~')]
        cases += ['- item\nlazy continuation\n  ```\n  [link](missing)\n  ```\n',
                  '> item\nlazy continuation\n  ~~~\n  [link](missing)\n  ~~~\n',
                  '- item\n\n  ```\n  [link](missing)\n  ```\n',
                  '> item\n  ```\n  [link](missing)\n  ```\n']
        for text in cases:
            with self.subTest(text=text):
                # Unchanged historical lines isolate grammar from added EOF whitespace.
                e, checks, outcome = self.scan({'source.md': text}, {'source.md': text})
                self.assertEqual(outcome, 'BLOCKED')
                self.assertEqual(e['paths'][0]['scan_outcome'], 'BLOCKED')
                self.assertFalse(e['paths'][0]['heading_complete'])
                self.assertTrue(any('fence context' in i['reason'] for i in e['issues']))
                self.assertFalse(any(i['outcome'] == 'FAIL' for i in e['issues']))

    def test_F02_supported_top_level_contexts_list_links_and_literal_payloads(self):
        for indent in range(4):
            text = ('Ordinary prose\n' + ' '*indent + '# Visible\n' +
                    '[link](#visible)\n' + ' '*indent + '```\n[excluded](missing)\n' +
                    ' '*indent + '```\n')
            e = self.assert_outcome(text)
            self.assertEqual([a['slug'] for a in e['anchors']], ['visible'])
            self.assertEqual(len(e['links']), 1)
        for text in ('- item\n\n# Visible\n[link](#visible)\n',
                     '- item\n# Visible\n[link](#visible)\n',
                     '- item\n\nNew paragraph\n  # Visible\n[link](#visible)\n',
                     '- item\n\n```\n[excluded](missing)\n```\n',
                     '- [link](target)\n  ordinary [link](target)\n',
                     '> ```same line``` [link](target)\n',
                     'SendEvent(\n  ClientMessage(\n    data = [IconicState(3), 0, 0, 0, 0]\n  )\n)\n',
                     'SendEvent(\n  ClientMessage(\n    data = [\n      (version << 16) | command,\n'
                     '      request_id_low,\n      epoch\n    ]))\n[link](target)\n'):
            self.assert_outcome(text, extra={'target': b'x'})


class FocusedCorrectionsCLI(unittest.TestCase):
    setUp = Contract.setUp
    tearDown = Contract.tearDown
    git = Contract.git
    save_assignment = Contract.save_assignment
    output = Contract.output
    run_cli = Contract.run_cli
    freeze = Contract.freeze
    docs = DocumentationCLI.docs
    add_doc = DocumentationCLI.add_doc
    filesystem = Contract.filesystem

    def test_F01_F02_real_cli_regressions_and_nonmutation(self):
        self.add_doc('correction.md', '')
        cases = [('- [x](missing)\n', 1, 'FAIL'),
                 ('- item\n  # Hidden\n\n[link](#hidden)\n', 2, 'BLOCKED'),
                 ('\n- item\n  ```\n  [link](missing)\n  ```\n\n', 2, 'BLOCKED')]
        for text, code, expected in cases:
            (self.repo / 'correction.md').write_text(text)
            snap, tree = self.freeze()
            before = self.filesystem()
            out, result = self.docs(snap, tree, expected=code, fresh=True)
            self.assertEqual(before, self.filesystem())
            self.assertEqual(result['mechanical_outcome'], expected)
            e = json.loads((out / 'documentation.json').read_text())
            if code == 1:
                self.assertEqual(e['links'][0]['target_outcome'], 'FAIL')
                self.assertEqual(e['counts']['local_links'], 1)
            else:
                entry = next(p for p in e['paths'] if p['path'] == 'correction.md')
                self.assertEqual(entry['scan_outcome'], 'BLOCKED')
                self.assertFalse(entry['heading_complete'])


class CompleteContainerCorrections(unittest.TestCase):
    scan = Documentation.scan
    assert_outcome = Documentation.assert_outcome

    def test_F02_R2_exact_reviewed_reproductions(self):
        cases = ('> > ~~~\n> > ordinary text\n> > ~~~\n',
                 '> - - ~~~\n>     ordinary text\n> - - ~~~\n',
                 '-\n  # Hidden\n\n[link](#hidden)\n')
        for text in cases:
            with self.subTest(text=text):
                e = self.assert_outcome(text, 'BLOCKED')
                self.assertEqual(e['paths'][0]['scan_outcome'], 'BLOCKED')
                self.assertFalse(e['paths'][0]['heading_complete'])
                self.assertNotIn('hidden', [a['slug'] for a in e['anchors']])
        self.assertEqual(e['links'][0]['anchor_outcome'], 'BLOCKED')

    def test_F02_R2_repeated_mixed_fence_prefixes_without_a_depth_limit(self):
        import itertools
        tokens = ('>', '-', '+', '*', '1.', '2)')
        prefixes = [''.join(token+' ' for token in combination)
                    for length in (2, 3) for combination in itertools.product(tokens, repeat=length)]
        prefixes += ['>'*32, '> - 1. > + 2) '*12, '  >\t> -\t1. ']
        for prefix in prefixes:
            for fence in ('~~~', '~~~~lang', '```', '````lang'):
                with self.subTest(prefix=prefix, fence=fence):
                    text = prefix+fence+'\n'+prefix+'ordinary text\n'+prefix+fence+'\n'
                    e, _, outcome = self.scan({'source.md': text}, {'source.md': text})
                    self.assertEqual(outcome, 'BLOCKED')
                    issue = next(i for i in e['issues'] if 'fence context' in i['reason'])
                    self.assertEqual((issue['line'], issue['column']), (1, len(prefix)+1))
                    self.assertFalse(e['paths'][0]['heading_complete'])

    def test_F02_R2_marker_only_and_composed_headings_are_unsupported(self):
        markers = ('-', '+', '*', '1.', '2)', '>', '> >', '> -', '- -', '> 1. -', '1. > -')
        for marker in markers:
            cases = (marker+'\n  # Hidden\n\n[link](#hidden)\n',
                     marker+'\n\n  # Hidden\n\n[link](#hidden)\n',
                     marker+' # Hidden\n\n[link](#hidden)\n')
            for text in cases:
                with self.subTest(marker=marker, text=text):
                    e = self.assert_outcome(text, 'BLOCKED')
                    self.assertFalse(e['paths'][0]['heading_complete'])
                    self.assertNotIn('hidden', [a['slug'] for a in e['anchors']])
                    self.assertEqual(e['links'][0]['anchor_outcome'], 'BLOCKED')

    def test_F02_R2_marker_only_containers_do_not_make_inherited_fences_top_level(self):
        for marker in ('-', '+', '*', '1.', '2)', '>', '> >', '> - -', '1. >'):
            for fence in ('~~~', '```'):
                text = marker+'\n  '+fence+'\n  [uncertain](missing)\n  '+fence+'\n'
                with self.subTest(marker=marker, fence=fence):
                    e = self.assert_outcome(text, 'BLOCKED')
                    self.assertTrue(any('fence context' in i['reason'] for i in e['issues']))
                    self.assertEqual(e['links'], [])

    def test_F02_R2_supported_neighboring_contexts_remain_supported(self):
        for indent in range(4):
            for fence in ('~~~', '```'):
                text = (' '*indent+'# Visible\n[ok](#visible)\n'+' '*indent+fence+'\n'
                        '> > ~~~\n> - - ```\n-\n  # Hidden\n'+' '*indent+fence+'\n')
                e = self.assert_outcome(text)
                self.assertEqual([a['slug'] for a in e['anchors']], ['visible'])
                self.assertEqual(len(e['links']), 1)
        for text in ('> > ordinary [link](target)\n', '> - - ordinary [link](target)\n',
                     '> - - ```same line``` [link](target)\n', '> > - [x](target)\n',
                     '`> > ~~~` and `> - - ~~~`\n', '\\> \\> ~~~\n',
                     '-\\- ~~~\n', '* * *\n  # Visible\n[ok](#visible)\n',
                     '- - -\n  # Visible\n[ok](#visible)\n',
                     '\n---\n  # Visible\n[ok](#visible)\n',
                     '-\n# Visible\n[ok](#visible)\n',
                     '> -\n\nNew paragraph\n  # Visible\n[ok](#visible)\n',
                     '> > ordinary\n\n~~~\n[excluded](missing)\n~~~\n',
                     '## Request\n\nSendEvent(\n  ClientMessage(\n'
                     '    data = [\n      (version << 16) | command,\n      epoch\n    ]))\n'
                     '[ok](target)\n'):
            with self.subTest(text=text):
                self.assert_outcome(text, extra={'target': b'x'})
        # Genuine task-shaped link labels still reach destination validation (F01 CLOSED).
        self.assert_outcome('> > - [x](missing)\n', 'FAIL')
        # R5 I2.5 reserves this exact physical-line-1 delimiter for metadata.
        reserved = self.assert_outcome('---\n  # Visible\n[ok](#visible)\n', 'BLOCKED')
        self.assertEqual(reserved['anchors'], [])
        self.assertEqual(reserved['links'], [])

    def test_F02_R2_uncertain_remainder_and_independent_checks(self):
        for prefix in ('> > ', '> - - ', '1. > - '):
            e, checks, outcome = self.scan({
                'a.md': prefix+'~~~\n[uncertain](absent)\n# Hidden\n',
                'b.md': '[definitive](missing)\n'})
            self.assertEqual(outcome, 'BLOCKED')
            self.assertEqual([x['path'] for x in e['links']], ['b.md'])
            self.assertTrue(any(i['outcome']=='FAIL' and i['path']=='b.md' for i in e['issues']))
            self.assertTrue(any(i['outcome']=='BLOCKED' and i['path']=='a.md' for i in e['issues']))
            self.assertNotIn('hidden', [a['slug'] for a in e['anchors']])


class CompleteContainerCorrectionsCLI(unittest.TestCase):
    setUp = Contract.setUp
    tearDown = Contract.tearDown
    git = Contract.git
    save_assignment = Contract.save_assignment
    output = Contract.output
    run_cli = Contract.run_cli
    freeze = Contract.freeze
    docs = DocumentationCLI.docs
    add_doc = DocumentationCLI.add_doc
    filesystem = Contract.filesystem

    def test_F02_R2_cli_reproductions_and_nonmutation(self):
        self.add_doc('correction.md', '')
        for text in ('> > ~~~\n> > ordinary text\n> > ~~~\n',
                     '> - - ~~~\n>     ordinary text\n> - - ~~~\n',
                     '-\n  # Hidden\n\n[link](#hidden)\n'):
            (self.repo/'correction.md').write_text(text)
            snap, tree = self.freeze()
            before = self.filesystem()
            out, result = self.docs(snap, tree, expected=2, fresh=True)
            self.assertEqual(before, self.filesystem())
            e = json.loads((out/'documentation.json').read_text())
            self.assertEqual(result['mechanical_outcome'], 'BLOCKED')
            entry = next(x for x in e['paths'] if x['path']=='correction.md')
            self.assertEqual(entry['scan_outcome'], 'BLOCKED')
            self.assertFalse(entry['heading_complete'])



class R5Compatibility(unittest.TestCase):
    scan = Documentation.scan
    assert_outcome = Documentation.assert_outcome

    def test_metadata_exact_reservation_coordinates_and_whitespace(self):
        for newline in ("\n", "\r\n"):
            text = newline.join(("---", "name: Demo", "Name: The project's test (v1.0)+/a_b-c; ok",
                                  "---", "[ok](#same-1)", "# Same", "# Same", ""))
            e = self.assert_outcome(text)
            self.assertEqual([(a["line"], a["slug"]) for a in e["anchors"]],
                             [(6, "same"), (7, "same-1")])
            self.assertEqual((e["links"][0]["line"], e["links"][0]["column"]), (5, 1))
        self.assert_outcome("---\n_key-1: _\n---")
        e = self.assert_outcome("---\nname: Demo \n---\n", "FAIL")
        self.assertEqual(e["whitespace"], [
            dict(path="source.md", line=2, column=11, rule="trailing-whitespace")])
        for text in ("---", "---\n---", "---\nname: Value", "---\nname: Value\n ---",
                     "---\nname: Value\n...", "---\na: A\na: B\n---"):
            with self.subTest(text=text):
                self.assert_outcome(text, "BLOCKED")
        for field in ("key:  A", "key:\tA", "key: A\tB", "", " more", "key: é", 'key: "A"',
                      "key: 'A'", "key: A: B", "key: [A]", "key: {A}", "key: |", "key: !A",
                      "key: &A", "key: *A", "%YAML 1.2", "key: '"):
            with self.subTest(field=field):
                e = self.assert_outcome(f"---\n{field}\n---\n# Hidden\n", "BLOCKED")
                self.assertEqual(e["anchors"], [])
                self.assertEqual(e["issues"][0]["line"], 1)
        for text in ("\ufeff---\nkey: value\n---\n", "Prose\n---\n"):
            self.assert_outcome(text, "BLOCKED")

    def test_breaks_require_preceding_inline_content_and_resume(self):
        rows = ("| `cell`<br><br>[last](ok) |\n",
                "> - content<br>[last](ok)\n",
                "\\|<br>[last](ok)\n",
                "`<br>` and \\<br> [last](ok)\n",
                "[first](ok)<br>[last](ok)\n")
        for row in rows:
            with self.subTest(row=row):
                e = self.assert_outcome(row, extra={"ok": b""})
                self.assertEqual(e["links"][-1]["column"], row.index("[last]") + 1)
        e = self.assert_outcome("[first](missing)<br>[middle](ok)<br>[last](absent)\n",
                                "FAIL", {"ok": b""})
        self.assertEqual([link["target_outcome"] for link in e["links"]], ["FAIL", "PASS", "FAIL"])
        e = self.assert_outcome("[angle](<br>)\n", extra={"br": b""})
        self.assertEqual(e["links"][0]["destination"], "br")
        for row in ("<br>", "  <br>", "> - <br>", "|   | <br>", "- [x] <br>", "# A<br>",
                    "> # A<br>", "[a<br>](ok)", "[a](prefix<br>)", "[a]<br>(ok)",
                    "[a](ok)<br>[id]", "[id]: ok<br>", "A<br>[id]: ok",
                    "A<BR>", "A<br/>", "A<br />", "A<br id=x>", "A</br>", "A<!--br-->",
                    "A<a name=x>", "[a&amp;br;](ok)"):
            with self.subTest(row=row):
                self.assert_outcome(row + "\n", "BLOCKED", {"ok": b""})

    def test_multiline_code_shares_exclusions_and_physical_positions(self):
        for newline in ("\n", "\r\n"):
            for run in ("`", "``", "````"):
                other = "`" if len(run) != 1 else "``"
                text = newline.join(("[before](ok) and " + run + " opening",
                                      "[id]: reference-looking " + other,
                                      "hidden [code](absent)<div>",
                                      f"{other} inside {run}<br>[after](ok)", "# Visible", ""))
                e = self.assert_outcome(text, extra={"ok": b""})
                self.assertEqual([(l["line"], l["column"]) for l in e["links"]],
                                 [(1, 1), (4, text.splitlines()[3].index("[after]") + 1)])
                self.assertEqual([a["slug"] for a in e["anchors"]], ["visible"])
        self.assert_outcome("Visible `start\n`[after](ok)\n", extra={"ok": b""})
        self.assert_outcome("Visible `start\nend ` next ``start\nend ``[after](ok)\n",
                            extra={"ok": b""})
        self.assert_outcome("# Top\n\n- Item\n\nNew `start\nend `\n")
        self.assert_outcome("---\nname: Demo\n---\nNew `start\nend `\n")
        self.assert_outcome("~~~\n# Fake\n~~~\nNew `start\nend `\n")
        e = self.assert_outcome("Visible `start\nhidden  \nend `\n", "FAIL")
        self.assertEqual(e["whitespace"][0]["line"], 2)

    def test_multiline_code_boundaries_and_malformed_constructs(self):
        for boundary in ("", "\tindented", "    indented", " \tindented", "# heading",
                         "===", "---", "* * *", "- item", ">", "1)", "00000000001.",
                         "a|b", "<div>", "<mailto:a@b>", "~~~info", "```"):
            with self.subTest(boundary=boundary):
                # A boundary keeps its classification even if it contains the closer.
                tail = f"{boundary} `\n" if boundary.startswith(
                    ("\t", " ", "#", "-", ">", "1", "0", "a", "<", "~")) and boundary != "---" else boundary + "\n"
                e = self.assert_outcome("Open `code\n" + tail + "end ` [unsafe](missing)\n", "BLOCKED")
                self.assertEqual(e["links"], [])
                self.assertFalse(e["paths"][0]["heading_complete"])
        for text in ("Open `unclosed\n", "Open ```code\n```\n[unsafe](missing)\n",
                     "# Head `open\nend `\n", "[label `open\nend `](ok)\n",
                     "[label](angle`\nend`)\n", "| Cell `open\nend `\n",
                     "- List `open\n  end `\n", "> Quote `open\nend `\n",
                     "- List\n\n  Indented `open\nend `\n",
                     "a|b\nOpen `code\nend `\n"):
            with self.subTest(text=text):
                self.assert_outcome(text, "BLOCKED", {"ok": b""})
        for text in ("Open `code\n[id]: outside after failure\n\nend `\n",
                     "[id]: outside before\n\nOpen `code\nend `\n",
                     "Open `code\nend ` [id]: outside after\n",
                     "slot[5]\n\nOpen `code\n\n[slot]: unsupported\n",
                     "[apparent `open\n[id]: outside\nend `]\n"):
            with self.subTest(text=text):
                e = self.assert_outcome(text, "BLOCKED")
                self.assertTrue(any("document-wide protection" in i["reason"] for i in e["issues"]))

    def test_ordered_fence_certifies_complete_payload_and_sibling(self):
        text = ("1. Intro [entry](ok)\n   prose [continue](ok)\n\n"
                "   ````text\n   [hidden](missing)\n\n   [ref]: code\n   # Hidden\n"
                "   ```\n   ~~~~\n   `````\n"
                "12. Sibling\n\n    ~~~info``\n    > # Hidden\n    ~~~~\n"
                "# Visible\n[after](#visible)\n")
        e = self.assert_outcome(text, extra={"ok": b""})
        self.assertEqual([(link["line"], link["destination"]) for link in e["links"]],
                         [(1, "ok"), (2, "ok"), (18, "#visible")])
        self.assertEqual([a["slug"] for a in e["anchors"]], ["visible"])
        self.assert_outcome(text.replace("[after](#visible)", "[after](missing)"), "FAIL", {"ok": b""})
        self.assert_outcome("1. Body\n\n   ~~~\n   # Hidden\n   ~~~\n\n"
                            "Outside `open\nend `\n")
        tab_payload = text.replace("   [hidden]", "   \t[hidden]")
        files = {"source.md": tab_payload, "ok": b""}
        e, _, outcome = self.scan(files, files)
        self.assertEqual(outcome, "PASS", e["issues"])
        e = self.assert_outcome(tab_payload, "FAIL", {"ok": b""})
        self.assertEqual(e["whitespace"][0]["rule"], "space-before-tab")
        self.assert_outcome("999999999. Body\n\n           ~~~\n           ~~~\n")
        self.assert_outcome("1. Body\n\n   ```in`fo```\n")
        self.assert_outcome("1. Body\n\n   ~~~\n   payload \n   ~~~\n", "FAIL")

    def test_ordered_fence_rejects_unproven_owner_payload_or_closer(self):
        for header in ("- Body", "> Body", "1.", "1. > - Body", "1. - Body", "1. # Heading",
                       "1. ~~~", "0. Body", "01. Body", "1234567890. Body", "1) Body",
                       "1.  Body", "1.\tBody", " >\n1. Body", "Prose\n1. Body",
                       "Prose\n---\n1. Body"):
            with self.subTest(header=header):
                e = self.assert_outcome(header + "\n\n   ~~~\n   ~~~\n# Unsafe\n", "BLOCKED")
                self.assertEqual(e["anchors"], [])
        for text in ("1. Body\n   ~~~\n   ~~~\n", "1. Body\n\n  ~~~\n  ~~~\n",
                     "1. Body\n\n    ~~~\n    ~~~\n", "1. Body\n\n  \t~~~\n",
                     "1. Body\n\n   \t~~~\n", "1. Body\nLazy continuation\n\n   ~~~\n",
                     "1. Body\n   - Nested\n\n   ~~~\n", "1. Body\n  Wrong prose\n\n   ~~~\n",
                     "1. Body\n\n   ~~~\n  payload\n   ~~~\n", "1. Body\n\n   ~~~\n  ~~~\n",
                     "1. Body\n\n   ~~~\n    ~~~~\n", "1. Body\n\n   ~~~\n\t~~~\n",
                     "1. Body\n\n   ~~~~\n   ~~~\n   ````\n", "1. Body\n\n   ~~~\n"):
            with self.subTest(text=text):
                e = self.assert_outcome(text + "# Unsafe\n[unsafe](missing)\n", "BLOCKED")
                self.assertEqual(e["links"], [])
                self.assertEqual(e["anchors"], [])
                self.assertFalse(e["paths"][0]["heading_complete"])

    def test_ordered_fence_tab_prefixed_marker_is_literal_payload(self):
        text = ("1. Body\n\n   ~~~\n   \t~~~\n   [fake](missing)\n   ~~~\n"
                "# Visible\n[real](#visible)\n")
        files = {"source.md": text}
        for baseline, expected in ((files, "PASS"), ({}, "FAIL")):
            with self.subTest(expected=expected):
                e, checks, outcome = self.scan(files, baseline)
                self.assertEqual(outcome, expected, e["issues"])
                self.assertTrue(e["paths"][0]["heading_complete"])
                self.assertEqual([a["slug"] for a in e["anchors"]], ["visible"])
                self.assertEqual([(l["line"], l["destination"]) for l in e["links"]], [(8, "#visible")])
                outcomes = {check["id"]: check["outcome"] for check in checks}
                for check_id in ("I2-DOC-SCAN", "I2-DOC-TARGETS", "I2-DOC-ANCHORS"):
                    self.assertEqual(outcomes[check_id], "PASS")
                if expected == "PASS":
                    self.assertEqual(e["whitespace"], [])
                else:
                    self.assertEqual(outcomes["I2-DOC-WHITESPACE"], "FAIL")
                    self.assertEqual(e["whitespace"], [
                        dict(path="source.md", line=4, column=3, rule="space-before-tab")])

    def test_ordered_fence_ascii_space_margin_matrix(self):
        for number in ("1", "12", "123456789"):
            width = len(number) + 2
            margin = " " * width
            for run in ("~~~", "```"):
                opening = f"{number}. Body\n\n{margin}{run}\n"
                # The final closer also exercises a longer run and a tab in its tail.
                ending = f"{margin}[fake](missing)\n{margin}{run + run[0]}\t\n# Visible\n[real](#visible)\n"
                for extra in (0, 1, 2):
                    for tabs in ("\t", "\t\t"):
                        text = opening + margin + " " * extra + tabs + run + "\n" + ending
                        files = {"source.md": text}
                        for added in (False, True):
                            with self.subTest(width=width, run=run, extra=extra, tabs=len(tabs), added=added):
                                baseline = ({"source.md": opening + ending} if added else files)
                                e, checks, outcome = self.scan(files, baseline)
                                self.assertEqual(outcome, "FAIL" if added else "PASS", e["issues"])
                                self.assertTrue(e["paths"][0]["heading_complete"])
                                self.assertEqual([a["slug"] for a in e["anchors"]], ["visible"])
                                self.assertEqual([(l["line"], l["destination"]) for l in e["links"]],
                                                 [(8, "#visible")])
                                results = {check["id"]: check["outcome"] for check in checks}
                                for check_id in ("I2-DOC-SCAN", "I2-DOC-TARGETS", "I2-DOC-ANCHORS"):
                                    self.assertEqual(results[check_id], "PASS")
                                expected_whitespace = [dict(path="source.md", line=4, column=width + extra,
                                                            rule="space-before-tab")] if added else []
                                self.assertEqual(e["whitespace"], expected_whitespace)
                                if added:
                                    self.assertEqual(results["I2-DOC-WHITESPACE"], "FAIL")
                for invalid in (margin[:-1] + run, margin + " " + run, margin[:-1] + "\t" + run):
                    with self.subTest(width=width, run=run, invalid=invalid):
                        files = {"source.md": opening + invalid + "\n" + ending}
                        e, _, outcome = self.scan(files, files)
                        self.assertEqual(outcome, "BLOCKED", e["issues"])
                        self.assertFalse(e["paths"][0]["heading_complete"])
                        self.assertEqual(e["anchors"], [])
                        self.assertEqual(e["links"], [])

    def test_source_lines_dispatch_and_exact_reasons(self):
        raw = "a\r\n\nline\u2028continues\u2029here\r\nlast".encode()
        huge = "9" * 5000
        cases = [
            ("L1", "PASS", "first=1; last=1; total=4; result=in-range"),
            ("L4-L4", "PASS", "first=4; last=4; total=4; result=in-range"),
            ("%4C1%2DL4", "PASS", "first=1; last=4; total=4; result=in-range"),
            ("L2-L3", "PASS", "first=2; last=3; total=4; result=in-range"),
            ("L1-L5", "FAIL", "first=1; last=5; total=4; result=out-of-range"),
            ("L5-L4", "FAIL", "first=5; last=4; total=4; result=reversed"),
            ("L" + huge, "FAIL", f"first={huge}; last={huge}; total=4; result=out-of-range"),
            ("L" + huge + "-L4", "FAIL", f"first={huge}; last=4; total=4; result=reversed"),
        ]
        cases += [(fragment, "BLOCKED", "result=unsupported-fragment")
                  for fragment in ("L0", "L01", "L1-L02", "l1", "L+1", "L-1", "L1-2", "L1-",
                                   "L1-L2-L3", "L1C2", "L%EF%BC%91", "L1%20")]
        for fragment, outcome, suffix in cases:
            with self.subTest(fragment=fragment[:40]):
                e = self.assert_outcome(f"[x](code#{fragment})\n", outcome, {"code": ("100755", raw)})
                link = e["links"][0]
                blob = __import__("hashlib").sha1(b"blob " + str(len(raw)).encode() + b"\0" + raw).hexdigest()
                self.assertEqual(link["reason"], f"Source lines: blob={blob}; {suffix}")
                self.assertEqual((link["target_outcome"], link["anchor_outcome"]), ("PASS", outcome))
                self.assertEqual(e["counts"]["anchors"], 0)
                self.assertEqual(e["counts"]["fragment_links"], 1)
        for raw, cause in ((b"\xff\x00\r", "invalid-utf8"), (b"\0\r", "nul"), (b"a\r", "bare-cr")):
            for frag, suffix in (("L1", "result=unsupported-text; cause=" + cause),
                                 ("L0", "result=unsupported-fragment")):
                e = self.assert_outcome(f"[x](code#{frag})\n", "BLOCKED", {"code": raw})
                self.assertTrue(e["links"][0]["reason"].endswith("; " + suffix))
            self.assert_outcome("[x](code)\n", extra={"code": raw})
        for raw, total in ((b"", 0), (b"a", 1), (b"a\n", 1), (b"a\r\n", 1), (b"a\n\n", 2)):
            e = self.assert_outcome("[x](code#L1)\n", "PASS" if total else "FAIL", {"code": raw})
            self.assertIn(f"total={total};", e["links"][0]["reason"])

    def test_source_line_preconditions_and_mixed_evidence(self):
        e = self.assert_outcome("[x](heading.MD#L1) [external](https://example.invalid/x#L1)\n",
                                "FAIL", {"heading.MD": "# L1\n"})
        self.assertEqual([l["reason"] for l in e["links"]],
                         ["Missing referenced anchor", "External availability disabled"])
        for source in ("![x](code#L1)", "[x](dir/#L1)", "[x](symlink#L1)", "[x](symlink/a#L1)",
                       "[x](../code#L1)", "[x](code#L1%2FL2)", "[x](code#L%2531)"):
            with self.subTest(source=source):
                e = self.assert_outcome(source + "\n", "BLOCKED",
                                        {"code": b"a", "dir/item": b"a", "symlink": ("120000", "dir")})
                self.assertNotIn("Source lines:", e["links"][0]["reason"])
        e = self.assert_outcome("[missing](missing#L1) [reversed](code#L2-L1) [bad](code#L0)\n",
                                "BLOCKED", {"code": b"a"})
        self.assertEqual([(l["target_outcome"], l["anchor_outcome"]) for l in e["links"]],
                         [("FAIL", "BLOCKED"), ("PASS", "FAIL"), ("PASS", "BLOCKED")])


class R5CompatibilityCLI(unittest.TestCase):
    setUp = Contract.setUp
    tearDown = Contract.tearDown
    git = Contract.git
    save_assignment = Contract.save_assignment
    output = Contract.output
    run_cli = Contract.run_cli
    freeze = Contract.freeze
    filesystem = Contract.filesystem
    docs = DocumentationCLI.docs

    def test_source_lines_frozen_blob_shrink_corruption_and_nonmutation(self):
        (self.repo / "inbound.md").write_text("[source](one#L1-L2)\n")
        (self.repo / "one").write_bytes(b"one\r\n\ntwo")
        self.git("add", ".")
        self.git("commit", "-qm", "source fragments fixture")
        self.base = self.git("rev-parse", "HEAD").strip().decode()
        self.a["repository"]["base_commit"] = self.base
        self.a["allowed_changes"] = ["one"]
        self.save_assignment()
        snapshot, tree = self.freeze()
        (self.repo / "one").write_bytes(b"one\n")
        before = self.filesystem()
        out, result = self.docs(snapshot, tree, fresh=True)
        repeated, _ = self.docs(snapshot, tree)
        self.assertEqual(before, self.filesystem())
        evidence = (out / "documentation.json").read_bytes()
        self.assertEqual(evidence, (repeated / "documentation.json").read_bytes())
        e = json.loads(evidence)
        blob = self.git("rev-parse", "HEAD:one").strip().decode()
        self.assertEqual(e["links"][0]["reason"],
                         f"Source lines: blob={blob}; first=1; last=2; total=3; result=in-range")
        self.assertEqual([c["id"] for c in result["checks"]], list(v.DOC_IDS))
        self.assertEqual(e["schema_version"], 1)
        self.assertEqual(e["counts"]["anchors"], 1)  # Only the fixture's spec heading.

        shrunk, shrunk_tree = self.freeze("shrunk")
        out, _ = self.docs(shrunk, shrunk_tree, expected=1)
        e = json.loads((out / "documentation.json").read_bytes())
        self.assertEqual(e["links"][0]["anchor_outcome"], "FAIL")
        self.assertTrue(e["links"][0]["reason"].endswith("total=1; result=out-of-range"))

        for missing in (False, True):
            damaged = self.root / f"damaged-{missing}"
            shutil.copytree(snapshot, damaged)
            retained = damaged / "objects.git" / "objects" / blob[:2] / blob[2:]
            if missing:
                retained.unlink()
            else:
                retained.chmod(0o600)
                retained.write_bytes(b"corrupt")
            out, _ = self.docs(damaged, tree, expected=2)
            e = json.loads((out / "documentation.json").read_bytes())
            self.assertFalse(e["complete"])
            self.assertEqual(e["links"], [])
        self.assertEqual(before, self.filesystem())


class TestInventoryCLI(unittest.TestCase):
    setUp = Contract.setUp
    tearDown = Contract.tearDown
    git = Contract.git
    save_assignment = Contract.save_assignment
    output = Contract.output
    run_cli = Contract.run_cli
    freeze = Contract.freeze
    oracle_tree = Contract.oracle_tree
    filesystem = Contract.filesystem

    ids = ["I2-IDENTITY", "I2-TEST-MATRIX", "I2-TEST-BASELINE", "I2-TEST-CANDIDATE",
           "I2-TEST-LISTING", "I2-TEST-EXECUTION", "I2-TEST-PRESERVATION"]

    @staticmethod
    def target(ident, names):
        return dict(id=ident, complete=True, count=len(names), tests=names)

    def config(self, ident, targets, execution=True):
        argv = ["synthetic-list", " exact argument "]
        run_argv = ["synthetic-run"] if execution else None
        definition = dict(id=ident, list_argv=argv, run_argv=run_argv,
                          listing_only_reason=None if execution else " Listing-only fixture ")
        for endpoint in ("baseline", "candidate"):
            definition[endpoint + "_targets"] = [dict(id=k, empty_reason=None if names else "Intentional empty target")
                                                 for k, names in targets.items()]
        record = dict(id=ident, listing=dict(argv=argv, state="completed", exit_code=0),
                      execution=dict(argv=run_argv, state="completed", exit_code=0) if execution else None,
                      targets=[self.target(k, names) for k, names in targets.items()])
        return definition, record

    def inputs(self, *configs):
        if not hasattr(self, "snapshot"):
            (self.repo / "one").write_bytes(b"candidate\n")
            self.snapshot, self.tree = self.freeze()
            self.assertEqual(self.tree, self.oracle_tree())
        pairs = [self.config(*x) for x in configs] or [self.config("default", {"suite": ["alpha", "beta"]})]
        matrix, records = zip(*pairs)
        self.paths = [self.root / name for name in ("matrix.json", "baseline.json", "candidate.json")]
        return [dict(schema_version=1, configurations=deepcopy(list(matrix))),
                dict(schema_version=1, tree=self.base_tree, configurations=deepcopy(list(records))),
                dict(schema_version=1, tree=self.tree, configurations=deepcopy(list(records)))]

    def invocation(self, tree=None, assignment_path=None):
        return ("--repo", self.repo, "--assignment", assignment_path or self.ap,
                "--snapshot", self.snapshot, "--tree", tree or self.tree,
                "--matrix", self.paths[0], "--baseline-inventory", self.paths[1], "--candidate-inventory", self.paths[2])

    def observe(self, values, expected=0, **kwargs):
        for path, value in zip(self.paths, values):
            path.write_bytes(value if isinstance(value, bytes) else json.dumps(value, ensure_ascii=True).encode())
        out, result = self.run_cli("test-inventory", *self.invocation(), expected=expected, **kwargs)
        evidence = json.loads((out / "test-inventory.json").read_bytes())
        self.assertEqual([x["id"] for x in result["checks"]], self.ids)
        self.assertTrue(all(x["evidence"] == ["test-inventory.json"] and x["reason"] for x in result["checks"]))
        self.assertEqual(evidence["complete"], expected != 2)
        self.assertEqual(evidence["inputs"], dict(zip(("matrix", "baseline_inventory", "candidate_inventory"),
                                                    (hashlib.sha256(x.read_bytes()).hexdigest() for x in self.paths))))
        return out, evidence, [x["outcome"] for x in result["checks"]]

    def test_exact_schema_determinism_reordering_and_additions(self):
        m, b, c = self.inputs(("é", {"z": ["雪"], "a": ["alpha", "é", "e\u0301"]}, True),
                              ("A", {"q": ["alpha"]}, False))
        c["configurations"].reverse()
        c["configurations"][1]["targets"].reverse()
        c["configurations"][1]["targets"][0]["tests"].reverse()
        first, e, outcomes = self.observe((m, b, c), fresh=True)
        second, _, _ = self.observe((m, b, c), fresh=True)
        for name in ("result.json", "test-inventory.json"):
            self.assertEqual((first / name).read_bytes(), (second / name).read_bytes())
        self.assertEqual(outcomes, ["PASS"] * 7)
        self.assertEqual(set(e), {"schema_version", "command", "mission", "baseline", "candidate_tree", "expected_tree",
                                  "complete", "issues", "inputs", "configurations", "commands", "targets",
                                  "comparisons", "differences", "counts"})
        self.assertEqual(e["baseline"], {"commit": self.base, "tree": self.base_tree})
        self.assertEqual(e["candidate_tree"], self.tree)
        self.assertEqual([row["id"] for row in e["configurations"]], ["A", "é"])
        self.assertEqual([(x["endpoint"], x["configuration"], x["kind"]) for x in e["commands"]],
                         [(endpoint, config, kind) for endpoint in ("baseline", "candidate")
                          for config in ("A", "é") for kind in ("listing", "execution")])
        self.assertEqual(e["commands"][1], dict(endpoint="baseline", configuration="A", kind="execution",
                                               argv=None, state=None, exit_code=None, outcome="NOT APPLICABLE",
                                               reason=" Listing-only fixture "))
        self.assertEqual(e["differences"], [])
        self.assertEqual(e["counts"], dict(baseline_tests=5, candidate_tests=5, lost=0, added=0,
                                           compared_targets=3, expected_targets=3))
        m["configurations"][1]["candidate_targets"].append(dict(id="new", empty_reason=None))
        c["configurations"][0]["targets"].append(self.target("new", ["extra", "extra"]))
        _, e, _ = self.observe((m, b, c))
        self.assertEqual(e["comparisons"][0]["baseline_count"], 0)
        self.assertEqual(e["differences"], [dict(configuration="A", target="new", name="extra", lost=0, added=2)])

    def test_equal_counts_qualification_exact_names_and_multiplicity(self):
        m, b, c = self.inputs(("A", {"one": ["Name", "Name", "é"], "two": ["Name"]}, True),
                              ("a", {"one": ["Name"]}, True))
        c["configurations"][0]["targets"][0]["tests"] = ["Name", "name", "e\u0301"]
        c["configurations"][0]["targets"][1] = self.target("two", ["Name", "Name"])
        c["configurations"][1]["targets"][0] = self.target("one", ["Name", "é"])
        _, e, outcomes = self.observe((m, b, c), expected=1)
        self.assertEqual(outcomes, ["PASS"] * 6 + ["FAIL"])
        self.assertEqual(e["differences"], [
            dict(configuration="A", target="one", name="Name", lost=1, added=0),
            dict(configuration="A", target="one", name="e\u0301", lost=0, added=1),
            dict(configuration="A", target="one", name="name", lost=0, added=1),
            dict(configuration="A", target="one", name="é", lost=1, added=0),
            dict(configuration="A", target="two", name="Name", lost=0, added=1),
            dict(configuration="a", target="one", name="é", lost=0, added=1)])
        self.assertEqual((e["comparisons"][0]["baseline_count"], e["comparisons"][0]["candidate_count"]), (3, 3))

    def test_empty_targets_entire_endpoints_and_removed_targets(self):
        m, b, c = self.inputs(("default", {"empty": [], "suite": ["alpha"]}, True))
        _, e, outcomes = self.observe((m, b, c))
        self.assertEqual(outcomes, ["PASS"] * 7)
        self.assertEqual(e["targets"][0]["count"], 0)
        m["configurations"][0]["candidate_targets"].pop(0)
        c["configurations"][0]["targets"].pop(0)
        _, e, outcomes = self.observe((m, b, c), expected=1)
        self.assertEqual(outcomes, ["PASS", "FAIL", "PASS", "PASS", "PASS", "PASS", "FAIL"])
        self.assertEqual(e["comparisons"][0], dict(configuration="default", target="empty", baseline_count=0,
                                                 candidate_count=0, lost_count=0, added_count=0,
                                                 outcome="FAIL", reason="Baseline target removed"))
        self.assertEqual(e["differences"], [])
        self.assertEqual(len(e["targets"]), 3)
        incomplete = deepcopy(b)
        incomplete["configurations"][0]["targets"][0]["complete"] = False
        _, e, outcomes = self.observe((m, incomplete, c), expected=2)
        self.assertEqual(outcomes[1], "FAIL")
        self.assertEqual(outcomes[-1], "BLOCKED")
        self.assertIsNone(e["comparisons"][0]["candidate_count"])
        m, b, c = self.inputs(("default", {"empty": [], "suite": ["alpha"]}, True))
        m["configurations"][0]["candidate_targets"][0]["empty_reason"] = None
        _, e, _ = self.observe((m, b, c), expected=2)
        self.assertEqual(e["comparisons"][0]["candidate_count"], None)
        m, b, c = self.inputs(("default", {"empty": []}, True))
        _, e, outcomes = self.observe((m, b, c), expected=2)
        self.assertEqual(outcomes[2:4], ["BLOCKED", "BLOCKED"])
        self.assertEqual(e["counts"]["expected_targets"], 1)
        self.assertEqual(e["counts"]["compared_targets"], 1)

    def test_matrix_strict_types_fields_unique_and_applicability(self):
        m, b, c = self.inputs()
        for key, value in (("list_argv", []), ("list_argv", None), ("list_argv", "list"),
                           ("list_argv", [""]), ("list_argv", ["\u0085command"]), ("list_argv", ["\ud800"]),
                           ("list_argv", ["   "]), ("run_argv", []), ("run_argv", None),
                           ("listing_only_reason", "incorrect"), ("baseline_targets", []), ("candidate_targets", []),
                           ("id", " default"), ("id", 1), ("unexpected", None)):
            with self.subTest(key=key, value=ascii(value)):
                wrong = deepcopy(m)
                wrong["configurations"][0][key] = value
                _, e, outcomes = self.observe((wrong, b, c), expected=2)
                self.assertEqual(outcomes, ["PASS"] + ["BLOCKED"] * 6)
                self.assertEqual(e["commands"], [])
        for wrong in (dict(schema_version=1, configurations=[]), dict(m, schema_version=True),
                      dict(m, configurations=m["configurations"] * 2),
                      b'{"schema_version":1,"schema_version":1,"configurations":[]}', b'\xff'):
            with self.subTest(wrong=wrong):
                _, e, _ = self.observe((wrong, b, c), expected=2)
                self.assertEqual(e["configurations"], [])
        for empty_reason in ("", " ", 2, "\udfff", "\n"):
            wrong = deepcopy(m)
            wrong["configurations"][0]["candidate_targets"][0]["empty_reason"] = empty_reason
            self.observe((wrong, b, c), expected=2)
        wrong = deepcopy(m)
        wrong["configurations"][0]["baseline_targets"] *= 2
        self.observe((wrong, b, c), expected=2)

    def test_endpoint_schema_missing_duplicate_extra_and_partial_pairs(self):
        m, b, c = self.inputs(("default", {"pair": ["keep"], "test": ["lost"]}, True),
                              ("other", {"suite": ["old"]}, True))
        c["configurations"][0]["targets"][1]["tests"] = ["new"]
        for defect in ("missing", "duplicate", "extra", "invalid-shape"):
            for level in ("configurations", "targets"):
                with self.subTest(defect=defect, level=level):
                    wrong = deepcopy(c)
                    current = wrong if level == "configurations" else wrong["configurations"][1]
                    exemplar = current[level][-1]
                    if defect == "missing":
                        current[level].pop()
                    elif defect == "duplicate":
                        current[level].append(exemplar)
                    elif defect == "extra":
                        current[level].append(dict(exemplar, id="extra"))
                    else:
                        current[level] = {}
                    _, e, outcomes = self.observe((m, b, wrong), expected=2)
                    self.assertEqual(outcomes[3], "BLOCKED")
                    self.assertEqual(outcomes[-1], "BLOCKED")
                    if (defect, level) != ("invalid-shape", "configurations"):
                        self.assertEqual(e["counts"]["lost"], 1)
                    self.assertIsNone(next((row["candidate_count"] for row in e["comparisons"]
                                            if row["outcome"] == "BLOCKED"), None))
        for wrong in (dict(c, tree=self.base_tree), dict(c, tree=self.tree[:8]), dict(c, schema_version=True),
                      dict(c, unknown=True), b'{"tree":', b'{"outer":{"unknown":1,"unknown":2}}'):
            _, e, _ = self.observe((m, b, wrong), expected=2)
            self.assertTrue(all(row["argv"] is None for row in e["commands"] if row["endpoint"] == "candidate"))
        for field, invalid in (("complete", False), ("complete", 1), ("count", -1), ("count", True), ("count", 2),
                               ("count", 1.0), ("tests", "new"), ("tests", [1]), ("tests", ["new "]),
                               ("tests", ["\ud800"]), ("tests", ["\x00"]), ("tests", ["\u0081"]),
                               ("tests", [""]), ("tests", []), ("unknown", 1)):
            with self.subTest(field=field, invalid=ascii(invalid)):
                wrong = deepcopy(c)
                wrong["configurations"][0]["targets"][1][field] = invalid
                _, e, _ = self.observe((m, b, wrong), expected=2)
                self.assertEqual(e["comparisons"][1]["outcome"], "BLOCKED")
                self.assertIsNone(e["comparisons"][1]["added_count"])
                self.assertEqual(e["counts"]["compared_targets"], 2)

    def test_command_classification_and_mixed_precedence(self):
        m, b, c = self.inputs(("default", {"suite": ["old"]}, True), ("other", {"suite": ["stay"]}, True))
        b["configurations"][0]["listing"]["exit_code"] = -9
        c["configurations"][0]["listing"].update(state="not_run", exit_code=None)
        b["configurations"][1]["execution"]["exit_code"] = 17
        c["configurations"][1]["execution"].update(state="unavailable", exit_code=None)
        _, e, outcomes = self.observe((m, b, c), expected=2)
        self.assertEqual(outcomes, ["PASS", "PASS"] + ["BLOCKED"] * 5)
        self.assertEqual([x["outcome"] for x in e["commands"]],
                         ["FAIL", "PASS", "PASS", "FAIL", "NOT RUN", "PASS", "PASS", "BLOCKED"])
        self.assertFalse(e["targets"][0]["complete"])
        self.assertEqual(e["targets"][0]["count"], 1)
        self.assertIsNone(e["comparisons"][0]["baseline_count"])
        self.assertEqual(e["comparisons"][1]["outcome"], "PASS")
        for cid, recorded in (("I2-TEST-LISTING", {"FAIL", "NOT RUN"}),
                              ("I2-TEST-EXECUTION", {"FAIL", "BLOCKED"})):
            self.assertEqual({x["outcome"] for x in e["issues"] if x["check_id"] == cid}, recorded)
            result = json.loads((self.root / ("out-" + str(self.serial)) / "result.json").read_bytes())
            self.assertEqual(next(x["reason"] for x in result["checks"] if x["id"] == cid),
                             "1 blocked/unperformed and 1 failed items")
        m, b, c = self.inputs()
        b["configurations"][0]["listing"]["exit_code"] = 3
        _, e, outcomes = self.observe((m, b, c), expected=2)
        self.assertEqual(outcomes[4], "FAIL")
        self.assertEqual(e["counts"]["compared_targets"], 0)
        m, b, c = self.inputs()
        b["configurations"][0]["execution"]["exit_code"] = -3
        _, e, outcomes = self.observe((m, b, c), expected=1)
        self.assertEqual(outcomes, ["PASS"] * 5 + ["FAIL", "PASS"])
        self.assertEqual(e["counts"]["compared_targets"], 1)
        c["configurations"][0]["targets"] = []
        _, e, outcomes = self.observe((m, b, c), expected=2)
        self.assertEqual(outcomes[5], "FAIL")
        self.assertEqual(outcomes[-1], "BLOCKED")

    def test_invalid_commands_and_explicit_listing_only(self):
        m, b, c = self.inputs()
        for field, value in (("argv", ["different"]), ("argv", None), ("argv", []), ("exit_code", True),
                             ("exit_code", None), ("exit_code", 0.0), ("state", "Completed"),
                             ("state", "not_run"), ("state", "unavailable"), ("extra", None)):
            with self.subTest(field=field, value=value):
                wrong = deepcopy(c)
                wrong["configurations"][0]["execution"][field] = value
                _, e, outcomes = self.observe((m, b, wrong), expected=2)
                self.assertEqual(outcomes[5:], ["BLOCKED", "PASS"])
                command = e["commands"][-1]
                self.assertEqual([command[k] for k in ("argv", "state", "exit_code")], [None] * 3)
        m, b, c = self.inputs(("default", {"suite": ["listed"]}, False))
        _, e, outcomes = self.observe((m, b, c))
        self.assertEqual(outcomes[5], "NOT APPLICABLE")
        self.assertEqual(e["commands"][3]["reason"], " Listing-only fixture ")
        c["configurations"][0].pop("execution")
        _, _, outcomes = self.observe((m, b, c), expected=2)
        self.assertEqual(outcomes[5], "BLOCKED")
        c["configurations"][0]["execution"] = dict(argv=["synthetic-run"], state="completed", exit_code=0)
        _, _, outcomes = self.observe((m, b, c), expected=2)
        self.assertEqual(outcomes[5], "BLOCKED")
        for reason in (None, "", " ", "\x00", "\ud800"):
            m["configurations"][0]["listing_only_reason"] = reason
            self.observe((m, b, c), expected=2)

    def test_evidence_missing_or_inconsistent_fails_closed(self):
        out, e, _ = self.observe(self.inputs())
        checks = json.loads((out / "result.json").read_bytes())["checks"]
        self.assertEqual(v.reduce_test_inventory(checks, e), "PASS")
        self.assertEqual(v.reduce_test_inventory(checks[:-1], e), "BLOCKED")
        self.assertEqual(v.reduce_test_inventory(checks[::-1], e), "BLOCKED")
        self.assertEqual(v.reduce_test_inventory(checks, e, evidence_present=False), "BLOCKED")
        for key in ("inputs", "commands", "comparisons", "targets", "counts"):
            with self.subTest(key=key):
                invalid = deepcopy(e)
                del invalid[key]
                self.assertEqual(v.reduce_test_inventory(checks, invalid), "BLOCKED")
        for invalid in (dict(e, commands=[]), dict(e, complete=False), dict(e, comparisons=[]),
                        dict(e, counts=dict(e["counts"], compared_targets=True)),
                        dict(e, differences=[dict(configuration="default", target="suite", name="alpha", added=1, lost=1)])):
            self.assertEqual(v.reduce_test_inventory(checks, invalid), "BLOCKED")

    def test_frozen_identity_input_hashes_nonexecution_and_nonmutation(self):
        m, b, c = self.inputs()
        sentinel = self.root / "command-executed"
        argv = [sys.executable, "-c", f"open({str(sentinel)!r}, 'w').close()"]
        m["configurations"][0]["list_argv"] = argv
        b["configurations"][0]["listing"]["argv"] = argv
        c["configurations"][0]["listing"]["argv"] = argv
        # Live changes after freeze must not affect the frozen identity.
        (self.repo / "one").write_bytes(b"live drift\n")
        before = self.filesystem()
        self.observe((m, b, c), fresh=True)
        tracked_inputs = [self.ap, *self.paths, *(p for p in self.snapshot.rglob("*") if p.is_file())]
        input_before = {p: p.read_bytes() for p in tracked_inputs}
        for tree in ("f" * 40, self.base_tree, self.tree[:10]):
            out, result = self.run_cli("test-inventory", *self.invocation(tree=tree), expected=2)
            e = json.loads((out / "test-inventory.json").read_bytes())
            self.assertIsNone(e["candidate_tree"])
            self.assertEqual(e["baseline"], None if len(tree) != 40 else dict(commit=self.base, tree=self.base_tree))
            self.assertEqual(e["configurations"], [])
            self.assertEqual(result["checks"][0]["outcome"], "FAIL" if len(tree) == 40 else "BLOCKED")
        bad_assignment = self.root / "other-assignment.json"
        bad_assignment.write_text(json.dumps(dict(self.a, required_changes=["gone"])))
        out, result = self.run_cli("test-inventory", *self.invocation(assignment_path=bad_assignment), expected=2)
        self.assertEqual(result["checks"][0]["outcome"], "FAIL")
        self.assertEqual(before, self.filesystem())
        self.assertEqual(input_before, {p: p.read_bytes() for p in tracked_inputs})
        self.assertFalse(sentinel.exists())

    def test_unavailable_inputs_unsafe_outputs_and_interrupted_evidence_write(self):
        first, _, _ = self.observe(self.inputs())
        self.paths[2].unlink()
        self.paths[2].symlink_to(self.paths[1])
        out, _ = self.run_cli("test-inventory", *self.invocation(), expected=2)
        e = json.loads((out / "test-inventory.json").read_bytes())
        self.assertIsNone(e["inputs"]["candidate_inventory"])
        self.assertEqual(e["counts"]["baseline_tests"], 2)
        self.assertTrue(all(row["outcome"] == "BLOCKED" for row in e["commands"] if row["endpoint"] == "candidate"))
        self.paths[2].unlink()
        out, _ = self.run_cli("test-inventory", *self.invocation(), expected=2)
        self.assertIsNone(json.loads((out / "test-inventory.json").read_bytes())["inputs"]["candidate_inventory"])
        before = self.filesystem()
        evidence_before = (first / "test-inventory.json").read_bytes()
        for unsafe in (first, self.paths[0], self.repo / "unsafe", self.snapshot / "unsafe"):
            self.run_cli("test-inventory", *self.invocation(), out=unsafe, expected=2)
        alias = self.root / "snap-alias"
        alias.symlink_to(self.snapshot, target_is_directory=True)
        self.run_cli("test-inventory", *self.invocation(), out=alias / "unsafe", expected=2)
        self.assertFalse((self.repo / "unsafe").exists())
        self.assertFalse((self.snapshot / "unsafe").exists())
        self.assertEqual((first / "test-inventory.json").read_bytes(), evidence_before)
        with patch.object(v, "write", side_effect=OSError("injected evidence write failure")):
            out, result = self.run_cli("test-inventory", *self.invocation(), expected=2)
            self.assertFalse((out / "result.json").exists())
            self.assertEqual(result["mechanical_outcome"], "BLOCKED")
        self.assertEqual(before, self.filesystem())

    def test_rejects_inapplicability_in_required_non_execution_categories(self):
        out, evidence, _ = self.observe(self.inputs())
        checks = json.loads((out / "result.json").read_bytes())["checks"]
        self.assertEqual(v.reduce_test_inventory(checks, evidence), "PASS")
        for cid in self.ids:
            if cid == "I2-TEST-EXECUTION":
                continue
            with self.subTest(category=cid):
                invalid = deepcopy(evidence)
                v.inventory_issue(invalid, cid, "NOT APPLICABLE", "Baseline was never examined")
                self.assertEqual(v.reduce_test_inventory(checks, invalid), "BLOCKED")

    def test_execution_applicability_issues_must_match_exactly_one_valid_row(self):
        out, evidence, _ = self.observe(self.inputs(("listing", {"suite": ["one"]}, False),
                                                    ("required", {"suite": ["two"]}, True)))
        checks = json.loads((out / "result.json").read_bytes())["checks"]
        self.assertEqual(v.reduce_test_inventory(checks, evidence), "PASS")
        self.assertEqual(checks[5]["outcome"], "PASS")
        legitimate = next(row for row in evidence["issues"] if row["endpoint"] == "baseline")
        for overrides in ({}, {"configuration": "required"}, {"configuration": "unknown"},
                          {"configuration": None}, {"endpoint": None},
                          {"reason": "Different reason"}, {"target": "suite"}):
            with self.subTest(issue=overrides):
                invalid = deepcopy(evidence)
                invalid["issues"].append(dict(legitimate, **overrides))
                self.assertEqual(v.reduce_test_inventory(checks, invalid), "BLOCKED")
        invalid = deepcopy(evidence)
        invalid["issues"].remove(legitimate)
        self.assertEqual(v.reduce_test_inventory(checks, invalid), "BLOCKED")
        invalid = deepcopy(evidence)
        required_command = next(row for row in invalid["commands"] if row["kind"] == "execution" and
                                row["configuration"] == "required" and row["endpoint"] == "baseline")
        required_command.update(argv=None, state=None, exit_code=None, outcome="NOT APPLICABLE",
                                reason=legitimate["reason"])
        invalid["issues"].append(dict(legitimate, configuration="required"))
        self.assertEqual(v.reduce_test_inventory(checks, invalid), "BLOCKED")

    def test_valid_listing_only_and_mixed_failure_blocker(self):
        out, evidence, outcomes = self.observe(self.inputs(("listing", {"suite": ["one"]}, False)))
        checks = json.loads((out / "result.json").read_bytes())["checks"]
        self.assertEqual(outcomes[5], "NOT APPLICABLE")
        self.assertEqual(v.reduce_test_inventory(checks, evidence), "PASS")
        self.assertEqual([row["endpoint"] for row in evidence["issues"]], ["baseline", "candidate"])

        matrix, baseline, candidate = self.inputs(("listing", {"suite": ["one"]}, False),
                                                   ("required", {"suite": ["two"]}, True))
        baseline["configurations"][1]["execution"]["exit_code"] = 7
        candidate["configurations"][1]["execution"].update(state="unavailable", exit_code=None)
        out, evidence, outcomes = self.observe((matrix, baseline, candidate), expected=2)
        checks = json.loads((out / "result.json").read_bytes())["checks"]
        v.validate_inventory_evidence(evidence)
        self.assertEqual(outcomes[5], "BLOCKED")
        self.assertEqual(checks[5]["reason"], "1 blocked/unperformed and 1 failed items")
        self.assertEqual([row["outcome"] for row in evidence["issues"]],
                         ["NOT APPLICABLE", "FAIL", "NOT APPLICABLE", "BLOCKED"])
        self.assertEqual(v.reduce_test_inventory(checks, evidence), "BLOCKED")


class HandoffCLI(unittest.TestCase):
    git = Contract.git
    output = Contract.output
    run_cli = Contract.run_cli
    save_assignment = Contract.save_assignment
    freeze = Contract.freeze
    oracle_tree = Contract.oracle_tree
    filesystem = Contract.filesystem
    target = staticmethod(TestInventoryCLI.target)
    config = TestInventoryCLI.config
    inputs = TestInventoryCLI.inputs
    inventory_invocation = TestInventoryCLI.invocation

    def setUp(self):
        Contract.setUp(self)
        self.addCleanup(self.tmp.cleanup)
        self.source = self.root / "verify.py"
        shutil.copyfile(SCRIPT, self.source)
        self.record = self.root / "record.json"
        self.descriptor = dict(
            schema_version=1, copy_authorized=True, pending=["Independent review pending"],
            actor=dict(id="Fixture", role="implementer", overlap="Also local verifier", risk="High",
                       context="Synthetic assignment and local provenance checks"),
            results=[], references=[], review=dict(anchor=None, delta=None, observations=[]),
            observations=[dict(kind="owner-decision", statement="Fixture reports approval", reference=None)],
            next_gate="Independent review of exact candidate",
            git_state=dict(branch="mission", head=self.base, index="Pinned fixture index",
                           worktree="Recorded fixture candidate", publication_authority="None assigned",
                           publication_result="No publication observed"),
        )

    @staticmethod
    def dump(path, value):
        path.write_text(json.dumps(value), encoding="utf-8")

    @staticmethod
    def read(path):
        return json.loads(path.read_bytes())

    def candidate(self):
        (self.repo / "one").write_bytes(b"candidate\n")
        (self.repo / "new").write_bytes(b"new\n")
        self.snapshot, self.tree = self.freeze()
        self.assertEqual(self.tree, self.oracle_tree())

    def result(self, directory, command, identity, **overrides):
        raw = self.read(directory / "result.json")
        if raw["verifier"] is None:
            raw = self.read(self.snapshot / "result.json")
        row = dict(id=identity, command=command, directory=str(directory),
                   verifier_tree=raw["verifier"]["source_tree"], from_tree=None,
                   inventory_inputs=None, legacy_patch_binding=None, invocation=None,
                   transfer="retain", disclose_path=False)
        row.update(overrides)
        self.descriptor["results"].append(row)
        return row

    def ref(self, identity, path, **overrides):
        row = dict(id=identity, path=str(path), kind="file", required=True, transfer="retain", disclose_path=False)
        row.update(overrides)
        self.descriptor["references"].append(row)
        return row

    def topology(self):
        # Observe real mount IDs and real file descriptors. Replace only the
        # managed runner's enclosing mount presentation for fixture injection.
        table = v.mount_table()
        fd = os.open(self.root, os.O_PATH | os.O_DIRECTORY)
        try:
            mid, device, _, _ = v.descriptor_identity(fd)
        finally:
            os.close(fd)
        _, _, _, point, _, _ = table[mid]
        removed = {m for m, row in table.items() if row[1] == device and m != mid}
        parent = table[mid][0]
        while parent in removed:
            parent = table[parent][0]
        for old in removed:
            del table[old]
        table[mid] = (parent, device, Path("/"), point, "tmpfs", True)
        return table

    def invoke(self, expected=0, *, out=None, topology=None, sealed=True, rewrite=True, fresh=False):
        if rewrite:
            self.dump(self.record, self.descriptor)
        out = out or self.output()
        args = ["handoff", "--repo", str(self.repo), "--assignment", str(self.ap),
                "--snapshot", str(self.snapshot), "--tree", self.tree, "--record", str(self.record), "--out", str(out)]
        actual = topology if topology is not None else self.topology()
        if fresh:
            driver = (
                "from pathlib import PosixPath; import runpy,sys; "
                "source=sys.argv.pop(1); ns=runpy.run_path(source); "
                "ns['execute_handoff'].__globals__['mount_table']=lambda: " + repr(actual) + "; "
                "sys.exit(ns['main']())"
            )
            proc = subprocess.run([sys.executable, "-B", "-c", driver, str(self.source), *args], capture_output=True)
            ret, stdout = proc.returncode, proc.stdout.decode()
            self.assertEqual(proc.stderr, b"")
        else:
            buffer = io.StringIO()
            with (patch.object(v, "__file__", str(self.source)), patch.object(v, "mount_table", **(
                    {"side_effect": actual} if callable(actual) else {"return_value": actual})),
                  contextlib.redirect_stdout(buffer)):
                ret = v.execute(v.parser().parse_args(args))
            stdout = buffer.getvalue()
        payload = json.loads(stdout)
        self.assertEqual(ret, expected, payload)
        self.assertEqual(payload["mechanical_outcome"], {0: "PASS", 1: "FAIL", 2: "BLOCKED"}[expected])
        if sealed:
            self.assertEqual(payload["result"], str(out / "result.json"))
            self.assertEqual(stat.S_IMODE(out.stat().st_mode), 0o700)
            self.assertEqual({p.name for p in out.iterdir()}, {"handoff.txt", "handoff.json", "result.json"})
            for p in out.iterdir():
                self.assertEqual(stat.S_IMODE(p.stat().st_mode), 0o600)
            return self.read(out / "handoff.json"), (out / "handoff.txt").read_text()
        self.assertNotIn("result", payload)
        self.assertFalse((out / "result.json").exists())
        return payload

    def i1_retained(self, command, **kwargs):
        return self.run_cli(command, "--snapshot", self.snapshot, "--tree", self.tree, **kwargs)

    def endpoints(self, source, tree, *, patch_path=None, expected=0):
        args = ("--from", source, "--from-tree", tree, "--to", self.snapshot, "--to-tree", self.tree)
        command = "diff" if patch_path is None else "replay"
        if patch_path is not None:
            args += ("--patch", patch_path)
        return self.run_cli(command, *args, expected=expected)

    def prior(self):
        before = deepcopy(self.a)
        self.a.update(mission="SYNTHETIC-PRIOR", specification=dict(path="spec.md", revision="prior"),
                      allowed_changes=["one"])
        self.save_assignment()
        (self.repo / "one").write_bytes(b"prior\n")
        prior, tree = self.freeze()
        prior_assignment = self.root / "prior-assignment.json"
        self.dump(prior_assignment, self.a)
        self.a = before
        self.save_assignment()
        self.candidate()
        review = self.root / "private review.md"
        review.write_text("Synthetic independent review with a deliberately open finding.\n")
        self.ref("old-snapshot", prior, kind="directory")
        self.ref("old-assignment", prior_assignment)
        self.ref("old-review", review, transfer="on-request")
        self.descriptor["review"]["anchor"] = dict(
            tree=tree, mission="SYNTHETIC-PRIOR", specification=dict(path="spec.md", revision="prior"),
            snapshot="old-snapshot", record="old-review", assignment_ref="old-assignment",
            findings=[dict(id="F-1", severity="High", status="open", statement="Retained open finding")])
        self.descriptor["review"]["observations"].append(
            dict(finding_id="F-1", statement="Author reports a correction", reference=None))
        diff, raw = self.endpoints(prior, tree)
        patch_path = diff / "candidate.patch"
        self.ref("delta-patch", patch_path)
        self.result(diff, "diff", "delta", from_tree=tree)
        self.descriptor["review"]["delta"] = dict(result_id="delta", patch_ref="delta-patch")
        return prior, prior_assignment, diff, raw

    def docs(self, expected=0, tree=None):
        return self.run_cli("docs", "--repo", self.repo, "--assignment", self.ap,
                            "--snapshot", self.snapshot, "--tree", tree or self.tree, expected=expected)

    def inventory(self, values, expected=0):
        for path, value in zip(self.paths, values):
            if path.exists():
                path.unlink()
            if value is not None:
                self.dump(path, value)
        directory, _ = self.run_cli("test-inventory", *self.inventory_invocation(), expected=expected)
        expected_inputs = dict(zip(("matrix", "baseline_inventory", "candidate_inventory"),
                                   (hashlib.sha256(path.read_bytes()).hexdigest() if value is not None else None
                                    for path, value in zip(self.paths, values))))
        return directory, expected_inputs

    def test_I3_help_distinct(self):
        p = subprocess.run([sys.executable, "-B", str(SCRIPT), "handoff", "--help"], capture_output=True)
        self.assertEqual(p.returncode, 0, p.stderr)
        for option in (b"--repo", b"--assignment", b"--snapshot", b"--tree", b"--record", b"--out"):
            self.assertIn(option, p.stdout)

    def test_I3_T01_T05_T08_initial_and_all_pass_profiles(self):
        base, _ = self.freeze()
        self.candidate()
        inputs = self.inputs()
        expected_tree = self.oracle_tree()
        self.result(self.snapshot, "freeze", "freeze")
        for command in ("scope", "validate"):
            self.result(self.i1_retained(command)[0], command, command)
        diff, _ = self.endpoints(base, self.base_tree)
        self.result(diff, "diff", "diff", from_tree=self.base_tree)
        replay, _ = self.endpoints(base, self.base_tree, patch_path=diff / "candidate.patch")
        self.result(replay, "replay", "replay", from_tree=self.base_tree)
        self.result(self.docs()[0], "docs", "docs")
        inv, digests = self.inventory(inputs)
        self.result(inv, "test-inventory", "inventory", inventory_inputs=digests)
        protected = [self.repo, self.snapshot, *[Path(r["directory"]) for r in self.descriptor["results"]]]
        self.dump(self.record, self.descriptor)

        def before_after():
            paths = {p for root in set(protected) for p in root.rglob("*")}
            paths.update((self.ap, self.record, self.source, *self.paths))
            return {p: (p.stat().st_mode, hashlib.sha256(p.read_bytes()).hexdigest() if p.is_file() else None)
                    for p in paths}

        before = before_after()
        real_git = v.git

        def read_only_git(root, *argv, **kwargs):
            self.assertIn(argv[0], {"rev-parse", "config", "cat-file", "ls-tree"})
            return real_git(root, *argv, **kwargs)

        first = self.output()
        with patch.object(v, "git", side_effect=read_only_git):
            data, text = self.invoke(out=first, rewrite=False)
            retained_output = self.output()
            first.rename(retained_output)
            self.invoke(out=first, rewrite=False)
        self.assertEqual(before, before_after())
        for name in ("handoff.json", "handoff.txt", "result.json"):
            self.assertEqual((retained_output / name).read_bytes(), (first / name).read_bytes())
        self.assertEqual(data["candidate_tree"], expected_tree)
        rows = data["results"]
        self.assertEqual([(c["path"], c["classification"], c["new_mode"], c["new_blob"]) for c in data["changed_paths"]],
                         [(name, change, "100644", self.git("hash-object", str(self.repo / name)).strip().decode())
                          for name, change in (("new", "add"), ("one", "modify"))])
        self.assertEqual([r["binding"] for r in rows], ["bound"] * 7)
        for row in rows:
            self.assertEqual(set(row), {
                "id", "command", "directory", "verifier_tree", "from_tree", "inventory_inputs",
                "legacy_patch_binding", "invocation", "transfer", "disclose_path", "binding", "recorded_outcome",
                "checks", "issue_counts", "issue_counts_by_check", "issue_counts_partial", "companion",
                "patch_blob", "reason",
            })
        self.assertIn("Fixture reports owner-decision", text)
        self.assertIn("UPLOAD — none required", text)
        self.assertNotIn(str(self.root), text)

    def test_I3_T02_T10_F01_F04_prior_and_patch(self):
        prior, assignment_path, diff, raw = self.prior()
        patch_path = diff / "candidate.patch"
        blob = self.git("hash-object", str(patch_path)).strip().decode()
        self.assertEqual(raw["patch_blob"], blob)
        common = {"schema_version", "command", "mission", "derived", "verifier", "baseline", "candidate_tree",
                  "checks", "mechanical_outcome", "evidence", "limitations", "from_tree", "to_tree"}
        self.assertEqual(set(raw), common | {"patch_blob"})
        legacy = {k: raw[k] for k in common}
        self.assertEqual(set(legacy), common)  # Exact legacy reader rejects the additive modern field.
        self.assertEqual({k: raw[k] for k in common}, legacy)  # Existing common-projection reader.
        data, text = self.invoke(fresh=True)
        self.assertEqual(data["delta_binding"], dict(result_id="delta", patch_ref="delta-patch",
            expected_blob=blob, observed_blob=blob, source="producer", outcome="PASS",
            reason="Authorized patch matches recorded applied bytes and endpoints"))
        self.assertIn("F-1 (High, open)", text)
        self.assertNotIn("private review.md", text)
        self.assertIn("prior snapshot", text)
        tree = self.descriptor["review"]["anchor"]["tree"]
        re_dir, replay = self.endpoints(prior, tree, patch_path=patch_path)
        self.assertEqual(replay["patch_blob"], blob)
        self.descriptor["results"].clear()
        selected = self.result(re_dir, "replay", "delta", from_tree=tree)
        self.invoke()
        other = diff / "other.patch"
        other.write_bytes(patch_path.read_bytes())
        self.descriptor["references"][-1]["path"] = str(other)
        h, _ = self.invoke(2)
        self.assertEqual(h["delta_binding"]["outcome"], "BLOCKED")
        self.descriptor["references"][-1]["path"] = str(patch_path)
        original = patch_path.read_bytes()
        patch_path.write_bytes(b"wrong bytes")
        h, _ = self.invoke(2)
        self.assertEqual(h["delta_binding"]["observed_blob"], self.git("hash-object", str(patch_path)).strip().decode())
        self.assertEqual(h["results"][0]["recorded_outcome"], "PASS")
        patch_path.write_bytes(original)
        self.descriptor["results"].clear()
        self.dump(diff / "result.json", legacy)
        selected = self.result(diff, "diff", "delta", from_tree=tree)
        h, _ = self.invoke(2)
        self.assertEqual(h["results"][0]["binding"], "bound")
        evidence = self.root / "legacy bytes record"
        evidence.write_text("Synthetic production-time observation of the exact buffer.\n")
        self.ref("historic", evidence)
        self.descriptor["observations"].append(dict(kind="local", reference="historic",
            statement="Fixture supplier inspected the production byte identity for the selected diff"))
        selected["legacy_patch_binding"] = dict(record_ref="historic", source_kind="production", actor="Fixture",
                                               command="diff", from_tree=tree, to_tree=self.tree, patch_blob=blob)
        self.assertEqual(self.invoke()[0]["delta_binding"]["source"], "legacy")
        selected["legacy_patch_binding"]["to_tree"] = self.base_tree
        self.invoke(2)
        selected["legacy_patch_binding"]["to_tree"] = self.tree
        before = self.read(assignment_path)
        for altered in (dict(before, allowed_changes=[]),
                        dict(before, repository=dict(before["repository"], base_commit="d" * 40)),
                        dict(before, repository=dict(before["repository"], origin_url="different"))):
            self.dump(assignment_path, altered)
            self.invoke(2)
        self.dump(assignment_path, before)
        self.descriptor["review"]["anchor"]["tree"] = self.base_tree
        self.invoke(2)
        self.descriptor["review"]["anchor"]["tree"] = tree
        selected["from_tree"] = self.base_tree
        self.invoke(2)
        selected["from_tree"] = tree
        selected["legacy_patch_binding"] = None
        self.dump(diff / "result.json", raw)
        self.descriptor["references"][-2]["path"] = str(other)
        self.invoke(2)

    def test_I3_F01_empty_applied_buffer(self):
        self.candidate()
        out, result = self.endpoints(self.snapshot, self.tree)
        patch_path = out / "candidate.patch"
        self.assertEqual(patch_path.read_bytes(), b"")
        empty = self.git("hash-object", "--stdin", data=b"").strip().decode()
        self.assertEqual(result["patch_blob"], empty)
        _, result = self.endpoints(self.snapshot, self.tree, patch_path=patch_path)
        self.assertEqual(result["patch_blob"], empty)
        base = self.tree
        base_snap = self.snapshot
        (self.repo / "one").write_text("another\n")
        self.snapshot, self.tree = self.freeze()
        _, failed = self.endpoints(base_snap, base, patch_path=patch_path, expected=1)
        self.assertNotIn("patch_blob", failed)

    def test_I3_T03_T04_T06_F02_partial_and_identity_errors(self):
        self.candidate()
        scope, _ = self.i1_retained("scope")
        selected = self.result(scope, "scope", "scope")
        baseline = self.read(scope / "result.json")
        for key, wrong in (("mission", "stale label"), ("candidate_tree", self.base_tree),
                           ("baseline", dict(commit=self.base, tree="f" * 40)),
                           ("verifier", dict(baseline["verifier"], source_tree="f" * 40)),
                           ("checks", baseline["checks"][:-1]),
                           ("checks", baseline["checks"] * 2),
                           ("checks", [dict(baseline["checks"][0], id="I1-UNKNOWN"), *baseline["checks"][1:]])):
            with self.subTest(key=key, wrong=wrong):
                self.dump(scope / "result.json", dict(baseline, **{key: wrong}))
                h, _ = self.invoke(2)
                self.assertEqual(h["results"][0]["binding"], "unbound")
        (scope / "result.json").write_text('{"schema_version":1,"schema_version":1}')
        self.assertIsNone(self.invoke(2)[0]["results"][0]["recorded_outcome"])
        self.dump(scope / "result.json", baseline)
        (scope / "result.json").rename(scope / "result.pending")
        h, _ = self.invoke(2)
        self.assertIsNone(h["results"][0]["recorded_outcome"])
        (scope / "result.pending").rename(scope / "result.json")
        selected["command"] = "validate"
        self.invoke(2)
        selected["command"] = "scope"
        self.descriptor["results"].clear()
        h, text = self.invoke()
        self.assertIn("No producer results selected", text)
        self.assertIn("Independent review pending", text)
        self.assertEqual(h["checks"][-1]["outcome"], "NOT APPLICABLE")
        actual, _ = self.i1_retained("validate")
        first = self.result(actual, "validate", "offline")
        (self.repo / "one").write_text("live drift\n")
        actual, result = self.run_cli("validate", "--snapshot", self.snapshot, "--tree", self.tree,
                                      "--live", expected=1)
        second = self.result(actual, "validate", "live")
        self.assertEqual(result["mechanical_outcome"], "FAIL")
        h, text = self.invoke(1)
        self.assertEqual([x["binding"] for x in h["results"]], ["bound", "bound"])
        self.assertIn("I1-OPERATION FAIL", text)
        inv = self.root / "recorded invocation"
        inv.write_text("Synthetic invocation records\n")
        self.ref("inv", inv)
        first["invocation"] = dict(id="offline", reference="inv")
        second["invocation"] = dict(id="live", reference="inv")
        self.invoke(1)
        second["invocation"]["id"] = "offline"
        self.invoke(2)
        second["invocation"]["id"] = "live"
        modified = deepcopy(result)
        op = next(c for c in modified["checks"] if c["id"] == "I1-OPERATION")
        op["outcome"] = "PASS"
        self.dump(actual / "result.json", modified)
        h, text = self.invoke(2)
        self.assertEqual(h["results"][1]["recorded_outcome"], "FAIL")
        self.assertIn("Recorded live (validate) FAIL", text)
        self.dump(actual / "result.json", result)

    def test_I3_T05_F02_actual_I1_partial_producers(self):
        self.candidate()
        old = self.tree
        for command in ("freeze", "scope", "validate", "diff", "replay"):
            with self.subTest(command=command):
                if command == "freeze":
                    self.a["required_changes"] = ["gone"]
                    self.save_assignment()
                    directory, raw = self.run_cli("freeze", "--label", "failure", expected=1)
                    self.a["required_changes"] = []
                    self.save_assignment()
                elif command in ("scope", "validate"):
                    directory, raw = self.run_cli(command, "--snapshot", self.snapshot, "--tree", self.base_tree,
                                                  expected=1)
                else:
                    path = self.root / "bad patch"
                    path.write_bytes(b"malformed\n")
                    args = ("--from", self.snapshot, "--from-tree", "f" * 40,
                            "--to", self.snapshot, "--to-tree", self.tree)
                    if command == "replay":
                        args += ("--patch", path)
                    directory, raw = self.run_cli(command, *args, expected=1)
                    self.assertIsNone(raw["candidate_tree"])
                self.descriptor["results"].clear()
                self.result(directory, command, command, from_tree=self.base_tree if command in ("diff", "replay") else None)
                h, _ = self.invoke(1 if command == "freeze" else 2)
                self.assertEqual(h["results"][0]["recorded_outcome"], "FAIL")
                self.assertEqual(h["candidate_tree"], old)

    def test_I3_F02_finalized_producer_error_before_endpoints(self):
        self.candidate()
        for command in ("diff", "replay"):
            args = ("--from", self.snapshot, "--from-tree", self.base_tree,
                    "--to", self.snapshot, "--to-tree", self.tree)
            if command == "replay":
                patch_path = self.root / "empty.patch"
                patch_path.touch()
                args += ("--patch", patch_path)
            with patch.object(v, "verifier", side_effect=OSError("Injected identity read error")):
                directory, raw = self.run_cli(command, *args, expected=2)
            self.assertNotIn("from_tree", raw)
            self.assertNotIn("to_tree", raw)
            self.assertIsNone(raw["verifier"])
            self.descriptor["results"].clear()
            self.result(directory, command, command, from_tree=self.base_tree)
            h, _ = self.invoke(2)
            self.assertEqual(h["results"][0]["recorded_outcome"], "BLOCKED")
            self.assertEqual(h["results"][0]["binding"], "unbound")

    def test_I3_F02_R1_contradictory_checkpoints_never_bind(self):
        baseline, _ = self.freeze()
        self.candidate()
        freeze, _ = self.freeze()
        diff, _ = self.endpoints(baseline, self.base_tree)
        replay, _ = self.endpoints(baseline, self.base_tree, patch_path=diff / "candidate.patch")
        profiles = (
            ("freeze", freeze, ("I1-INPUT", "I1-SCOPE", "I1-STABILITY")),
            ("scope", self.i1_retained("scope")[0], ("I1-INPUT", "I1-RETAINED")),
            ("validate", self.i1_retained("validate")[0], ("I1-INPUT", "I1-RETAINED")),
            ("diff", diff, ("I1-INPUT", "I1-REPLAY")),
            ("replay", replay, ("I1-INPUT", "I1-REPLAY")),
        )
        row_keys = {
            "id", "command", "directory", "verifier_tree", "from_tree", "inventory_inputs",
            "legacy_patch_binding", "invocation", "transfer", "disclose_path", "binding",
            "recorded_outcome", "checks", "issue_counts", "issue_counts_by_check",
            "issue_counts_partial", "companion", "patch_blob", "reason",
        }
        for command, directory, phases in profiles:
            actual = self.read(directory / "result.json")
            fixture = self.output()
            fixture.mkdir()
            self.dump(fixture / "result.json", dict(actual, checks=actual["checks"][::-1]))
            self.descriptor["results"].clear()
            self.result(fixture, command, command, from_tree=actual.get("from_tree"))
            self.assertEqual(self.invoke()[0]["results"][0]["binding"], "bound")
            for phase in phases:
                for state in ("FAIL", "BLOCKED", "NOT RUN", "NOT APPLICABLE", None):
                    if phase == phases[-1] and state is None:
                        continue  # A missing final phase is a legitimate partial result.
                    with self.subTest(command=command, phase=phase, state=state):
                        bad = deepcopy(actual)
                        bad.pop("patch_blob", None)
                        overall = "BLOCKED" if state == "BLOCKED" else "FAIL"
                        bad["mechanical_outcome"] = overall
                        for check in bad["checks"]:
                            if check["id"] == "I1-OPERATION":
                                check.update(outcome=overall, reason="Synthetic first error")
                            elif check["id"] == phase and state is not None:
                                check.update(outcome=state, reason="Synthetic phase outcome")
                        if state is None:
                            bad["checks"] = [c for c in bad["checks"] if c["id"] != phase]
                        self.dump(fixture / "result.json", bad)
                        out = self.output()
                        report, text = self.invoke(2, out=out)
                        row = report["results"][0]
                        self.assertEqual(set(row), row_keys)
                        self.assertEqual(row["checks"], bad["checks"])
                        self.assertEqual(row["recorded_outcome"], overall)
                        self.assertEqual(row["binding"], "unbound")
                        self.assertIn(f"Recorded {command} ({command}) {overall}", text)
                        final = self.read(out / "result.json")
                        self.assertEqual(final["mechanical_outcome"], "BLOCKED")
                        self.assertEqual(final["checks"], report["checks"])
                        self.assertEqual((final["checks"][-1]["id"], final["checks"][-1]["outcome"]),
                                         ("I3-PRODUCERS", "BLOCKED"))
                        self.assertFalse(report["complete"])

    def test_I3_F02_R1_real_late_freeze_and_endpoint_first_errors(self):
        baseline, _ = self.freeze()
        self.candidate()
        freeze, raw = self.run_cli("freeze", "--label", "", expected=2)
        self.assertEqual({c["id"]: c["outcome"] for c in raw["checks"]}, {
            "I1-INPUT": "PASS", "I1-SCOPE": "PASS", "I1-STABILITY": "PASS",
            "I1-REMOTE": "NOT RUN", "I1-OPERATION": "BLOCKED",
        })
        self.result(freeze, "freeze", "late-freeze")
        report, _ = self.invoke(2)
        self.assertEqual(report["results"][0]["binding"], "bound")

        empty = self.root / "empty-replay.patch"
        empty.touch()
        replay, raw = self.endpoints(baseline, self.base_tree, patch_path=empty, expected=1)
        self.assertEqual(raw["candidate_tree"], self.tree)
        self.assertEqual({c["id"]: c["outcome"] for c in raw["checks"]}, {
            "I1-INPUT": "PASS", "I1-REMOTE": "NOT RUN", "I1-OPERATION": "FAIL",
        })
        self.descriptor["results"].clear()
        self.result(replay, "replay", "failed-replay", from_tree=self.base_tree)
        report, _ = self.invoke(1)
        self.assertEqual(report["results"][0]["binding"], "bound")
        self.assertEqual(report["results"][0]["checks"], raw["checks"])
        self.assertTrue(report["complete"])

    def test_I3_T05_F03_F07_docs_failure_blocked_external_and_private_reasons(self):
        self.a["allowed_changes"].append("problem.md")
        self.save_assignment()
        path = self.repo / "problem.md"
        path.write_text("# Links\n\n[bad](private-reason-file)\n")
        self.candidate()
        actual, _ = self.docs(1)
        self.result(actual, "docs", "docs")
        h, text = self.invoke(1)
        self.assertEqual(h["results"][0]["issue_counts"]["FAIL"], 1)
        self.assertNotIn("private-reason-file", text)
        path.write_text("# Links\n\n[bad](private-reason-file)\n\n[ref][unsupported]\n")
        self.candidate()
        actual, _ = self.docs(2)
        self.descriptor["results"].clear()
        self.result(actual, "docs", "docs")
        h, text = self.invoke(2)
        self.assertEqual(h["results"][0]["binding"], "bound")
        self.assertGreater(h["results"][0]["issue_counts"]["FAIL"], 0)
        self.assertGreater(h["results"][0]["issue_counts"]["BLOCKED"], 0)
        path.write_text("# Links\n\n[external](https://example.invalid/)\n")
        self.candidate()
        actual, _ = self.docs()
        self.descriptor["results"].clear()
        self.result(actual, "docs", "docs")
        self.assertEqual(self.invoke()[0]["results"][0]["issue_counts"]["NOT RUN"], 1)
        companion = actual / "documentation.json"
        baseline = self.read(companion)
        issue = baseline["issues"][0]
        self.dump(companion, dict(baseline, issues=[]))
        self.invoke()
        for outcome in ("FAIL", "BLOCKED", "NOT APPLICABLE"):
            self.dump(companion, dict(baseline, issues=[dict(issue, outcome=outcome, reason="private raw reason")]))
            h, text = self.invoke(2)
            self.assertEqual(h["results"][0]["issue_counts"][outcome], 1)
            self.assertNotIn("private raw reason", text)
            self.assertIn("private raw reason", companion.read_text())
        self.dump(companion, dict(baseline, issues=[{}, dict(issue, outcome="FAIL", check_id="I2-DOC-TARGETS")]))
        h, text = self.invoke(2)
        self.assertTrue(h["results"][0]["issue_counts_partial"])
        self.assertEqual(h["results"][0]["issue_counts"]["FAIL"], 1)
        self.assertIn("FAIL 1", text)
        companion.unlink()
        h, _ = self.invoke(2)
        self.assertIsNone(h["results"][0]["companion"])

    def test_I3_F03_inventory_actual_partial_mixed_and_digests(self):
        self.candidate()
        m, b, c = self.inputs(("list", {"suite": ["alpha"]}, False), ("run", {"suite": ["beta"]}, True))
        directory, digests = self.inventory((m, b, c))
        row = self.result(directory, "test-inventory", "inventory", inventory_inputs=digests)
        self.invoke()
        for bad in (None, "f" * 64):
            row["inventory_inputs"] = dict(digests, candidate_inventory=bad)
            self.invoke(2)
        c["configurations"][1]["execution"]["exit_code"] = 1
        directory, digests = self.inventory((m, b, c), 1)
        self.descriptor["results"].clear()
        self.result(directory, "test-inventory", "inventory", inventory_inputs=digests)
        self.invoke(1)
        b["configurations"][1]["execution"].update(state="unavailable", exit_code=None)
        directory, digests = self.inventory((m, b, c), 2)
        self.descriptor["results"].clear()
        self.result(directory, "test-inventory", "inventory", inventory_inputs=digests)
        h, _ = self.invoke(2)
        projection = h["results"][0]
        self.assertEqual(projection["binding"], "bound")
        self.assertGreater(projection["issue_counts"]["FAIL"], 0)
        self.assertGreater(projection["issue_counts"]["BLOCKED"], 0)
        directory, digests = self.inventory((m, None, c), 2)
        self.descriptor["results"].clear()
        self.result(directory, "test-inventory", "inventory", inventory_inputs=digests)
        h, _ = self.invoke(2)
        self.assertEqual(h["results"][0]["binding"], "unbound")
        self.assertEqual(h["results"][0]["recorded_outcome"], "BLOCKED")
        self.assertEqual(set(k for k, val in digests.items() if val is not None), {"matrix", "candidate_inventory"})
        self.assertTrue(h["results"][0]["issue_counts_partial"])

    def test_I3_F03_listing_only_nullability_and_applicability(self):
        self.candidate()
        m, b, c = self.inputs(("list", {"suite": ["alpha"]}, False))
        complete, digests = self.inventory((m, b, c))
        self.result(complete, "test-inventory", "inventory", inventory_inputs=digests)
        h, _ = self.invoke()
        self.assertEqual(h["results"][0]["checks"][5]["outcome"], "NOT APPLICABLE")
        raw = self.read(complete / "result.json")
        raw["checks"][5]["outcome"] = "PASS"
        self.dump(complete / "result.json", raw)
        self.invoke(2)
        raw["checks"][5]["outcome"] = "NOT APPLICABLE"
        self.dump(complete / "result.json", raw)
        companion = complete / "test-inventory.json"
        original = self.read(companion)
        for defect in ("missing-array", "wrong-count", "missing-row", "duplicate-row", "duplicate-issue",
                       "unmatched-issue", "wrong-reason", "contradictory-row"):
            wrong = deepcopy(original)
            if defect == "missing-array":
                del wrong["targets"]
            elif defect == "wrong-count":
                wrong["counts"]["baseline_tests"] = True
            elif defect == "missing-row":
                wrong["commands"].pop()
            elif defect == "duplicate-row":
                wrong["commands"].append(wrong["commands"][-1])
            elif defect == "duplicate-issue":
                wrong["issues"].append(wrong["issues"][-1])
            elif defect == "unmatched-issue":
                wrong["issues"].pop()
            elif defect == "wrong-reason":
                wrong["commands"][-1]["reason"] = wrong["commands"][-1]["reason"].strip()
            else:
                wrong["commands"][-1]["outcome"] = "PASS"
            with self.subTest(defect=defect):
                self.dump(companion, wrong)
                self.invoke(2)
        for record in (b, c):
            del record["configurations"][0]["execution"]
        partial, digests = self.inventory((m, b, c), 2)
        self.descriptor["results"].clear()
        self.result(partial, "test-inventory", "inventory", inventory_inputs=digests)
        companion = partial / "test-inventory.json"
        original = self.read(companion)
        h, _ = self.invoke(2)
        self.assertEqual(h["results"][0]["binding"], "bound")
        self.assertEqual(h["results"][0]["issue_counts"]["NOT APPLICABLE"], 0)
        for index in (1, 3):
            self.assertEqual(original["commands"][index]["outcome"], "BLOCKED")
            self.assertNotEqual(original["commands"][index]["reason"], " Listing-only fixture ")
            for field, value in (("argv", []), ("state", False), ("exit_code", 0)):
                for change in ("omit", "nonnull", "triple"):
                    with self.subTest(index=index, field=field, change=change):
                        wrong = deepcopy(original)
                        record = wrong["commands"][index]
                        if change == "omit":
                            del record[field]
                        elif change == "nonnull":
                            record[field] = value
                        else:
                            record.update(argv=["synthetic-run"], state="completed", exit_code=0)
                        self.dump(companion, wrong)
                        self.assertEqual(self.invoke(2)[0]["results"][0]["binding"], "unbound")
        for wrong in (dict(original, complete=True), dict(original, configurations=[]),
                      dict(original, configurations=[dict(original["configurations"][0], id="unknown")])):
            self.dump(companion, wrong)
            self.assertEqual(self.invoke(2)[0]["results"][0]["binding"], "unbound")

    def test_I3_F04_R2_execution_outcomes_match_direct_issues(self):
        self.candidate()
        m, b, c = self.inputs(("listed", {"suite": ["listed"]}, False),
                              ("run", {"suite": ["run"]}, True),
                              ("other", {"suite": ["other"]}, True))
        b["configurations"][1]["execution"]["exit_code"] = 1
        c["configurations"][2]["execution"]["exit_code"] = 1
        directory, digests = self.inventory((m, b, c), 1)
        self.result(directory, "test-inventory", "complete", inventory_inputs=digests)
        self.assertEqual(self.invoke(1)[0]["results"][0]["binding"], "bound")

        b["configurations"][2]["execution"].update(state="not_run", exit_code=None)
        c["configurations"][1]["execution"].update(state="unavailable", exit_code=None)
        del c["configurations"][0]["execution"]
        directory, digests = self.inventory((m, b, c), 2)
        self.descriptor["results"].clear()
        self.result(directory, "test-inventory", "partial", inventory_inputs=digests)
        companion = directory / "test-inventory.json"
        original = self.read(companion)
        self.assertFalse(original["complete"])
        projected, _ = self.invoke(2)
        self.assertEqual(projected["results"][0]["binding"], "bound")
        counts = {"FAIL": 2, "BLOCKED": 2, "NOT RUN": 1, "NOT APPLICABLE": 1, "PASS": 0}
        self.assertEqual(projected["results"][0]["issue_counts_by_check"]["I2-TEST-EXECUTION"], counts)
        expected_rows = {
            ("baseline", "listed"): "NOT APPLICABLE", ("candidate", "listed"): "BLOCKED",
            ("baseline", "run"): "FAIL", ("candidate", "run"): "BLOCKED",
            ("baseline", "other"): "NOT RUN", ("candidate", "other"): "FAIL",
        }
        self.assertEqual({(row["endpoint"], row["configuration"]): row["outcome"]
                          for row in original["commands"] if row["kind"] == "execution"}, expected_rows)
        listing_blocker = next(row for row in original["commands"] if row["kind"] == "execution"
                               and row["endpoint"] == "candidate" and row["configuration"] == "listed")
        self.assertNotEqual(listing_blocker["reason"], " Listing-only fixture ")
        row_keys = {
            "id", "command", "directory", "verifier_tree", "from_tree", "inventory_inputs",
            "legacy_patch_binding", "invocation", "transfer", "disclose_path", "binding",
            "recorded_outcome", "checks", "issue_counts", "issue_counts_by_check",
            "issue_counts_partial", "companion", "patch_blob", "reason",
        }
        for index, row in enumerate(original["commands"]):
            if row["kind"] != "execution":
                continue
            for outcome in counts.keys() - {row["outcome"]}:
                with self.subTest(endpoint=row["endpoint"], configuration=row["configuration"], outcome=outcome):
                    changed = deepcopy(original)
                    changed["commands"][index]["outcome"] = outcome
                    self.dump(companion, changed)
                    out = self.output()
                    handoff, text = self.invoke(2, out=out)
                    result = handoff["results"][0]
                    self.assertEqual(set(result), row_keys)
                    self.assertEqual((result["binding"], result["recorded_outcome"]), ("unbound", "BLOCKED"))
                    self.assertEqual(result["issue_counts_by_check"]["I2-TEST-EXECUTION"], counts)
                    self.assertIn("FAIL 2", text)
                    final = self.read(out / "result.json")
                    self.assertFalse(handoff["complete"])
                    self.assertEqual(final["checks"], handoff["checks"])
                    self.assertEqual((final["checks"][-1]["id"], final["checks"][-1]["outcome"]),
                                     ("I3-PRODUCERS", "BLOCKED"))

    def test_I3_F04_R2_issue_context_and_partial_coverage(self):
        self.candidate()
        m, b, c = self.inputs(("run", {"suite": ["run"]}, True),
                              ("other", {"suite": ["other"]}, True))
        b["configurations"][0]["execution"]["exit_code"] = 1
        c["configurations"][1]["execution"].update(state="unavailable", exit_code=None)
        directory, digests = self.inventory((m, b, c), 2)
        self.result(directory, "test-inventory", "inventory", inventory_inputs=digests)
        companion = directory / "test-inventory.json"
        original = self.read(companion)
        fail = next(row for row in original["issues"] if row["outcome"] == "FAIL")
        self.assertEqual((fail["check_id"], fail["endpoint"], fail["configuration"]),
                         ("I2-TEST-EXECUTION", "baseline", "run"))
        self.assertEqual(self.invoke(2)[0]["results"][0]["binding"], "bound")

        for changed_issue in (dict(fail, endpoint="candidate"), dict(fail, configuration="other"),
                              dict(fail, target="suite"), dict(fail, endpoint=None),
                              dict(fail, configuration=None), dict(fail, configuration="unknown")):
            with self.subTest(issue=changed_issue):
                altered = dict(original, issues=[changed_issue if item is fail else item
                                                 for item in original["issues"]])
                self.dump(companion, altered)
                projection = self.invoke(2)[0]["results"][0]
                self.assertEqual(projection["binding"], "unbound")
                self.assertEqual(projection["issue_counts_by_check"]["I2-TEST-EXECUTION"]["FAIL"], 1)

        issue_less = dict(original, issues=[item for item in original["issues"] if item is not fail])
        duplicate = dict(original, issues=[*original["issues"], fail])
        row_less = dict(original, commands=[row for row in original["commands"]
                                            if (row["endpoint"], row["configuration"], row["kind"])
                                            != ("baseline", "run", "execution")])
        for altered in (issue_less, duplicate, row_less):
            self.dump(companion, altered)
            self.assertEqual(self.invoke(2)[0]["results"][0]["binding"], "unbound")

        # A null-context category blocker has no associated endpoint row.
        # Partial evidence can omit an unrelated successful row.
        dependency = dict(fail, outcome="BLOCKED", reason="Fixture dependency unavailable",
                          configuration=None, endpoint=None)
        partial = dict(original, issues=[*original["issues"], dependency],
                       commands=[row for row in original["commands"]
                                 if (row["endpoint"], row["configuration"], row["kind"])
                                 != ("candidate", "run", "execution")])
        self.dump(companion, partial)
        self.assertEqual(self.invoke(2)[0]["results"][0]["binding"], "bound")
        directory, digests = self.inventory((dict(m, configurations=[]), b, c), 2)
        self.descriptor["results"].clear()
        self.result(directory, "test-inventory", "no-matrix", inventory_inputs=digests)
        result = self.invoke(2)[0]["results"][0]
        self.assertEqual((result["binding"], result["recorded_outcome"]), ("unbound", "BLOCKED"))
        self.assertEqual(result["issue_counts_by_check"]["I2-TEST-EXECUTION"]["BLOCKED"], 1)


    def test_I3_T04_T07_T09_F05_F06_preflight_transfer_and_refusal(self):
        self.candidate()
        shared = self.root / "private-original.txt"
        shared.write_text("private log contents")
        present = self.ref("transfer", shared, transfer="upload")
        optional = self.ref("optional", self.root / "optional-private", required=False, transfer="on-request")
        missing1 = self.ref("required-retain", self.root / "retain-private")
        missing2 = self.ref("required-on-request", self.root / "request-private", transfer="on-request")
        h, text = self.invoke(2)
        for ident in (optional, missing1, missing2):
            self.assertIn(f"{ident['id']} (file reference) — unavailable", text)
        self.assertIn("UPLOAD — transfer (file reference) — located", text)
        self.assertIn("Use direct authorized access first.", text)
        self.assertIn("Fixture reports publication authority — None assigned", text)
        self.assertIn("Fixture reports publication result — No publication observed", text)
        for secret in (str(self.root), shared.name, "private log contents"):
            self.assertNotIn(secret, text)
        self.assertEqual(len(h["references"]), 4)
        present["disclose_path"] = True
        self.assertIn(str(shared), self.invoke(2)[1])
        present["disclose_path"] = False
        present["path"] = str(self.root / "missing-upload")
        self.assertIn("UPLOAD — transfer (file reference) — unavailable", self.invoke(2)[1])
        present["path"] = str(shared)
        before = deepcopy(self.descriptor)
        for raw in (str(shared) + "/", str(self.root) + "//duplicate", str(self.root) + "/./dot",
                    str(self.root) + "/../parent", "/", "~/draft", "/bad\x01path", "/bad\ud800"):
            with self.subTest(raw=ascii(raw)):
                present["path"] = raw
                out = self.output()
                self.invoke(2, out=out, sealed=False)
                self.assertFalse(out.exists())
        self.descriptor = before
        for fault in ("same-id", "same-path", "hard-link", "symlink", "symlink-ancestor",
                      "bad-kind", "bad-transfer", "wrong-required", "copy-type"):
            self.descriptor = deepcopy(before)
            with self.subTest(fault=fault):
                if fault == "same-id":
                    self.descriptor["references"][1]["id"] = "transfer"
                elif fault == "same-path":
                    self.descriptor["references"][1]["path"] = str(shared)
                elif fault == "hard-link":
                    alias = self.root / "link"
                    os.link(shared, alias)
                    self.descriptor["references"][1]["path"] = str(alias)
                elif fault == "symlink":
                    alias = self.root / "symbolic"
                    alias.symlink_to(shared)
                    self.descriptor["references"][1]["path"] = str(alias)
                elif fault == "symlink-ancestor":
                    alias = self.root / "ancestor"
                    alias.symlink_to(self.root)
                    self.descriptor["references"][1]["path"] = str(alias / shared.name)
                elif fault == "bad-kind":
                    self.descriptor["references"][0]["kind"] = "directory"
                elif fault == "bad-transfer":
                    self.descriptor["references"][0]["transfer"] = "all"
                elif fault == "wrong-required":
                    self.descriptor["references"][0]["required"] = 1
                else:
                    self.descriptor["copy_authorized"] = 1
                out = self.output()
                self.invoke(2, out=out, sealed=False)
                self.assertFalse(out.exists())
        self.descriptor = deepcopy(before)
        self.descriptor["copy_authorized"] = False
        unavailable, text = self.invoke(2)
        self.assertEqual(text, "Transferable handoff unavailable.\n")
        self.assertIsNone(unavailable["actor"])
        self.assertIsNone(unavailable["results"])
        self.assertEqual([row["outcome"] for row in unavailable["checks"]], ["BLOCKED"] * 5)
        self.descriptor = before
        self.record.write_text('{"schema_version":1,"schema_version":1}')
        out = self.output()
        self.invoke(2, out=out, sealed=False, rewrite=False)
        self.assertFalse(out.exists())
        generic = self.root / "generic-suite"
        generic.mkdir()
        self.ref("generic", generic, kind="directory")
        docs, _ = self.docs()
        self.result(docs, "docs", "docs")
        for path in (self.repo, self.repo / ".git", self.snapshot, generic, docs):
            out = path / "would-write"
            self.invoke(2, out=out, sealed=False)
            self.assertFalse(out.exists())
        reverse = self.root / "reverse"
        self.ref("reverse-missing", reverse / "optional", required=False)
        self.invoke(2, out=reverse, sealed=False)
        self.assertFalse(reverse.exists())
        for sibling in ("result.json", "documentation.json"):
            self.ref("fixed-sibling", docs / sibling)
            self.invoke(2, sealed=False)
            self.descriptor["references"].pop()
        bare = self.root / "bare"
        self.git("init", "--bare", str(bare))
        self.invoke(2, out=bare / "would-write", sealed=False)
        self.assertFalse((bare / "would-write").exists())
        parent = self.root / "parent-link"
        parent.symlink_to(generic)
        self.invoke(2, out=parent / "would-write", sealed=False)
        self.assertFalse((generic / "would-write").exists())
        collision = self.root / "collision"
        collision.mkdir()
        sentinel = collision / "sentinel"
        sentinel.write_bytes(b"preserved")
        self.invoke(2, out=collision, sealed=False)
        self.assertEqual(list(collision.iterdir()), [sentinel])
        self.assertEqual(sentinel.read_bytes(), b"preserved")

    def test_I3_T07_F05_confinement_and_failure_injection(self):
        self.candidate()
        table = self.topology()
        changed = dict(table)
        changed.pop(next(iter(changed)))
        for observations in ((OSError("proc unavailable"),), ({},), (table, changed)):
            out = self.output()
            sequence = iter(observations)

            def retrieve():
                observation = next(sequence)
                if isinstance(observation, Exception):
                    raise observation
                return observation

            self.invoke(2, out=out, topology=retrieve, sealed=False)
            self.assertFalse(out.exists())
        for function, error in (("handoff_write", OSError("write failure")),
                                ("handoff_write", KeyboardInterrupt()),
                                ("handoff_seal", OSError("seal preparation failure"))):
            out = self.output()
            with patch.object(v, function, side_effect=error):
                self.invoke(2, out=out, sealed=False)
            self.assertTrue(out.is_dir())
        out = self.output()
        with patch.object(v.os, "link", side_effect=OSError("exclusive seal failure")) as link:
            self.invoke(2, out=out, sealed=False)
        self.assertEqual(link.call_args.args, ("result.pending", "result.json"))
        self.assertEqual(link.call_args.kwargs["src_dir_fd"], link.call_args.kwargs["dst_dir_fd"])
        self.assertEqual({p.name for p in out.iterdir()}, {"handoff.json", "handoff.txt", "result.pending"})
        out = self.output()
        with patch.object(v.os, "mkdir", side_effect=PermissionError("write denied")) as mkdir:
            self.invoke(2, out=out, sealed=False)
        self.assertEqual(mkdir.call_args.args, (out.name, 0o700))
        self.assertIn("dir_fd", mkdir.call_args.kwargs)
        self.assertFalse(out.exists())
        out = self.output()
        decoy = self.root / "decoy"
        decoy.mkdir()
        moved = self.root / "moved"
        real_write = v.handoff_write

        def move_after_create(directory, name, data):
            if name == "handoff.json":
                out.rename(moved)
                out.symlink_to(decoy)
            real_write(directory, name, data)
        with patch.object(v, "handoff_write", side_effect=move_after_create):
            self.invoke(2, out=out, sealed=False)
        self.assertEqual(list(decoy.iterdir()), [])
        self.assertFalse((moved / "result.json").exists())
        self.assertEqual({p.name for p in moved.iterdir()}, {"handoff.json", "handoff.txt", "result.pending"})

    def test_I3_F05_route_topology_matrix(self):
        # Synthetic topology, independent IDs/devices/inodes chosen for each route.
        def mount(parent, device, point, fs="ext4", root="/"):
            return parent, device, Path(root), Path(point), fs, True

        def directory(path, mid, device, inode):
            return Path(path), (mid, device, inode, stat.S_IFDIR | 0o700)

        host, ram, other = (8, 1), (0, 42), (8, 2)
        root = directory("/", 1, host, 1)
        e = (root, directory("/inputs", 1, host, 2))
        a = (root, directory("/scratch", 1, host, 3))
        b = (root, directory("/scratch", 2, ram, 1))
        base = {1: mount(99, host, "/")}
        self.assertEqual(v.checked_route(base, [(e, "directory")], a), "A")
        for topology in (
                base | {2: mount(1, host, "/elsewhere", root="/alternate")},
                base | {3: mount(1, other, "/inputs/nested")},
                {1: mount(99, host, "/", "overlay")},
                base | {8: mount(1, (0, 18), "/inputs/opaque", "fuse")},
                base | {8: mount(1, other, "/inputs/hidden"), 9: mount(8, ram, "/inputs/hidden")},
        ):
            with self.assertRaises(v.Problem):
                v.checked_route(topology, [(e, "directory")], a)
        alt = (root, directory("/alternate", 3, other, 2))
        with self.assertRaises(v.Problem):
            v.checked_route(base | {3: mount(1, other, "/alternate")}, [(alt, "directory")], a)
        topology = base | {2: mount(1, ram, "/scratch", "tmpfs"),
                           3: mount(1, host, "/alias", root="/alias-root"),
                           4: mount(1, other, "/inputs/one", "btrfs", "/subvol"),
                           5: mount(4, (0, 15), "/inputs/one/two", "tmpfs")}
        self.assertEqual(v.checked_route(topology, [(e, "directory")], b), "B")
        self.assertEqual(v.mount_path(b"/input\\040name\\134x\\011y\\012z"), Path("/input name\\x\ty\nz"))
        with self.assertRaises(v.Problem):
            v.mount_path(b"/bad\\777")
        cases = (
            (topology | {6: mount(1, ram, "/elsewhere", "tmpfs")}, [(e, "directory")], b),
            (topology | {6: mount(4, ram, "/inputs/one/tmp", "tmpfs")}, [(e, "directory")], b),
            (topology, [(b, "directory")], b),
            (topology, [(e, "directory"), (b, "missing")], b),
            (topology, [(e, "directory"), ((root, directory("/scratch", 2, other, 1)), "missing")], b),
            (topology | {4: mount(1, other, "/inputs/one", "fuse")}, [(e, "directory")], b),
            ({1: mount(99, host, "/", "overlay"), 2: topology[2]}, [(e, "directory")], b),
            (topology | {4: mount(1, other, "/inputs/one", "btrfs", "/subvol"),
                         7: mount(4, other, "/inputs/one")}, [(e, "directory")], b),
            (base | {2: mount(1, ram, "/inputs/scratch", "tmpfs")},
             [(e, "directory")], (*e, directory("/inputs/scratch", 2, ram, 1))),
            (topology | {2: (*topology[2][:-1], False)}, [(e, "directory")], b),
            (topology, [(e, "directory")], (root, directory("/scratch", 1, host, 2))),
        )
        for table, inputs, destination in cases:
            with self.subTest(destination=destination), self.assertRaises(v.Problem):
                v.checked_route(table, inputs, destination)



    def test_I3_F01_replay_binds_the_applied_buffer_even_if_path_changes(self):
        baseline, _ = self.freeze()
        self.candidate()
        directory, produced = self.endpoints(baseline, self.base_tree)
        path = directory / "candidate.patch"
        original = path.read_bytes()
        expected = self.git("hash-object", "--stdin", data=original).strip().decode()
        readfile = v.readfile
        seen = []

        def read_then_change(filename):
            data = readfile(filename)
            if Path(filename) == path:
                seen.append(data)
                path.write_bytes(b"replacement after producer read")
            return data

        with patch.object(v, "readfile", side_effect=read_then_change):
            _, replay = self.endpoints(baseline, self.base_tree, patch_path=path)
        self.assertEqual(seen, [original])
        self.assertEqual(replay["patch_blob"], expected)
        self.assertEqual(produced["patch_blob"], expected)
        self.assertNotEqual(self.git("hash-object", str(path)).strip().decode(), expected)

    def test_I3_F03_dependency_only_and_partial_identity(self):
        self.candidate()
        directory, _ = self.docs(2, tree="f" * 40)
        self.result(directory, "docs", "docs")
        data, _ = self.invoke(2)
        self.assertEqual(data["results"][0]["recorded_outcome"], "BLOCKED")
        self.assertEqual(data["results"][0]["binding"], "unbound")
        self.descriptor["results"].clear()
        inventory = self.inputs()
        directory, digests = self.inventory(inventory)
        row = self.result(directory, "test-inventory", "inventory", inventory_inputs=digests)
        raw = self.read(directory / "result.json")
        evidence = self.read(directory / "test-inventory.json")
        raw["mechanical_outcome"] = "BLOCKED"
        raw["checks"][-1].update(outcome="BLOCKED", reason="Synthetic dependent comparison unavailable")
        evidence["complete"] = False
        self.dump(directory / "result.json", raw)
        self.dump(directory / "test-inventory.json", evidence)
        h, _ = self.invoke(2)
        self.assertEqual(h["results"][0]["binding"], "bound")
        self.assertEqual(h["results"][0]["issue_counts"]["BLOCKED"], 0)
        row["inventory_inputs"] = dict(digests, baseline_inventory=None)
        self.assertEqual(self.invoke(2)[0]["results"][0]["binding"], "unbound")

    def test_I3_F05_R3_completion_stage_fault_matrix(self):
        self.candidate()
        m, b, c = self.inputs()
        c["configurations"][0]["execution"]["exit_code"] = 1
        inventory, inputs = self.inventory((m, b, c), 1)
        topology = self.topology()
        real_link, real_unlink, real_close = os.link, os.unlink, os.close
        real_write, real_create = v.handoff_write, v.HandoffIsolation.create
        committed_stages = {
            "normal", "link-interrupted-after", "link-eintr-after", "cleanup-interrupt",
            "cleanup-error", "close-interrupt", "close-error",
        }
        precommit_stages = {
            "text-write-interrupt", "pending-write-error", "link-interrupted-before",
            "link-error", "link-collision", "unrelated-link-observed",
        }

        for outcome, expected_exit in (("PASS", 0), ("FAIL", 1), ("BLOCKED", 2)):
            self.descriptor["results"].clear()
            self.descriptor["references"].clear()
            if outcome == "FAIL":
                self.result(inventory, "test-inventory", "inventory", inventory_inputs=inputs)
            elif outcome == "BLOCKED":
                self.ref("required", self.root / "missing.txt")
            self.dump(self.record, self.descriptor)
            before = self.filesystem()
            protected = [self.record, *(inventory / name for name in ("result.json", "test-inventory.json"))]
            original = [path.read_bytes() for path in protected]
            for stage in sorted(committed_stages | precommit_stages):
                with self.subTest(outcome=outcome, stage=stage):
                    out, buffer = self.output(), io.StringIO()
                    directory = None
                    actions = []

                    def create(isolation, stack):
                        nonlocal directory
                        directory = real_create(isolation, stack)
                        return directory

                    def write(fd, name, data):
                        if stage == "text-write-interrupt" and name == "handoff.txt":
                            actions.append(stage)
                            raise KeyboardInterrupt
                        if stage == "pending-write-error" and name == "result.pending":
                            actions.append(stage)
                            raise OSError("Injected pending write failure")
                        real_write(fd, name, data)

                    def link(src, dst, **kwargs):
                        self.assertEqual((src, dst), ("result.pending", "result.json"))
                        self.assertEqual((kwargs["src_dir_fd"], kwargs["dst_dir_fd"]), (directory, directory))
                        if stage == "link-interrupted-before":
                            actions.append(stage)
                            raise KeyboardInterrupt
                        if stage == "link-error":
                            actions.append(stage)
                            raise PermissionError("Injected publication failure")
                        if stage in ("link-collision", "unrelated-link-observed"):
                            actions.append(stage)
                            # A distinct inode at the final name must never establish our receipt.
                            real_write(directory, dst, b"Unrelated collision\n")
                            if stage == "unrelated-link-observed":
                                raise KeyboardInterrupt
                        real_link(src, dst, **kwargs)
                        if stage == "link-interrupted-after":
                            actions.append(stage)
                            raise KeyboardInterrupt
                        if stage == "link-eintr-after":
                            actions.append(stage)
                            raise InterruptedError("Injected deferred interruption")

                    def unlink(path, *args, **kwargs):
                        if path == "result.pending" and kwargs.get("dir_fd") == directory:
                            if stage == "cleanup-interrupt":
                                actions.append(stage)
                                raise KeyboardInterrupt
                            if stage == "cleanup-error":
                                actions.append(stage)
                                raise OSError("Injected redundant name cleanup failure")
                        return real_unlink(path, *args, **kwargs)

                    def close(fd):
                        real_close(fd)
                        if fd == directory and stage in ("close-interrupt", "close-error"):
                            actions.append(stage)
                            if stage == "close-interrupt":
                                raise KeyboardInterrupt
                            raise OSError("Injected descriptor teardown failure")

                    args = v.parser().parse_args([
                        "handoff", "--repo", str(self.repo), "--assignment", str(self.ap),
                        "--snapshot", str(self.snapshot), "--tree", self.tree,
                        "--record", str(self.record), "--out", str(out),
                    ])
                    with (patch.object(v, "__file__", str(self.source)),
                          patch.object(v, "mount_table", return_value=topology),
                          patch.object(v.HandoffIsolation, "create", create),
                          patch.object(v, "handoff_write", write),
                          patch.object(v.os, "link", link), patch.object(v.os, "unlink", unlink),
                          patch.object(v.os, "close", close), contextlib.redirect_stdout(buffer)):
                        code = v.execute(args)

                    self.assertEqual(actions, [] if stage == "normal" else [stage])
                    pointer = json.loads(buffer.getvalue())
                    seal, pending = out / "result.json", out / "result.pending"
                    if stage in committed_stages:
                        self.assertEqual((code, pointer["mechanical_outcome"]), (expected_exit, outcome))
                        self.assertEqual(pointer["result"], str(seal))
                        final = self.read(seal)
                        report = self.read(out / "handoff.json")
                        self.assertEqual((final["mechanical_outcome"], report["mechanical_outcome"]), (outcome, outcome))
                        self.assertEqual(final["checks"], report["checks"])
                        self.assertEqual(report["complete"], outcome != "BLOCKED")
                        self.assertEqual(pending.exists(), stage.startswith("cleanup-"))
                        if pending.exists():
                            self.assertEqual(pending.read_bytes(), seal.read_bytes())
                            self.assertEqual(pending.stat().st_ino, seal.stat().st_ino)
                    else:
                        self.assertEqual((code, pointer["mechanical_outcome"]), (2, "BLOCKED"))
                        self.assertNotIn("result", pointer)
                        if stage in ("link-collision", "unrelated-link-observed"):
                            self.assertEqual(seal.read_bytes(), b"Unrelated collision\n")
                            self.assertNotEqual(seal.stat().st_ino, pending.stat().st_ino)
                        else:
                            self.assertFalse(seal.exists())
                        self.assertEqual(pending.exists(), stage not in ("text-write-interrupt", "pending-write-error"))
                    self.assertEqual(stat.S_IMODE(out.stat().st_mode), 0o700)
                    self.assertTrue(all(stat.S_IMODE(path.stat().st_mode) == 0o600 for path in out.iterdir()))
            self.assertEqual(before, self.filesystem())
            self.assertEqual(original, [path.read_bytes() for path in protected])

    def test_I3_F05_R3_process_signals_and_unavailable_stdout(self):
        self.candidate()
        self.dump(self.record, self.descriptor)
        topology = self.topology()
        driver = """
import os
from pathlib import PosixPath
import runpy
import signal
import sys
source = sys.argv.pop(1)
stage = sys.argv.pop(1)
table = __FIXTURE_TOPOLOGY__
tool = runpy.run_path(source)
tool["main"].__globals__["mount_table"] = lambda: table
link = os.link

def interrupted_link(*args, **kwargs):
    if stage == "before":
        signal.raise_signal(signal.SIGINT)
    link(*args, **kwargs)
    if stage == "after":
        signal.raise_signal(signal.SIGINT)

os.link = interrupted_link
sys.exit(tool["main"]())
""".replace("__FIXTURE_TOPOLOGY__", repr(topology))
        for stage, expected in (("before", 2), ("after", 0), ("closed-stdout", 0)):
            with self.subTest(stage=stage):
                out = self.output()
                args = [sys.executable, "-B", "-c", driver, str(self.source), stage,
                        "handoff", "--repo", str(self.repo), "--assignment", str(self.ap),
                        "--snapshot", str(self.snapshot), "--tree", self.tree,
                        "--record", str(self.record), "--out", str(out)]
                if stage == "closed-stdout":
                    reader, writer = os.pipe()
                    os.close(reader)
                    try:
                        process = subprocess.run(args, stdout=writer, stderr=subprocess.PIPE)
                    finally:
                        os.close(writer)
                else:
                    process = subprocess.run(args, capture_output=True)
                    pointer = json.loads(process.stdout)
                    self.assertEqual(pointer["mechanical_outcome"], "PASS" if expected == 0 else "BLOCKED")
                self.assertEqual((process.returncode, process.stderr), (expected, b""))
                final = out / "result.json"
                if expected == 0:
                    self.assertEqual(self.read(final)["mechanical_outcome"], "PASS")
                else:
                    self.assertFalse(final.exists())
                    self.assertTrue((out / "result.pending").is_file())

    def test_I3_F07_F08_R4_committed_cli_lifecycle(self):
        self.candidate()
        scope, _ = self.i1_retained("scope")
        m, b, c = self.inputs()
        c["configurations"][0]["execution"]["exit_code"] = 1
        inventory, digests = self.inventory((m, b, c), 1)
        driver = """
import atexit
import inspect
import os
from pathlib import Path, PosixPath
import runpy
import signal
import sys

source = sys.argv.pop(1)
stage = sys.argv.pop(1)
evidence = Path(sys.argv.pop(1))
tool = runpy.run_path(source)
entry = tool["execute_handoff"]
entry.__globals__["mount_table"] = lambda: __FIXTURE_TOPOLOGY__
lines, start = inspect.getsourcelines(entry)
boundary = next(start + i for i, line in enumerate(lines) if line.strip() == "pointer, code = receipt")
hits = 0
link, write = os.link, os.write

def interrupt():
    global hits
    hits += 1
    evidence.write_text(str(hits))
    signal.raise_signal(signal.SIGINT)

def at_link(*args, **kwargs):
    if stage == "before-link":
        interrupt()
    link(*args, **kwargs)
    if stage == "after-link":
        interrupt()

def notify(fd, data):
    if fd == 1:
        if stage == "notification-error":
            raise OSError("Injected notification I/O failure")
        if stage == "before-notification":
            interrupt()
    written = write(fd, data)
    if fd == 1 and stage == "after-notification":
        interrupt()
    return written

def trace(frame, event, arg):
    if stage == "receipt-established" and event == "return" and frame.f_code.co_name == "record_commit":
        interrupt()
    if frame.f_code is entry.__code__:
        if stage == "after-teardown" and event == "line" and frame.f_lineno == boundary:
            assert frame.f_locals["receipt"] is not None
            output = Path(sys.argv[sys.argv.index("--out") + 1])
            assert (output / "result.json").is_file() and not (output / "result.pending").exists()
            interrupt()
        if stage == "return" and event == "return":
            interrupt()
    return trace

if stage == "stdout-absent":
    assert sys.stdout is None and sys.__stdout__ is None
if stage == "stdout-closed":
    sys.stdout.close()
    assert sys.stdout.closed
os.link, os.write = at_link, notify
sys.settrace(trace)
code = tool["main"]()
if stage == "caller":
    interrupt()
if stage == "shutdown":
    def during_shutdown():
        assert signal.getsignal(signal.SIGINT) == signal.SIG_IGN
        interrupt()

    atexit.register(during_shutdown)
raise SystemExit(code)
""".replace("__FIXTURE_TOPOLOGY__", repr(self.topology()))
        signal_stages = (
            "before-link", "after-link", "receipt-established", "after-teardown",
            "before-notification", "after-notification", "return", "caller", "shutdown",
        )
        unavailable = ("stdout-absent", "stdout-closed", "closed-reader", "notification-error")
        for outcome, expected_exit in (("PASS", 0), ("FAIL", 1), ("BLOCKED", 2)):
            self.descriptor["results"].clear()
            self.descriptor["references"].clear()
            if outcome == "PASS":
                self.result(scope, "scope", "scope")
            elif outcome == "FAIL":
                self.result(inventory, "test-inventory", "failed", inventory_inputs=digests)
            else:
                self.ref("required", self.root / "missing-note")
            self.dump(self.record, self.descriptor)
            before = self.filesystem()
            for stage in ("normal", *signal_stages, *unavailable):
                with self.subTest(outcome=outcome, stage=stage):
                    out = self.output()
                    evidence = self.root / (out.name + "-signal")
                    args = [sys.executable, "-I", "-B", "-c", driver, str(self.source), stage, str(evidence),
                            "handoff", "--repo", str(self.repo), "--assignment", str(self.ap),
                            "--snapshot", str(self.snapshot), "--tree", self.tree,
                            "--record", str(self.record), "--out", str(out)]
                    if stage == "closed-reader":
                        reader, writer = os.pipe()
                        os.close(reader)
                        try:
                            process = subprocess.run(args, stdout=writer, stderr=subprocess.PIPE)
                        finally:
                            os.close(writer)
                    else:
                        options = {"preexec_fn": lambda: os.close(1)} if stage == "stdout-absent" else {}
                        process = subprocess.run(args, capture_output=True, **options)
                    self.assertEqual((process.returncode, process.stderr),
                                     (2 if stage == "before-link" else expected_exit, b""))
                    if stage in signal_stages:
                        self.assertEqual(evidence.read_text(), "1")
                    else:
                        self.assertFalse(evidence.exists())
                    seal = out / "result.json"
                    if stage == "before-link":
                        self.assertFalse(seal.exists())
                        self.assertTrue((out / "result.pending").is_file())
                        self.assertNotIn("result", json.loads(process.stdout))
                        self.assertEqual(json.loads(process.stdout)["mechanical_outcome"], "BLOCKED")
                        continue
                    self.assertEqual({p.name for p in out.iterdir()}, {"handoff.json", "handoff.txt", "result.json"})
                    final = self.read(seal)
                    report = self.read(out / "handoff.json")
                    self.assertEqual((final["mechanical_outcome"], report["mechanical_outcome"]), (outcome, outcome))
                    self.assertEqual(final["checks"], report["checks"])
                    self.assertEqual(report["complete"], outcome != "BLOCKED")
                    if stage in unavailable:
                        self.assertFalse(process.stdout)
                    else:
                        self.assertEqual(json.loads(process.stdout),
                                         dict(result=str(seal), mechanical_outcome=outcome))
            self.assertEqual(before, self.filesystem())

    def test_I3_F09_R5_refusal_with_unavailable_notification(self):
        self.candidate()
        self.dump(self.record, self.descriptor)
        driver = """
import io
import os
from pathlib import Path, PosixPath
import runpy
import signal
import sys

source = sys.argv.pop(1)
stage = sys.argv.pop(1)
transport = sys.argv.pop(1)
marker = Path(sys.argv.pop(1))
tool = runpy.run_path(source)
tool["execute_handoff"].__globals__["mount_table"] = lambda: __FIXTURE_TOPOLOGY__
write = os.write

def refuse_publication(*args, **kwargs):
    marker.write_text(stage)
    if stage == "prelink-interrupt":
        signal.raise_signal(signal.SIGINT)
        raise AssertionError("The precommit signal did not interrupt the link")
    raise PermissionError(13, "Injected publication failure")

def notify(fd, data):
    if fd != 1:
        return write(fd, data)
    if transport == "notification-error":
        marker.with_suffix(".notify").touch()
        raise OSError(5, "Injected notification I/O error")
    if transport == "short-write":
        marker.with_suffix(".notify").touch()
        return write(fd, data[:7])
    return write(fd, data)

if transport == "absent-stdout":
    assert sys.stdout is None and sys.__stdout__ is None
elif transport == "closed-stdout":
    sys.stdout.close()
    assert sys.stdout.closed
elif transport == "closed-reader-unbuffered":
    assert not isinstance(sys.stdout.buffer, io.BufferedWriter)
else:
    assert isinstance(sys.stdout.buffer, io.BufferedWriter)
if stage != "unsafe-destination":
    os.link = refuse_publication
os.write = notify
raise SystemExit(tool["main"]())
""".replace("__FIXTURE_TOPOLOGY__", repr(self.topology()))
        before = self.filesystem()
        descriptor = self.record.read_bytes()
        transports = ("healthy", "absent-stdout", "closed-stdout", "closed-reader",
                      "closed-reader-unbuffered", "notification-error", "short-write")
        for stage in ("unsafe-destination", "prelink-interrupt", "publication-error"):
            for transport in transports:
                with self.subTest(stage=stage, transport=transport):
                    separate = self.output()
                    marker = separate.with_suffix(".fault")
                    out = self.repo / "prohibited-output" if stage == "unsafe-destination" else separate
                    args = [sys.executable, "-I", "-B"]
                    if transport == "closed-reader-unbuffered":
                        args.append("-u")
                    args += ["-c", driver, str(self.source), stage, transport, str(marker),
                             "handoff", "--repo", str(self.repo), "--assignment", str(self.ap),
                             "--snapshot", str(self.snapshot), "--tree", self.tree,
                             "--record", str(self.record), "--out", str(out)]
                    if transport.startswith("closed-reader"):
                        reader, writer = os.pipe()
                        os.close(reader)
                        try:
                            process = subprocess.run(args, stdout=writer, stderr=subprocess.PIPE)
                        finally:
                            os.close(writer)
                    else:
                        options = {"preexec_fn": lambda: os.close(1)} if transport == "absent-stdout" else {}
                        process = subprocess.run(args, capture_output=True, **options)
                    self.assertEqual((process.returncode, process.stderr), (2, b""))
                    self.assertEqual(marker.with_suffix(".notify").exists(),
                                     transport in ("short-write", "notification-error"))
                    if transport in ("healthy", "short-write"):
                        diagnostic = json.loads(process.stdout)
                        self.assertEqual(set(diagnostic), {"command", "mechanical_outcome", "reason"})
                        self.assertEqual((diagnostic["command"], diagnostic["mechanical_outcome"]),
                                         ("handoff", "BLOCKED"))
                        reason = {
                            "unsafe-destination": "Output overlaps an explicit input",
                            "prelink-interrupt": "Handoff interrupted",
                            "publication-error": "PermissionError",
                        }
                        self.assertIn(reason[stage], diagnostic["reason"])
                    else:
                        self.assertFalse(process.stdout)
                    if stage == "unsafe-destination":
                        self.assertFalse(out.exists())
                        self.assertFalse(marker.exists())
                    else:
                        self.assertEqual(marker.read_text(), stage)
                        self.assertEqual({path.name for path in out.iterdir()},
                                         {"handoff.json", "handoff.txt", "result.pending"})
        self.assertEqual(self.filesystem(), before)
        self.assertEqual(self.record.read_bytes(), descriptor)

if __name__ == "__main__":
    unittest.main()
