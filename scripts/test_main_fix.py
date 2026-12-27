"""What scripts/main-fix.py merges by itself, and when it starts an agent."""

from datetime import datetime, timedelta, timezone
import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

spec = importlib.util.spec_from_file_location("main_fix", Path(__file__).with_name("main-fix.py"))
main_fix = importlib.util.module_from_spec(spec)
spec.loader.exec_module(main_fix)

TESTS = "crates/app/src/tests.rs"
BEFORE = """#[test]
fn waits() {
    let limit = 1;
    assert_eq!(
        wait(limit),
        3,
    );
}
"""


class ReviewTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.git("init", "-q")
        self.write(TESTS, BEFORE)
        self.write("crates/app/src/lib.rs", "pub fn wait() {}\n")
        self.base = self.commit()

    def git(self, *args):
        env = {**os.environ, "GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_SYSTEM": os.devnull}
        for name in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"):
            env.pop(name, None)
        return subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.com", *args],
                              cwd=self.root, env=env, check=True, capture_output=True, text=True).stdout

    def write(self, path, text):
        file = self.root / path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)

    def commit(self):
        self.git("add", "-A")
        self.git("commit", "-qm", "change")
        return self.git("rev-parse", "HEAD").strip()

    def reasons(self, path=TESTS, text=None):
        if text is not None:
            self.write(path, text)
        return main_fix.review(self.root, self.base, self.commit())

    def assert_held(self, reasons, says):
        self.assertTrue(any(says in reason for reason in reasons), reasons)

    def test_a_test_with_the_same_checks_may_merge(self):
        self.assertEqual(self.reasons(text=BEFORE.replace("limit = 1", "limit = 60")), [])

    def test_a_new_test_file_may_merge(self):
        self.assertEqual(self.reasons("crates/app/src/view/tests/more.rs", BEFORE), [])

    def test_anything_but_a_test_file_waits(self):
        for path in ("crates/app/src/lib.rs", ".github/workflows/ci.yml", ".config/nextest.toml", "Cargo.lock",
                     "scripts/test_ci_scope.py", "crates/app/src/testing.rs", "crates/app/src/contests.rs",
                     "crates/app/src/tests/golden.json", "ios/SheprdRemote/Tests.swift"):
            with self.subTest(path):
                self.assertIsNone(main_fix.TEST_FILE.fullmatch(path))
        self.assert_held(self.reasons("crates/app/src/lib.rs", "pub fn wait() { }\n"), "not a test file")

    def test_test_files_of_every_platform_are_known(self):
        for path in (TESTS, "crates/app/src/upload_tests.rs", "crates/app/src/script_tests/wsl.rs",
                     "crates/app/tests/cli.rs", "ios/SheprdRemoteCore/Tests/SheprdGitHubTests/ATests.swift",
                     "ios/SheprdRemoteTests/ATests.swift", "ios/SheprdRemoteUITests/ATests.swift",
                     "android/app/src/test/kotlin/org/ATest.kt",
                     "android/app/src/testDirectDebug/kotlin/org/ATest.kt"):
            with self.subTest(path):
                self.assertIsNotNone(main_fix.TEST_FILE.fullmatch(path))

    def test_a_changed_value_in_a_check_over_several_lines_waits(self):
        self.assert_held(self.reasons(text=BEFORE.replace("        3,", "        4,")), "a check")

    def test_a_removed_check_waits_even_when_commented_out(self):
        commented = "\n".join(f"// {line}" if line.startswith("    ") else line for line in BEFORE.split("\n"))
        self.assert_held(self.reasons(text=commented), "a check")

    def test_a_removed_or_renamed_test_waits(self):
        self.assert_held(self.reasons(text=BEFORE.replace("fn waits", "fn other")), "a function: `waits`")
        self.assert_held(self.reasons(text=BEFORE.replace("#[test]\n", "")), "a function: `waits`")

    def test_a_skipped_test_waits(self):
        for added in ("#[ignore]\n", "#[ignore = \"flaky\"]\n", "#[cfg(unix)]\n", "#[should_panic]\n"):
            with self.subTest(added):
                self.assert_held(self.reasons(text=added + BEFORE), "skip or loosen")
        self.assert_held(self.reasons(text=BEFORE.replace("    let", "    return;\n    let")), "skip or loosen")

    def test_an_early_return_of_a_value_or_a_label_waits(self):
        for early in ("return Ok(());", "return@runTest", "if slow() { return; }"):
            with self.subTest(early):
                self.assert_held(self.reasons(text=BEFORE.replace("    let", f"    {early}\n    let")), "skip or loosen")

    def test_a_return_behind_a_string_with_slashes_waits(self):
        hidden = '    let _ = " // "; return;\n    let'
        self.assert_held(self.reasons(text=BEFORE.replace("    let", hidden)), "skip or loosen")

    def test_a_check_cut_off_behind_a_comment_waits(self):
        cut = BEFORE.replace("    assert_eq!(", "    wait(1); // assert_eq!(")
        self.assert_held(self.reasons(text=cut), "a check")

    def test_a_skip_moved_from_one_test_to_another_waits(self):
        other = BEFORE.replace("waits", "other")
        self.write(TESTS, "#[ignore]\n" + BEFORE + other)
        self.base = self.commit()
        self.assert_held(self.reasons(text=BEFORE + "#[ignore]\n" + other), "skip or loosen")

    def test_changed_cases_wait(self):
        cases = BEFORE.replace("#[test]", "#[rstest]\n#[case(1, 3)]")
        self.write(TESTS, cases)
        self.base = self.commit()
        self.assert_held(self.reasons(text=cases.replace("(1, 3)", "(1, 4)")), "a function: `waits`")

    def test_changed_cases_over_several_lines_wait(self):
        for mark, path in (("#[case(\n    1,\n    3,\n)]", TESTS),
                           ("@Test(arguments: [\n    1,\n    3,\n])", "ios/SheprdRemoteTests/ATests.swift")):
            with self.subTest(path):
                cases = BEFORE.replace("#[test]", mark)
                self.write(path, cases)
                self.base = self.commit()
                self.assert_held(self.reasons(path, cases.replace("    3,\n", "    4,\n", 1)), "a function: `waits`")
                self.assert_held(self.reasons(path, cases.replace("    3,\n", "", 1)), "a function: `waits`")

    def test_a_check_with_a_bracket_or_quote_in_a_comment_is_read_whole(self):
        for comment in ("// 1) first", '// the "last', "// {"):
            with self.subTest(comment):
                text = BEFORE.replace("wait(limit),", f"wait(limit), {comment}")
                self.write(TESTS, text)
                self.base = self.commit()
                self.assert_held(self.reasons(text=text.replace("        3,", "        4,")), "a check")

    def test_a_check_moved_to_another_test_waits(self):
        other = "#[test]\nfn other() {\n    run();\n    assert!(ready());\n}\n"
        self.write(TESTS, BEFORE + other)
        self.base = self.commit()
        self.write(TESTS, BEFORE.replace("    let", "    assert!(ready());\n    let") + other.replace(
            "    assert!(ready());\n", ""))
        self.assert_held(self.reasons(), "a check: `assert ! ( ready ( ) )")

    def test_a_bracket_or_quote_in_a_literal_hides_nothing(self):
        for literal in ("')'", "'\"'", "'\\''", "b'('", 'r#"a " ) "#', '") // "', "'\\u{29}'"):
            with self.subTest(literal):
                text = BEFORE.replace("wait(limit),", f"text.find({literal}),")
                self.write(TESTS, text)
                self.base = self.commit()
                self.assertEqual(self.reasons(text=text.replace("limit = 1", "limit = 2")), [])
                self.assert_held(self.reasons(text=text.replace("        3,", "        4,")), "a check")

    def test_a_check_moved_and_wrapped_differently_waits(self):
        other = "#[test]\nfn other() {\n    run();\n}\n"
        self.write(TESTS, BEFORE + other)
        self.base = self.commit()
        check = BEFORE[BEFORE.index("    assert_eq!"):BEFORE.index("}\n")]
        self.assert_held(self.reasons(text=BEFORE.replace(check, "") + other.replace(
            "run();", "run();\n    assert_eq!(wait(limit), 3);")), "a check")

    def test_a_function_put_between_a_test_and_its_attribute_waits(self):
        self.assert_held(self.reasons(text=BEFORE.replace("#[test]\n", "#[test]\nfn empty() {}\n")),
                         "a function: `waits`")

    def test_every_attribute_on_a_line_counts(self):
        text = BEFORE.replace("#[test]", "#[test] #[case(\n    1,\n    3,\n)]")
        self.write(TESTS, text)
        self.base = self.commit()
        self.assert_held(self.reasons(text=text.replace("    3,\n)]", "    4,\n)]")), "a function: `waits`")

    def held_edit(self, path, text, old, new, says):
        self.assertEqual(text.count(old), 1)
        self.write(path, text)
        self.base = self.commit()
        self.assert_held(self.reasons(path, text.replace(old, new)), says)

    def test_kotlin_names_in_backticks_are_told_apart(self):
        path = "android/app/src/test/kotlin/org/ATest.kt"
        text = "class A {\n    @Test\n    fun `waits for it`() {\n        run()\n        assertEquals(3, wait())\n    }\n}\n"
        self.held_edit(path, text, "waits for it", "does not", "a function: ``waits for it``")
        self.held_edit(path, text, "        assertEquals", "    }\n    fun `more`() {\n        assertEquals", "a check")

    def test_the_condition_a_check_runs_on_counts(self):
        def rust(line):
            return "#[test]\nfn waits() {\n    let got = wait();\n    " + line + "\n}\n"

        self.held_edit(TESTS, rust("if got != 3 { panic!(); }"), "!= 3", "!= 4", "changes, moves or removes a")
        self.held_edit(TESTS, rust("if got == 3 { run(); } else { panic!(); }"), "== 3", "== 4", "changes, moves or removes a")
        self.held_edit(TESTS, rust("let Some(3) = got else { panic!() };"), "Some(3)", "Some(4)", "changes, moves or removes a")
        self.held_edit(TESTS, rust("match got { 3 => {} _ => panic!() }"), "match got", "match 3", "changes, moves or removes a")
        swift = "func testWaits() {\n    guard ready,\n          got == 3 else {\n        XCTFail()\n        return\n    }\n}\n"
        self.held_edit("ios/SheprdRemoteTests/ATests.swift", swift, "guard ready", "guard true", "changes, moves or removes a")

    def test_a_branch_that_leads_to_a_check_waits_when_it_changes(self):
        says = "which checks run"
        rust = "#[test]\nfn waits() {\n    match wait() {\n        3 => {}\n        _ => panic!(),\n    }\n}\n"
        self.held_edit(TESTS, rust, "3 =>", "3 | 4 =>", says)
        path = "android/app/src/test/kotlin/org/ATest.kt"
        kotlin = "class A {\n    @Test\n    fun waits() {\n        run()\n        if (got != 3)\n            fail()\n    }\n}\n"
        self.held_edit(path, kotlin, "!= 3", "!= 4", says)
        self.held_edit(path, kotlin, "        run()\n", "        run()\n        if (slow)\n", says)
        when = "class A {\n    fun waits() {\n        when (got) {\n            3 -> {}\n            else -> fail()\n        }\n    }\n}\n"
        self.held_edit(path, when, "3 ->", "3, 4 ->", says)
        self.held_edit(path, kotlin, "        run()\n", "        run()\n        if (slow) // why\n", says)
        for file, text, old, arm in ((TESTS, rust, "        3 => {}\n", "        4 => {}\n"),
                                     (path, when, "            3 -> {}\n", "            4 -> {}\n")):
            self.held_edit(file, text, old, old + arm, says)
        wrapped = kotlin.replace("(got != 3)", "(\n            ready &&\n            got != 3\n        )")
        self.held_edit(path, wrapped, "got != 3", "got != 4", "a condition")
        self.held_edit(path, wrapped, "            ready &&\n", "", "a condition")
        swift = "func testWaits() {\n    switch got {\n    case 3: break\n    default: XCTFail()\n    }\n}\n"
        self.held_edit("ios/SheprdRemoteTests/ATests.swift", swift, "case 3:", "case 3, 4:", says)
        self.held_edit("ios/SheprdRemoteTests/ATests.swift", swift, "    default", "    case 4: break\n    default", says)

    def test_a_check_wrapped_in_a_condition_waits(self):
        text = BEFORE.replace("    assert_eq!", "    if false {\n    assert_eq!").replace("    );\n", "    );\n    }\n")
        self.assert_held(self.reasons(text=text), "which checks run")

    def test_a_changed_helper_or_constant_waits(self):
        rust = "const WANT: u8 = 3;\nfn got() -> u8 {\n    wait(1)\n}\n" + BEFORE
        self.held_edit(TESTS, rust, "wait(1)", "3", "a helper")
        self.held_edit(TESTS, rust, "u8 = 3", "u8 = 4", "a constant")
        kotlin = "class A {\n    private fun got() = wait(1)\n    @Test\n    fun waits() {\n        run(1)\n    }\n}\n"
        self.held_edit("android/app/src/test/kotlin/org/ATest.kt", kotlin, "wait(1)", "3", "a helper")
        swift = "private func got() -> Int {\n    wait(1)\n}\nfunc testWaits() {\n    run(1)\n}\n"
        self.held_edit("ios/SheprdRemoteTests/ATests.swift", swift, "wait(1)", "3", "a helper")
        self.held_edit(TESTS, BEFORE + "const WANT: u8 = 3;\n", "u8 = 3", "u8 = 4", "a constant")

    def test_a_helper_named_like_a_test_is_still_one(self):
        self.held_edit(TESTS, "#[cfg(test)]\nfn test_got() -> u8 {\n    wait(1)\n}\n" + BEFORE, "wait(1)", "3", "a helper")
        swift = "func testGot(_ at: Int) -> Int {\n    wait(at)\n}\n"
        self.held_edit("ios/SheprdRemoteTests/ATests.swift", swift, "wait(at)", "3", "a helper")
        for returns in ("-> Int", "throws -> Int", "async throws -> Int"):
            swift = f"func testGot() {returns} {{\n    wait(1)\n}}\n"
            self.held_edit("ios/SheprdRemoteTests/ATests.swift", swift, "wait(1)", "3", "a helper")
        # A real test may change what is not a check.
        swift = "func testGot() async throws {\n    run(1)\n}\n"
        self.write("ios/SheprdRemoteTests/ATests.swift", swift)
        self.base = self.commit()
        self.assertEqual(self.reasons("ios/SheprdRemoteTests/ATests.swift", swift.replace("run(1)", "run(2)")), [])

    def test_a_kotlin_helper_over_several_lines_is_read_whole(self):
        path = "android/app/src/test/kotlin/org/ATest.kt"
        text = "class A {\n    fun got() =\n        wait(1)\n            .also { run(2) }\n            .value()\n}\n"
        for old, new in (("wait(1)", "3"), ("run(2)", "run(3)"), ("value()", "other()")):
            with self.subTest(old):
                self.held_edit(path, text, old, new, "a helper")
        for text in ("fun got() = object : Api {\n    val x = wait(1)\n}\n",
                     "fun got() = Foo::class.java.make(this@A, wait(1))\n",
                     "fun got() =\n    object : Api {\n        val x = wait(1)\n    }\n",
                     "fun got() =\n    data.map { wait(1) }\n",
                     "fun got() = 2 *\n    wait(1)\n", "fun got() = one() // why\n    + wait(1)\n",
                     "fun got() =\n    if (ready)\n        one()\n    else\n        wait(1)\n"):
            with self.subTest(text):
                self.held_edit(path, text, "wait(1)", "3", "a helper")

    def test_code_it_cannot_read_waits(self):
        self.assert_held(self.reasons(text=BEFORE + 'const A: &str = "open;\n'), "cannot read")

    def test_a_deleted_moved_or_linked_test_waits(self):
        (self.root / TESTS).unlink()
        self.assert_held(self.reasons(), "deleted")
        (self.root / TESTS).symlink_to("lib.rs")
        self.assert_held(self.reasons(), "replaced")

    def test_a_test_made_executable_waits(self):
        (self.root / TESTS).chmod(0o755)
        self.assert_held(self.reasons(), "plain file")

    def test_a_large_or_empty_change_waits(self):
        self.assertEqual(main_fix.review(self.root, self.base, self.base), ["it changes nothing"])
        self.assert_held(self.reasons(text=BEFORE + "// more\n" * 401), "401 lines")


