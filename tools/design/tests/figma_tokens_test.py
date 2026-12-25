import copy
import json
import unittest
from typing import Any

from tools.design.figma_tokens import (
    Color,
    Kind,
    Problem,
    TextStyle,
    TokenFormatError,
    Tokens,
    from_export,
    from_text,
    to_text,
)


def variable(name: str = "ink", **changes: object) -> dict[str, Any]:
    entry = {
        "name": name,
        "type": "COLOR",
        "description": "The mark&#39;s nozzle",
        "values": {"Light": [35, 38, 45, 1], "Dark": [236, 238, 241, 1]},
    }
    return {**entry, **changes}


def text_style(name: str = "Card title", **changes: object) -> dict[str, Any]:
    entry = {
        "name": name,
        "description": "A printer&#39;s name",
        "family": "Figtree",
        "style": "SemiBold",
        "size": 18,
        "lineHeight": {"unit": "PIXELS", "value": 24},
        "letterSpacing": {"unit": "PERCENT", "value": 6},
        "textCase": "UPPER",
    }
    return {**entry, **changes}


def export(variables: list[dict[str, Any]], styles: list[dict[str, Any]] | None = None) -> dict[str, Any]:
    return {"collection": "Color", "modes": ["Light", "Dark"], "variables": variables, "textStyles": styles or []}


INK = Color("ink", "#23262d", "#eceef1", "The mark's nozzle")
CARD_TITLE = TextStyle("card-title", "Figtree", 600, 18, 24, 6, "UPPER", "A printer's name")


class FromExport(unittest.TestCase):
    def test_a_dump_becomes_hex_colors_in_both_modes_and_text_styles_with_weights(self) -> None:
        tokens, problems = from_export(export([variable(), variable("status/printing")], [text_style()]))
        self.assertEqual(problems, [])
        self.assertEqual(tokens.colors, (INK, Color("status/printing", "#23262d", "#eceef1", INK.use)))
        self.assertEqual(tokens.text_styles, (CARD_TITLE,))

    def test_each_thing_the_token_file_cannot_hold_is_named_with_its_token(self) -> None:
        opaque, alias = [35, 38, 45, 1], {"type": "VARIABLE_ALIAS", "id": "VariableID:1:2"}
        cases: list[tuple[Kind, str, dict[str, Any]]] = [
            (Kind.NOT_A_COLOR, "gap", export([variable("gap", type="FLOAT")])),
            (Kind.NOT_A_COLOR, "ink", export([variable(values={"Light": alias, "Dark": opaque})])),
            (Kind.NOT_A_COLOR, "ink", export([variable(values={"Light": opaque})])),
            (Kind.TRANSLUCENT, "ink", export([variable(values={"Light": opaque, "Dark": [35, 38, 45, 0.44]})])),
            (Kind.NAME, "Ink", export([variable("Ink")])),
            (Kind.NAME, "status/fleet/idle", export([variable("status/fleet/idle")])),
            (Kind.DUPLICATE, "ink", export([variable(), variable()])),
            (Kind.DUPLICATE, "scrim", export([variable("scrim"), variable("scrim/overlay")])),
            (Kind.DUPLICATE, "status-printing", export([variable("status/printing"), variable("status-printing")])),
            (Kind.RESERVED, "font", export([variable("font")])),
            (Kind.RESERVED, "type/body", export([variable("type/body")])),
            (Kind.WEIGHT, "card-title", export([], [text_style(style="Black")])),
            (Kind.UNIT, "card-title", export([], [text_style(lineHeight={"unit": "AUTO"})])),
            (Kind.UNIT, "card-title", export([], [text_style(letterSpacing={"unit": "PIXELS", "value": 1})])),
            (Kind.NAME, "fleet/card-title", export([], [text_style("Fleet/Card title")])),
        ]
        for kind, subject, dump in cases:
            with self.subTest(kind=kind, subject=subject):
                self.assertEqual(from_export(dump)[1], [Problem(kind, subject)])

    def test_a_description_with_line_breaks_becomes_one_line(self) -> None:
        tokens, _ = from_export(export([variable(description="Text\nand  icons\n")]))
        self.assertEqual(tokens.colors[0].use, "Text and icons")

    def test_a_collection_with_other_modes_is_a_problem(self) -> None:
        dump = export([variable()])
        dump["modes"] = ["Light", "Dark", "High contrast"]
        self.assertEqual(from_export(dump)[1], [Problem(Kind.MODES, "Color")])

    def test_something_that_is_not_a_dump_is_rejected(self) -> None:
        missing_styles = copy.deepcopy(export([variable()]))
        del missing_styles["textStyles"]
        dumps: list[object] = [{"error": "No variable collection named Color"}, [], missing_styles]
        for dump in dumps:
            with self.subTest(dump=dump), self.assertRaises(TokenFormatError):
                from_export(dump)


class TokenFile(unittest.TestCase):
    tokens = Tokens((INK, Color("status/printing", "#1f6fb8", "#6ca8ee", "Printing")), (CARD_TITLE,))

    def test_the_file_reads_back_as_the_tokens_it_was_written_from(self) -> None:
        self.assertEqual(from_text(to_text(self.tokens)), self.tokens)

    def test_the_file_is_design_tokens_json_with_the_group_nested_and_dark_as_a_mode(self) -> None:
        document = json.loads(to_text(self.tokens))
        self.assertEqual(document["color"]["$type"], "color")
        printing = document["color"]["status"]["printing"]
        self.assertEqual((printing["$value"], printing["$description"]), ("#1f6fb8", "Printing"))
        self.assertEqual(printing["$extensions"], {"app.prism3d.modes": {"Dark": "#6ca8ee"}})
        self.assertEqual(
            document["type"]["card-title"]["$value"],
            {
                "fontFamily": "Figtree",
                "fontWeight": 600,
                "fontSize": {"value": 18, "unit": "px"},
                "lineHeight": {"value": 24, "unit": "px"},
                "letterSpacing": {"value": 6, "unit": "%"},
            },
        )

    def test_a_file_this_tool_did_not_write_is_rejected(self) -> None:
        for text in ("", "[]", '{"color": {}}', '{"color": {"ink": {"$value": "#000000"}}, "type": {}}'):
            with self.subTest(text=text), self.assertRaises(TokenFormatError):
                from_text(text)
