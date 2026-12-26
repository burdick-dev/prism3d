import unittest
from dataclasses import replace

from tools.ci.visual_review.figma import TokenDiff
from tools.ci.visual_review.rules import Advice, Assessment, Change, Finding, Note, Reason, Review, Verdict, classify
from tools.design.figma_tokens import Color, Size, TextStyle, Tokens

CARD = "apps/printers/web/src/elements/card/card.css"
COLOR = Change(
    "fleet", "desktop-light", "printer-name", "color", "rgb(35, 38, 45)", "rgb(95, 100, 110)", frozenset({CARD})
)
INK = Color("ink", "#23262d", "#eceef1", "Text")
STYLE = TextStyle("title", "Figtree", 600, 18, 24, 0, "ORIGINAL", "Heading")
OLD = Tokens((INK,), (STYLE,), (Size("space/12", 12, "Small card"), Size("radius/pill", 999, "Pill")))
NEW = replace(
    OLD,
    colors=(replace(INK, light="#5f646e"),),
    text_styles=(replace(STYLE, weight=700, size=20, line_height=26),),
    sizes=(Size("space/16", 16, "Small card"), Size("radius/pill", 980, "Pill")),
)
MATCH = TokenDiff(OLD, NEW).match
UNCHANGED = TokenDiff(OLD, OLD).match


class Explanations(unittest.TestCase):
    def test_same_token_transition_in_the_capture_mode_beats_code(self) -> None:
        for name in ("color", "border-color", "background-color"):
            change = replace(COLOR, name=name)
            self.assertEqual(classify(change, MATCH, {CARD}, {}), Finding(change, Reason.FIGMA, "ink"))
        self.assertIsNone(MATCH(replace(COLOR, profile="phone-dark")))
        self.assertIsNone(MATCH(replace(COLOR, name="box-shadow")))

    def test_dark_only_change_uses_the_dark_values(self) -> None:
        phone = replace(COLOR, profile="phone-dark", before="rgb(236, 238, 241)")
        dark = replace(OLD, colors=(replace(INK, dark="#5f646e"),))
        self.assertEqual(TokenDiff(OLD, dark).match(phone), Finding(phone, Reason.FIGMA, "ink"))

    def test_type_matches_only_the_changed_property_with_its_unit(self) -> None:
        for name, before, after in (
            ("font-size", "18px", "20px"),
            ("line-height", "24px", "26px"),
            ("font-weight", "600", "700"),
        ):
            change = replace(COLOR, name=name, before=before, after=after)
            self.assertEqual(MATCH(change), Finding(change, Reason.FIGMA, "title"))
        self.assertIsNone(MATCH(replace(COLOR, name="width", before="18px", after="20px")))

    def test_token_renames_and_ambiguous_old_values_cannot_prove_contradictions(self) -> None:
        renamed = replace(NEW, colors=(replace(NEW.colors[0], name="muted"),))
        self.assertIsNone(TokenDiff(OLD, renamed).match(COLOR))
        old = replace(OLD, colors=(INK, replace(INK, name="other")))
        self.assertIsNone(TokenDiff(old, NEW).match(replace(COLOR, after="red")))

    def test_one_spacing_replacement_explains_only_matching_sides_of_a_shorthand(self) -> None:
        for name in ("gap", "padding", "margin"):
            change = replace(COLOR, name=name, before="12px", after="12px 16px")
            self.assertEqual(MATCH(change), Finding(change, Reason.FIGMA, "space/12 to space/16"))
            self.assertIsNone(MATCH(replace(change, after="10px 16px")))
            ambiguous = replace(NEW, sizes=(*NEW.sizes, Size("space/20", 20, "Section")))
            self.assertIsNone(TokenDiff(OLD, ambiguous).match(change))

    def test_named_radius_checks_the_pill_not_spacing_or_elliptical_radii(self) -> None:
        change = replace(COLOR, name="border-radius", before="999px 0px 999px", after="980px 0px")
        self.assertEqual(MATCH(change), Finding(change, Reason.FIGMA, "radius/pill"))
        self.assertIsNone(MATCH(replace(change, name="margin")))
        self.assertIsNone(MATCH(replace(change, after="980px / 0px")))
        wrong = replace(change, after="980px 0px 900px")
        self.assertEqual(classify(wrong, MATCH, {CARD}, {}).reason, Reason.CONTRADICTION)

    def test_a_contradiction_beats_both_touched_source_and_writer_intent(self) -> None:
        wrong = replace(COLOR, after="rgb(1, 2, 3)")
        item = classify(wrong, MATCH, {CARD}, {wrong.key: "writer"})
        self.assertEqual((item.reason, item.verdict), (Reason.CONTRADICTION, Verdict.FAIL))

    def test_only_an_exact_source_match_is_code_and_default_advice_is_unavailable(self) -> None:
        code = classify(COLOR, UNCHANGED, {CARD}, {})
        self.assertEqual(code, Finding(COLOR, Reason.CODE, CARD, Assessment(Advice.UNAVAILABLE)))
        self.assertEqual(Review((code,)).verdict, Verdict.NEUTRAL)
        other = classify(COLOR, UNCHANGED, {"card.css", CARD + ".bak"}, {})
        self.assertEqual(other, Finding(COLOR, Reason.UNEXPLAINED))
        self.assertEqual(Review((other,)).verdict, Verdict.FAIL)

    def test_only_code_reaches_judge_and_consistent_advice_cannot_improve_a_failure(self) -> None:
        seen: list[Change] = []

        def judge(changes: tuple[Change, ...]) -> dict[str, Assessment]:
            seen.extend(changes)
            return {COLOR.key: Assessment(Advice.CONSISTENT)}

        code = classify(COLOR, UNCHANGED, {CARD}, {})
        unexplained = classify(COLOR, UNCHANGED, set(), {})
        figma = classify(COLOR, MATCH, {CARD}, {})
        result = Review((unexplained, code, figma)).judged(judge)
        self.assertEqual(seen, [COLOR])
        self.assertEqual(result.verdict, Verdict.FAIL)
        self.assertEqual((result.findings[0], result.findings[2]), (unexplained, figma))
        self.assertEqual(Review((code,)).judged(judge).verdict, Verdict.NEUTRAL)

    def test_every_judge_result_preserves_or_lowers_the_rules_verdict(self) -> None:
        code = Finding(COLOR, Reason.CODE)
        for advice in Advice:
            with self.subTest(advice=advice):

                def judge(_changes: tuple[Change, ...], result: Advice = advice) -> dict[str, Assessment]:
                    return {COLOR.key: Assessment(result)}

                expected = Verdict.FAIL if advice is Advice.SIDE_EFFECT else Verdict.NEUTRAL
                self.assertEqual(Review((code,)).judged(judge).verdict, expected)
                for reason in (Reason.UNEXPLAINED, Reason.CONTRADICTION):
                    failed = Review((Finding(COLOR, reason), code))
                    self.assertEqual(failed.judged(judge).verdict, Verdict.FAIL)

    def test_no_changes_no_render_and_all_design_changes_pass_but_missing_evidence_never_does(self) -> None:
        self.assertEqual(Review().verdict, Verdict.PASS)
        self.assertEqual(Review(note=Note.SKIPPED).verdict, Verdict.PASS)
        self.assertEqual(Review((classify(COLOR, MATCH, set(), {}),)).verdict, Verdict.PASS)
        self.assertEqual(Review(note=Note.REPORT).verdict, Verdict.NEUTRAL)