NOW = datetime(2026, 12, 27, 14, tzinfo=timezone.utc)


class NeededTest(unittest.TestCase):
    def run_of(self, conclusion, created="2026-12-27T10:00:00Z", sha="bad"):
        return {"conclusion": conclusion, "createdAt": created, "headSha": sha, "url": f"https://x/{sha}"}

    def test_only_the_newest_finished_run_counts(self):
        runs = {"CI": [self.run_of("failure"), self.run_of("success", "2026-12-27T11:00:00Z"),
                       self.run_of("cancelled", "2026-12-27T12:00:00Z"), self.run_of("", "2026-12-27T13:00:00Z")]}
        self.assertEqual(main_fix.broken(runs, [], None, NOW), [])
        runs["CI"].append(self.run_of("timed_out", "2026-12-27T12:30:00Z", "worse"))
        self.assertEqual([item["sha"] for item in main_fix.broken(runs, [], None, NOW)], ["worse"])

    def test_a_merged_fix_is_waited_for_until_main_ran_with_it(self):
        runs = {"CI": [self.run_of("failure")], "iOS": [self.run_of("failure")]}
        fix = {"body": "x\n<!-- main-fix: CI -->\n", "mergeCommit": {"oid": "fix"},
               "mergedAt": "2026-12-27T13:00:00Z"}
        self.assertEqual([item["workflow"] for item in main_fix.broken(runs, [fix], lambda *_: False, NOW)], ["iOS"])
        self.assertEqual(len(main_fix.broken(runs, [fix], lambda *_: True, NOW)), 2)

    def test_a_merged_fix_that_started_no_run_is_not_waited_for_forever(self):
        fix = {"body": "<!-- main-fix: iOS -->", "mergeCommit": {"oid": "fix"}, "mergedAt": "2026-12-27T13:00:00Z"}
        runs = {"iOS": [self.run_of("failure")]}
        self.assertEqual(main_fix.broken(runs, [fix], lambda *_: False, NOW), [])
        later = NOW + timedelta(hours=4)
        self.assertEqual(len(main_fix.broken(runs, [fix], lambda *_: False, later)), 1)

    def test_the_body_names_the_workflows_it_fixes(self):
        failed = [{"workflow": "CI", "sha": "a" * 40, "url": "u"}, {"workflow": "iOS", "sha": "b" * 40, "url": "u"}]
        self.assertEqual(main_fix.fixed_workflows(main_fix.body(failed, [])), ["CI", "iOS"])
        self.assertIn("Needs a person", main_fix.body(failed, ["why"]))


