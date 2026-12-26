import base64
import json
import os
import tarfile
import unittest
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.visual_review import anthropic, evidence, github, https
from tools.ci.visual_review.github import Document, Target
from tools.ci.visual_review.report import CAPTURES, MAX_JSON, read_report
from tools.ci.visual_review.rules import Advice, Note, Reason, Review, Skip, Verdict
from tools.ci.visual_review.tests.rules_test import CARD, COLOR, NEW, OLD
from tools.design.figma_tokens import to_text
from tools.e2e.visual import SCREENS
from tools.e2e.visual_report import write_report

BASE = "a" * 40
MERGE = "b" * 40
PR = Target(17, "c" * 40, MERGE, "d" * 32)
CONFIG = {
    "VISUAL_REVIEW_PROVIDER": "anthropic",
    "VISUAL_REVIEW_FEDERATION_RULE": "fdrl_fixture",
    "VISUAL_REVIEW_ORGANIZATION": "00000000-0000-0000-0000-000000000000",
}
TOKEN_PATH = "shared/web/figma-tokens.json"
SUCCESS = {"Result": "succeeded", "FinishedSubStatus": "executed"}


class ReaderCredentials(unittest.TestCase):
    def test_rwx_receives_only_its_read_token_and_not_the_github_writer(self) -> None:
        root = Path(self.enterContext(TemporaryDirectory()))
        tool = root / "rwx"
        tool.write_text(
            '#!/bin/sh\n[ "$RWX_ACCESS_TOKEN" = reader ] || exit 1\n'
            'withheld="$GITHUB_TOKEN$ACTIONS_ID_TOKEN_REQUEST_TOKEN$ACTIONS_ID_TOKEN_REQUEST_URL"\n'
            'if [ -z "$withheld" ] && [ "$#" = 3 ]; then echo true; else echo false; fi\n'
        )
        tool.chmod(0o755)
        runner = {"ACTIONS_ID_TOKEN_REQUEST_TOKEN": "identity", "ACTIONS_ID_TOKEN_REQUEST_URL": "https://runner"}
        with patch.dict(os.environ, runner, PATH=str(root), RWX_ACCESS_TOKEN="reader", GITHUB_TOKEN="writer"):
            self.assertIs(json.loads(evidence.rwx("results", PR.run_id, "--json")), True)
        with patch.dict(os.environ, PATH=str(root), RWX_ACCESS_TOKEN=""), self.assertRaises(ValueError):
            evidence.rwx("results", PR.run_id, "--json")


