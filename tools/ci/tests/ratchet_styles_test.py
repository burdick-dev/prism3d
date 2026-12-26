import io
import unittest
from contextlib import redirect_stderr
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

from tools.ci.budget import parse
from tools.ci.ratchet import main, measure_source
from tools.process import run

SHEET = "apps/printers/web/src/card.css"


def counts(text: str, path: str = SHEET) -> dict[str, int]:
    return {rule: count for (rule, _), count in measure_source([(path, text)]).items() if rule != "lines"}


class Colors(unittest.TestCase):
    def test_each_fixed_color_counts_even_in_a_shadow_gradient_or_fallback(self) -> None:
        for color in (
            "#abc",
            "#aBcD",
            "#112233",
            "#11223344",
            "White",
            "rebeccapurple",
            "darkslategrey",
            "rgb(1 2 3)",
            "RGBA(0,0,0,.5)",
            "hsl(0 0% 0%)",
            "hsla(0,0%,0%,1)",
            "hwb(0 1% 2%)",
            "lab(50% 1 2)",
            "lch(50% 1 2)",
            "oklab(.3 0 0)",
            "oklch(.3 0 0)",
            "color(display-p3 1 0 0)",
            "device-cmyk(0 1 1 0)",
        ):
            with self.subTest(color=color):
                self.assertEqual(counts(f"x {{ box-shadow: 0 1px 2px {color} }}"), {"raw-color": 1})
        self.assertEqual(
            counts("x { background: linear-gradient(#fff, var(--ink, teal), red); --edge: navy }"),
            {"raw-color": 4},
        )

    def test_mixing_tokens_is_allowed_but_a_raw_input_still_counts(self) -> None:
        self.assertEqual(
            counts("x { color: color-mix(in srgb, var(--spectrum-red) 20%, var(--ink)); fill: currentColor }"),
            {},
        )
        self.assertEqual(
            counts("x { border: 1px solid color-mix(in srgb,\n var(--accent), orange 50%); }"),
            {"raw-color": 1},
        )

    def test_selectors_comments_strings_urls_and_non_color_identifiers_are_not_paint(self) -> None:
        css = """
        @supports (color: red) {
          #abc.white:hover { /* color: blue; */ animation-name: red; grid-area: green;
            content: '}; color: #abc;'; fill: url(#abc);
            background: url("data:image/svg+xml;red,#fff") transparent;
            color: inherit; stroke: var(--filament-color); padding: var(--space-12); border-radius: 50% }
        }
        """
        self.assertEqual(counts(css), {})


class Type(unittest.TestCase):
    def test_type_counts_once_per_declaration_including_literal_shorthand_and_fallbacks(self) -> None:
        for declaration in (
            "font-size: 0",
            "font-size: clamp(1rem, 2vw, 3rem)",
            "font-weight: 620",
            "FONT-WEIGHT: bold",
            "line-height: 1.5",
            "line-height: normal",
            'font-family: "Example"',
            "font-family: monospace",
            "font: 500 1rem / 1.25rem var(--font)",
            "font:\n 12px 'Example',\n sans-serif",
            "font-size: var(--size, 12px)",
            "font-family: var(--font), serif",
        ):
            with self.subTest(declaration=declaration):
                self.assertEqual(counts(f"x {{ {declaration} }}"), {"raw-type": 1})

    def test_tokens_inheritance_and_unrelated_font_properties_are_not_literals(self) -> None:
        css = """
        x { font: var(--type-body) !important; font-family: var( --font );
            font: var(--heading, var(--type-headline)); font-weight: inherit; font-size: unset;
            font: revert-layer; line-height: initial; font-variant-numeric: tabular-nums }
        """
        self.assertEqual(counts(css), {})


class Sizes(unittest.TestCase):
    def test_each_length_counts_in_shorthands_math_and_fallbacks_even_on_scale(self) -> None:
        css = """
        x { padding: 0 .5rem 8px 1EM; margin: auto -2px;
            gap: clamp(1rem, 3vw, var(--gap, 12px)) calc(var(--space-8) - 1px);
            border-radius: var(--radius-sm) 8px / 50% 1.2rem 999px }
        """
        self.assertEqual(counts(css), {"raw-spacing": 8, "raw-radius": 3})

    def test_physical_logical_and_grid_forms_count_in_static_lit_css(self) -> None:
        source = """
        const data = `padding: 10px`;
        const styles = css`x {
          margin-block: 2ch; padding-inline-end: 1ex; padding-left: 3px; margin-TOP: -1.5em;
          column-gap: 1cqi; row-gap: 2dvmin; grid-gap: 1pt; grid-row-gap: 1cm; grid-column-gap: 2mm;
          border-top-right-radius: ${radius}px 1rem; border-end-start-radius: 1e-2in;
        }`;
        """
        self.assertEqual(counts(source, "host/web/src/item.ts"), {"raw-spacing": 9, "raw-radius": 2})

    def test_only_lengths_in_spacing_and_corner_properties_count(self) -> None:
        css = """
        x { margin: auto 0 0px -.0rem; padding: 2% calc(var(--space-8) * 2);
            gap: normal; padding-block: inherit; margin-inline: revert-layer;
            gap: var(--custom-2px, var(--space-4)); border-radius: 50% / var(--radius-sm);
            --gap: 1px; scroll-margin: 2em; scroll-padding: 1rem; inset: 3px; left: 4px;
            height: 5px; width: 8rem; top: 6px; border-width: 7px; content: 'gap: 1px' }
        """
        self.assertEqual(counts(css), {})

    def test_a_reason_exempts_only_that_rule_on_the_next_declaration(self) -> None:
        css = """
        x { /* allow-raw-spacing: Fixed phone tile would overflow. */ gap: 1px;
            gap: 2px; /* allow-raw-radius: Logo artwork. */ border-radius: 1.68px;
            /* allow-raw-spacing:  */ margin: 1em;
            /* allow-raw-spacing: Not a corner exception. */ border-radius: 3px }
        """
        self.assertEqual(counts(css), {"raw-spacing": 2, "raw-radius": 1})