class OpenTest(unittest.TestCase):
    def commands(self, existing):
        with mock.patch.object(main_fix, "gh_json", return_value=existing), \
                mock.patch.object(main_fix.subprocess, "run"), \
                mock.patch.object(main_fix, "run", return_value="https://x/pull/7\n") as run:
            self.assertEqual(main_fix.open_pull_request("branch", "title", "text"), 7)
        return [call.args for call in run.call_args_list]

    def test_a_draft_left_by_a_failed_try_is_labeled_and_made_ready(self):
        edit, ready = self.commands([{"number": 7, "isDraft": True}])
        self.assertEqual(edit[:3], ("gh", "pr", "edit"))
        self.assertIn(main_fix.FULL_CI, edit)
        self.assertEqual(ready[:3], ("gh", "pr", "ready"))
        self.assertEqual(len(self.commands([{"number": 7, "isDraft": False}])), 1)

    def test_a_new_one_starts_as_a_draft_so_its_labels_count(self):
        create, ready = self.commands([])
        self.assertIn("--draft", create)
        self.assertEqual(ready[:3], ("gh", "pr", "ready"))


class CheckoutTest(unittest.TestCase):
    LISTED = ("worktree /a\nHEAD 1\nbranch refs/heads/main\n\n"
              "worktree /b\nHEAD 1\nbranch refs/heads/automate/fix-main-ci-9-2\n\n"
              "worktree /c\nHEAD 1\nbranch refs/heads/automate/fix-main-ci-10-2\n")

    def checkout(self, run):
        with mock.patch.object(main_fix, "git", return_value=self.LISTED), \
                mock.patch.dict(os.environ, {"HERDR_AUTOMATION_RUN": run}):
            return main_fix.agent_checkout()

    def test_only_this_runs_worktree_is_landed(self):
        self.assertEqual(self.checkout("10"), ("/c", "automate/fix-main-ci-10-2"))
        with self.assertRaises(main_fix.Stop):
            self.checkout("11")