class Evidence(unittest.TestCase):
    def setUp(self) -> None:
        self.enterContext(patch.dict(os.environ, VISUAL_REVIEW_FEDERATION_RULE=""))
        self.root = Path(self.enterContext(TemporaryDirectory()))
        self.report = self.root / "report"
        self.paper = self.root / "after/fleet/desktop-light"
        self.run_info: Document = {
            "RunID": PR.run_id,
            "RepositorySlug": "burdick-dev/prism3d",
            "DefinitionPath": ".rwx/benchmark.yml",
            "Trigger": "github.pull_request",
            "CommitSha": PR.head,
            "Init": {"pr-number": "17", "head-sha": PR.head, "merge-sha": "refs/pull/17/merge"},
            "Tasks": [{"Key": key, "Status": SUCCESS} for key in ("selection", "visual-report")],
        }
        self.artifacts = {"merge": f"{MERGE} {BASE} {PR.head}", "selection": "checks=[]\nvisual=true\n"}
        self.files = [{"filename": CARD}]
        self.parents = [BASE, PR.head]
        self.enterContext(patch.object(github, "request", self.read))
        self.enterContext(patch.object(evidence, "rwx", self.cli))
        for screen in SCREENS:
            for profile in ("desktop-light", "phone-dark"):
                for side in ("before", "after"):
                    path = self.root / side / screen / profile
                    path.parent.mkdir(parents=True, exist_ok=True)
                    path.with_suffix(".png").write_bytes(b"original")
                    self.record(path, COLOR.before)
        self.record(self.paper, COLOR.after)
        self.render()

    def record(self, path: Path, color: str) -> None:
        # Reduced from a local run-visual comparison with --muted on .printers-card-name.
        row = {"sources": [CARD], "properties": {"color": color, "font-size": "18px"}}
        path.with_suffix(".json").write_text(json.dumps({"printer-name": row}))

    def render(self) -> None:
        write_report(self.root, self.report, BASE, SCREENS)

    def read(self, path: str) -> Document:
        if path == "issues/42":
            return {"title": "Change the card layout", "body": "Move the controls."}
        if path == f"compare/{BASE}...main?per_page=1&page=2":
            return {"status": "ahead"}
        if path == f"commits/{MERGE}?per_page=100&page=1":
            return {"files": self.files, "parents": [{"sha": sha} for sha in self.parents]}
        exports = {f"contents/{TOKEN_PATH}?ref={BASE}": OLD, f"contents/{TOKEN_PATH}?ref={MERGE}": NEW}
        data = to_text(exports[path]).encode()
        return {"encoding": "base64", "size": len(data), "content": base64.b64encode(data).decode()}

    def cli(self, *args: str) -> str:
        match args:
            case ("results", PR.run_id, "--json"):
                return json.dumps(self.run_info)
            case ("artifacts", "download", PR.run_id, "--task", "selection", key, "--output", path):
                Path(path).write_text(self.artifacts[key])
            case ("artifacts", "download", PR.run_id, "--task", "visual-report", "visual-report", "--output", path):
                with tarfile.open(path, "w") as archive:
                    archive.add(self.report, arcname=".")
            case _:
                raise AssertionError(args)
        return ""

    def test_exact_merge_token_diff_beats_changed_source(self) -> None:
        self.files.append({"filename": TOKEN_PATH})
        (change,) = evidence.review(PR, {}).findings
        self.assertEqual((change.change, change.reason), (COLOR, Reason.FIGMA))

    def test_a_change_to_every_measurement_on_every_screen_still_fits_the_reader(self) -> None:
        sources = [CARD, *(f"apps/printers/web/src/elements/card/a-long-source-name-{i}.css" for i in range(4))]
        for screen, profile in CAPTURES:
            for side, value in (("before", "0px none rgb(35, 38, 45)"), ("after", "0px none rgb(95, 100, 110)")):
                row = {"sources": sources, "properties": {f"border-property-{i}": value for i in range(21)}}
                path = self.root / side / screen / f"{profile}.json"
                path.write_text(json.dumps({f"mapped-element-{i}": row for i in range(8)}))
        self.render()
        self.assertEqual(len(evidence.review(PR, {}).findings), len(CAPTURES) * 8 * 21)

    def test_verified_code_changes_receive_advice_but_the_provider_cannot_erase_an_unexplained_failure(self) -> None:
        self.files[0]["patch"] = "@@ -1 +1 @@\n-.card {display:grid}\n+.card {display:flex}"
        for side in ("before", "after"):
            (self.root / side / "fleet/desktop-light.png").write_bytes(b"\x89PNG\r\n\x1a\n" + side.encode())
        self.render()
        self.enterContext(patch.dict(os.environ, CONFIG))
        self.enterContext(patch.object(anthropic, "runner_token", return_value="runner.token.1"))
        self.enterContext(patch.object(https, "send", return_value=b'{"access_token": "fixture"}'))
        node = {"number": 42, "repository": {"nameWithOwner": "burdick-dev/prism3d"}}
        pull = {"body": "Layout", "closingIssuesReferences": {"totalCount": 1, "nodes": [node]}}
        self.enterContext(patch.object(github, "linked", return_value=pull))
        post = self.enterContext(patch.object(anthropic, "post"))
        row = {"id": COLOR.key, "advice": "side_effect", "summary": "Unexpected color change."}
        block = {"type": "text", "text": json.dumps({"results": [row]})}
        post.return_value = json.dumps({"stop_reason": "end_turn", "content": [block]}).encode()
        reviewed = evidence.review(PR, {})
        self.assertEqual(reviewed.verdict, Verdict.FAIL)
        self.assertEqual(reviewed.findings[0].assessment.advice, Advice.SIDE_EFFECT)
        post.side_effect = TimeoutError
        failed = evidence.review(PR, {})
        self.assertEqual(failed.verdict, Verdict.NEUTRAL)
        self.assertEqual(failed.findings[0].assessment.skip, Skip.PROVIDER)
        self.files.clear()
        self.assertEqual(evidence.review(PR, {}).verdict, Verdict.FAIL)

    def test_noncanonical_size_groups_are_not_silently_rewritten(self) -> None:
        for group, entry in (("space", "16"), ("radius", "pill")):
            document = json.loads(to_text(NEW))
            document[group][entry]["$unrecognized"] = True
            data = json.dumps(document).encode()
            response = {"encoding": "base64", "size": len(data), "content": base64.b64encode(data).decode()}
            with patch.object(github, "request", return_value=response), self.assertRaises(ValueError):
                evidence.tokens(MERGE)

    def test_image_only_uses_profile_mapping_and_new_bytes_revoke_intent(self) -> None:
        self.record(self.paper, COLOR.before)
        self.paper.with_suffix(".png").write_bytes(b"first")
        self.render()
        (item,) = evidence.review(PR, {}).findings
        self.assertEqual((item.change.name, item.reason), ("image", Reason.CODE))
        self.files.clear()
        intent = {item.change.key: "writer"}
        self.assertEqual(evidence.review(PR, intent).verdict, Verdict.NEUTRAL)
        self.paper.with_suffix(".png").write_bytes(b"second")
        self.render()
        self.assertEqual(evidence.review(PR, intent).verdict, Verdict.FAIL)

    def test_only_an_explicit_skip_without_web_edits_counts_as_no_render(self) -> None:
        self.artifacts["selection"] = "visual=false"
        self.assertEqual(evidence.review(PR, {}), Review(note=Note.SELECTION))
        self.files.clear()
        self.assertEqual(evidence.review(PR, {}), Review(note=Note.SKIPPED))
        self.artifacts["selection"] = ""
        self.assertEqual(evidence.review(PR, {}), Review(note=Note.RUN))

    def test_wrong_run_or_cancelled_task_is_not_evidence(self) -> None:
        for field, value in (("Trigger", "cli"), ("RunID", "0" * 32), ("TargetedTaskKeys", ["selection"])):
            with patch.dict(self.run_info, {field: value}):
                self.assertEqual(evidence.review(PR, {}), Review(note=Note.RUN))
        self.run_info["Tasks"][1]["Status"] = {"Result": "cancelled"}
        self.assertEqual(evidence.review(PR, {}), Review(note=Note.REPORT))

    def test_rejects_stale_head_and_wrong_parent_order(self) -> None:
        with patch.dict(self.artifacts, merge=f"{MERGE} {BASE} {BASE}"):
            self.assertEqual(evidence.review(PR, {}), Review(note=Note.MERGE))
        self.parents.reverse()
        self.assertEqual(evidence.review(PR, {}), Review(note=Note.MERGE))

    def test_a_run_for_an_old_test_merge_cannot_publish_a_verdict_on_the_current_merge(self) -> None:
        old = f"{'0' * 40} {BASE} {PR.head}"
        with patch.dict(self.artifacts, merge=old), self.assertRaises(evidence.StaleMergeError):
            evidence.review(PR, {})

    def test_report_base_missing_capture_links_and_bad_json_are_neutral_until_repaired(self) -> None:
        report = self.report / "report.json"
        for data in ("{", '{"version":1,"changes":[]}', report.read_text().replace(BASE, MERGE)):
            report.write_text(data)
            self.assertEqual(evidence.review(PR, {}), Review(note=Note.REPORT))
        self.render()
        first = self.report / "before/fleet/desktop-light.png"
        first.unlink()
        self.assertEqual(evidence.review(PR, {}), Review(note=Note.REPORT))
        first.symlink_to(self.paper.with_suffix(".png"))
        self.assertEqual(evidence.review(PR, {}), Review(note=Note.REPORT))
        first.unlink()
        self.render()
        self.assertEqual(evidence.review(PR, {}).verdict, Verdict.NEUTRAL)
        self.assertEqual(evidence.review(PR, {}).findings[0].reason, Reason.CODE)

    def test_extra_duplicate_or_oversized_entries_never_become_a_pass(self) -> None:
        self.record(self.paper, COLOR.before)
        self.render()
        archive = self.root / "visual.tar"
        report = self.report / "report.json"
        for name in ("../file", "report.json"):
            with tarfile.open(archive, "w") as bundle:
                bundle.add(self.report, arcname=".")
                bundle.add(report, arcname=name)
            with self.assertRaises(KeyError):
                read_report(archive, BASE)
        report.write_bytes(report.read_bytes() + b" " * MAX_JSON)
        self.assertEqual(evidence.review(PR, {}), Review(note=Note.REPORT))

    def test_empty_report_must_agree_with_measurements(self) -> None:
        report = self.report / "report.json"
        report.write_text(json.dumps({"version": 1, "base": BASE, "changes": []}))
        self.assertEqual(evidence.review(PR, {}), Review(note=Note.REPORT))
        self.record(self.paper, COLOR.before)
        self.render()
        self.assertEqual(evidence.review(PR, {}), Review())
