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


if __name__ == "__main__":
    unittest.main()
