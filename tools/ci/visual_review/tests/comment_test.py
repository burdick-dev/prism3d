import unittest
from dataclasses import replace
from xml.etree import ElementTree

from tools.ci.visual_review import comment
from tools.ci.visual_review.rules import Advice, Assessment, Finding, Note, Reason, Review
from tools.ci.visual_review.tests.evidence_test import PR
from tools.ci.visual_review.tests.rules_test import COLOR

PHONE = replace(COLOR, profile="phone-dark")


def table(body: str) -> list[tuple[str, ...]]:
    visible = body.split("<details>", 1)[0]
    lines = (line for line in visible.splitlines() if line.startswith("|"))
    return [tuple(cell.strip(" `") for cell in line[1:-1].split("|")) for line in lines]


def accordions(body: str) -> list[ElementTree.Element]:
    return ElementTree.fromstring(f"<review>{body}</review>").findall("details")


class Comment(unittest.TestCase):
    def test_visible_overview_counts_all_three_verdicts_by_capture_with_failures_first(self) -> None:
        review = Review(
            (
                Finding(COLOR, Reason.FIGMA),
                Finding(PHONE, Reason.CODE),
                Finding(replace(COLOR, name="padding"), Reason.INTENDED, "writer"),
                Finding(replace(PHONE, name="border-color"), Reason.CODE, assessment=Assessment(Advice.SIDE_EFFECT)),
                Finding(replace(PHONE, element="", name="image"), Reason.UNEXPLAINED),
            )
        )
        body = comment.body(PR, review)
        self.assertEqual(body.splitlines()[0].split(" · ")[0], "## 🔴 Fail")
        columns, _, *rows = table(body)
        self.assertEqual(columns[1:], ("🔴 Fail", "🟡 Neutral", "🟢 Pass"))
        self.assertEqual(rows, [("fleet/phone-dark", "2", "1", "0"), ("fleet/desktop-light", "0", "1", "1")])

    def test_each_capture_has_one_closed_accordion_with_its_own_screenshots_and_findings(self) -> None:
        phone_picture = replace(PHONE, element="", name="image")
        review = Review((Finding(COLOR, Reason.FIGMA), Finding(phone_picture, Reason.UNEXPLAINED)))
        _, phone, desktop = accordions(comment.body(PR, review))
        self.assertEqual((phone.attrib, desktop.attrib), ({}, {}))
        self.assertEqual(phone.findtext("summary"), "🔴 Fail · fleet/phone-dark")
        self.assertEqual(desktop.findtext("summary"), "🟢 Pass · fleet/desktop-light")
        for section, profile in ((phone, "phone-dark"), (desktop, "desktop-light")):
            text = section[0].tail or ""
            self.assertEqual(text.split("`")[1:4:2], [f"before/fleet/{profile}.png", f"after/fleet/{profile}.png"])
        self.assertEqual((phone[0].tail or "").split("```")[1].strip(), f"/visual intended {phone_picture.key}")
        self.assertEqual((desktop[0].tail or "").split("```")[1::2], [])

    def test_reviews_without_findings_show_the_verdict_without_an_empty_table_or_accordion(self) -> None:
        for review, verdict in (
            (Review(), "🟢 Pass"),
            (Review(note=Note.SKIPPED), "🟢 Pass"),
            (Review(note=Note.REPORT), "🟡 Neutral"),
        ):
            with self.subTest(note=review.note):
                body = comment.body(PR, review)
                self.assertEqual(body.splitlines()[0].split(" · ")[0], f"## {verdict}")
                self.assertEqual(table(body), [])
                self.assertEqual(accordions(body), [])

    def test_oversized_reports_keep_full_counts_and_prioritize_complete_failure_details(self) -> None:
        large = tuple(
            Finding(replace(COLOR, name=f"property-{i}", before="a" * 70, after="b" * 70), Reason.CODE)
            for i in range(400)
        )
        review = Review((Finding(COLOR, Reason.UNEXPLAINED), *large, Finding(PHONE, Reason.UNEXPLAINED)))
        body = comment.body(PR, review)
        self.assertLessEqual(len(body.encode()), 60_000)
        self.assertEqual(
            table(body)[2:], [("fleet/desktop-light", "1", "400", "0"), ("fleet/phone-dark", "1", "0", "0")]
        )
        _, desktop, phone = accordions(body)
        self.assertEqual(
            [(section[0].tail or "").split("```")[1].strip() for section in (desktop, phone)],
            [f"/visual intended {COLOR.key}", f"/visual intended {PHONE.key}"],
        )