class Scope(unittest.TestCase):
    def test_app_host_and_shared_styles_count_but_tests_fixtures_and_the_site_do_not(self) -> None:
        for root in ("apps/projects/web", "host/web", "shared/web"):
            with self.subTest(root=root):
                self.assertEqual(counts("x { color: red }", root + "/base.css"), {"raw-color": 1})
                self.assertEqual(counts("css`font-size: 2em`", root + "/src/card.tsx"), {"raw-type": 1})
        for path in (
            "apps/projects/web/src/tests/spool.css",
            "host/web/__tests__/base.css",
            "host/web/src/foo.spec.ts",
            "shared/web/src/foo.test.tsx",
            "host/web/src/fixtures/base.css",
            "shared/web/__fixtures__/base.css",
            "shared/web/src/card.fixture.ts",
            "site/src/styles.css",
            "e2e/fake.ts",
        ):
            with self.subTest(path=path):
                css = "x { color: red; padding: 1rem; border-radius: 3px }"
                self.assertEqual(counts(css if path.endswith(".css") else f"css`{css}`", path), {})

    def test_only_generated_values_are_exempt_not_handwritten_canvas_rules_or_namesakes(self) -> None:
        css = ":root { --bg: #abcdef; color: red; font-size: 2rem }"
        self.assertEqual(counts(css, "shared/web/foundation-tokens.css"), {})
        self.assertEqual(counts(css, "shared/web/appearance-canvas.css"), {"raw-color": 1, "raw-type": 1})
        self.assertEqual(counts(css, "host/web/foundation-tokens.css"), {"raw-color": 2, "raw-type": 1})

    def test_only_static_declarations_in_css_templates_count_not_js_or_markup(self) -> None:
        source = """
        const example = "css`color: red`"; // css`color: red`
        /* css`font-size: 1rem` */
        const markup = html`<svg fill="#abc"><text>font-weight: 600</text></svg>`;
        const data = `color: #fff`, item = { color: "blue" };
        const styles = css`
          x { color: ${choose({ color: "red" })}; background: #fff;
              font-size: 12px; border: ${width}px solid blue; }
        `;
        const more = css `x { font-weight: 600 }`;
        """
        self.assertEqual(counts(source, "shared/web/src/item.ts"), {"raw-color": 2, "raw-type": 2})

    def test_a_nested_template_does_not_hide_the_rest_of_the_outer_style(self) -> None:
        source = "css`x { ${large ? css`color: red;` : css`color: var(--ink);`} font-size: 2rem }`"
        self.assertEqual(counts(source, "host/web/item.ts"), {"raw-color": 1, "raw-type": 1})

    def test_regex_quotes_and_division_do_not_hide_a_lit_template(self) -> None:
        for expression in ('/"/g', r"""/[/'"]\/+/""", "width / count", "/css`color: blue`/"):
            with self.subTest(expression=expression):
                source = f'const a = {expression}; const styles = css`x {{ color: red }}`; const b = "x".length / 2;'
                self.assertEqual(counts(source, "shared/web/src/item.ts"), {"raw-color": 1})

    def test_exceptions_require_a_reason_and_cover_one_declaration_of_one_rule(self) -> None:
        css = """
        x { /* allow-raw-color: QR ink must be black on paper. */ fill: black;
            color: white; /* allow-raw-type: Label size is in the print spec. */ font-size: 8pt;
            /* allow-raw-type:   */ font-weight: 700;
            /* allow-raw-color: Not a type exception. */ line-height: 12pt }
        """
        self.assertEqual(counts(css), {"raw-color": 1, "raw-type": 2})


class StyleBudget(unittest.TestCase):
    def test_source_refuses_new_and_stale_entries_and_update_only_shrinks(self) -> None:
        with (
            TemporaryDirectory() as directory,
            patch("tools.ci.ratchet.ROOT", Path(directory)),
            redirect_stderr(io.StringIO()),
        ):
            root = Path(directory)
            run(["git", "init", "-q"], cwd=root)
            sheet = root / SHEET
            sheet.parent.mkdir(parents=True)
            original = "x { color: red; background: blue; font-weight: bold; gap: 1rem; border-radius: 1px }"
            sheet.write_text(original)
            run(["git", "add", SHEET], cwd=root)
            budget = root / "budget"
            args = ["source", "--budget", str(budget)]
            budget.write_text(f"raw-color {SHEET} 1\n")
            self.assertEqual(main([*args, "--update"]), 1)
            self.assertEqual(parse(budget.read_text()), {("raw-color", SHEET): 1})
            budget.write_text(f"raw-color {SHEET} 2\nraw-type {SHEET} 1\nraw-spacing {SHEET} 1\nraw-radius {SHEET} 1\n")
            self.assertEqual(main(args), 0)
            for added in ("margin: 8px", "border-radius: 0.5rem"):
                with self.subTest(added=added):
                    sheet.write_text(original + f"y {{ {added} }}")
                    self.assertEqual(main([*args, "--update"]), 1)
            sheet.write_text("x { color: red; background: var(--surface); font: var(--type-body) }")
            self.assertEqual(main(args), 1)
            self.assertEqual(main([*args, "--update"]), 0)
            self.assertEqual(parse(budget.read_text()), {("raw-color", SHEET): 1})
            self.assertEqual(main(args), 0)
