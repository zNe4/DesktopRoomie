"""Synthetic I1 contract tests. Independent Git index/tree and filesystem oracles."""
import contextlib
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


if __name__ == "__main__":
    unittest.main()