def check(name, conclusion, started="1", workflow="CI"):
    return {"__typename": "CheckRun", "workflowName": workflow, "name": name, "startedAt": started,
            "status": "COMPLETED" if conclusion else "IN_PROGRESS", "conclusion": conclusion}


GATE = check(main_fix.REQUIRED_CHECK, "SUCCESS")


class WaitTest(unittest.TestCase):
    def wait(self, *reads):
        reads = [{"state": "OPEN", "headRefOid": "h", "mergeable": "MERGEABLE", "url": "u", **read} for read in reads]
        served = iter(reads)
        main_fix.wait_for_checks(1, "h", len(reads), lambda _: next(served), lambda _: None)
        return next(served, None)

    def test_it_needs_the_required_check(self):
        self.assertEqual(main_fix.summarize([]), ([main_fix.REQUIRED_CHECK], []))
        self.assertEqual(main_fix.summarize([GATE]), ([], []))

    def test_the_newest_attempt_counts_and_a_cancelled_one_is_pending(self):
        pending, failed = main_fix.summarize([GATE, check("iOS", "FAILURE"), check("iOS", "SUCCESS", "2"),
                                              check("Lint", "CANCELLED")])
        self.assertEqual((pending, failed), (["Lint"], []))

    def test_it_returns_after_several_green_reads(self):
        green = {"statusCheckRollup": [GATE]}
        self.assertIsNone(self.wait(green, green, green))
        late = {"statusCheckRollup": [GATE, check("Build", None, workflow="Android")]}
        self.assertIsNone(self.wait(green, green, late, green, green, green))

    def test_it_stops_for_a_failure_a_new_commit_or_a_conflict(self):
        green = {"statusCheckRollup": [GATE]}
        for read, says in (({"statusCheckRollup": [GATE, check("Build", "FAILURE")]}, "failed: Build"),
                           ({**green, "headRefOid": "other"}, "another commit"),
                           ({**green, "mergeable": "CONFLICTING"}, "conflicts"),
                           ({**green, "state": "CLOSED"}, "is closed")):
            with self.subTest(says), self.assertRaisesRegex(main_fix.Stop, says):
                self.wait(read)

    def test_it_hears_of_every_failure_at_once(self):
        with self.assertRaisesRegex(main_fix.Stop, "failed: A, B"):
            self.wait({"statusCheckRollup": [GATE, check("A", "FAILURE"), check("B", None)]},
                      {"statusCheckRollup": [GATE, check("A", "FAILURE"), check("B", "FAILURE", "2")]})


if __name__ == "__main__":
    unittest.main()
