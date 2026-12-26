# Exporting tokens from Figma

The design file's Foundations page is the source of truth for color, type, spacing and radius ([ADR 0031](../adr/0031-figma-source-of-truth.md)). [`shared/web/figma-tokens.json`](../../shared/web/figma-tokens.json) is the committed export of it. Three files are generated from the export and are never edited by hand:

- [`shared/web/foundation-tokens.css`](../../shared/web/foundation-tokens.css), the token stylesheet.
- The `--bg` values in [`shared/web/appearance-canvas.css`](../../shared/web/appearance-canvas.css). The rest of that file is written by hand.
- The Color, Type, Spacing and Radius tables in [tokens.md](tokens.md), between the `tokens:` markers.

CI runs `python3 -m tools.design.tokens check` and fails when the export or a generated file is not what the tool would write. No check contacts Figma.

## When to export

Export after a change to the Color or Size collection or the text styles on the Foundations page: a value, a name, a description, or a token added or removed. Commit the new export, the regenerated files and any code that has to follow in one pull request.

A change to a token's use is a change to its description in Figma. The Use column in `tokens.md` is that description.

## How to export

Any thread with Figma access can do this. Nothing in Figma is changed.

1. Load the `figma-use` skill and call the Figma MCP server's `create_session` for the design file (`E9YEKj0NUFqlP2XJBoXli2`). Pass that session ID and file key to `use_figma` with the script below.
2. Save the JSON it returns to a file outside the repository, exactly as returned.
3. From the repository root, run `python3 -m tools.design.tokens import PATH_TO_THAT_FILE`. It replaces the export and regenerates the three files. If the dump has something the token file cannot hold, it says what and writes nothing.
4. Read the diff. It should show only what changed in Figma.

To regenerate after resolving a merge conflict in the export, run `python3 -m tools.design.tokens generate`.

```js
const collections = await figma.variables.getLocalVariableCollectionsAsync();
const color = collections.find((collection) => collection.name === "Color");
const size = collections.find((collection) => collection.name === "Size");
if (!color || !size) return { error: "Missing Color or Size collection" };
const channels = (value) =>
  value && typeof value.r === "number"
    ? [Math.round(value.r * 255), Math.round(value.g * 255), Math.round(value.b * 255), value.a]
    : value;
async function dump(collection) {
  const variables = await Promise.all(collection.variableIds.map(async (id) => {
    const variable = await figma.variables.getVariableByIdAsync(id);
    if (!variable) throw new Error("Missing variable " + id);
    const values = {};
    for (const mode of collection.modes) values[mode.name] = channels(variable.valuesByMode[mode.modeId]);
    return { name: variable.name, type: variable.resolvedType, description: variable.description, values };
  }));
  return { collection: collection.name, modes: collection.modes.map((mode) => mode.name), variables };
}
const [colors, sizes, styles] = await Promise.all([dump(color), dump(size), figma.getLocalTextStylesAsync()]);
const textStyles = styles.map((style) => ({
  name: style.name,
  description: style.description,
  family: style.fontName.family,
  style: style.fontName.style,
  size: style.fontSize,
  lineHeight: style.lineHeight,
  letterSpacing: style.letterSpacing,
  textCase: style.textCase,
}));
return { ...colors, sizes, textStyles };
```

The script only reads. It reports colors as red, green and blue from 0 to 255 with the alpha, and everything else as Figma holds it. The import does the rest, so the rules below have tests.

## What the import accepts

| In Figma | In the export and the CSS |
| --- | --- |
| A variable `status/printing` in the Color collection | `color.status.printing`, and `--status-printing` |
| Its Light value | `$value` |
| Its Dark value | `$extensions["app.prism3d.modes"].Dark`. The dark rule repeats a token only when the two differ |
| Its description | `$description`, and the Use column. Line breaks become spaces |
| A text style `Card title` | `type.card-title`, and `--type-card-title` as a `font` shorthand in rem |
| The style's face, `Figtree` | `var(--font)`. The fallback stack is the web's and lives in the tool |
| `space/12` and `radius/md` in Size | `space.12` and `radius.md`, dimensions in px. CSS uses `--space-12` and `--radius-md` in rem (pixels divided by 16) |
| `radius/pill` in Size | `radius.pill`; `--radius-pill` keeps the pixel value so the ends stay fully rounded |

The import refuses a dump when:

- the Color collection's modes are not Light and Dark;
- a Color variable is not a plain color, such as a number or an alias of another variable;
- Size has a mode other than its single Value mode, or lacks either group;
- a Size variable lacks a description, isn't a positive whole number of pixels, is an alias, or isn't named `space/<pixel value>` or `radius/<name>`;
- a color is not opaque. A token is a solid color, and each use sets its own opacity;
- a name is not lowercase words joined by hyphens, or has more than one group, or a text style has a group;
- two entries share a name or would share a CSS property, as `status/printing` and `status-printing` would, or a variable has the same name as a group;
- a color's property would be `--font` or start with `--type-`, `--space-` or `--radius-`;
- a text style's weight is not Regular, Medium, SemiBold or Bold, its line height is not in pixels, or its letter spacing is not a percentage.

Fix these in Figma and export again. Do not edit the dump.

The export follows the [design tokens format](https://www.designtokens.org/) for groups, `$type`, `$value` and `$description`. It departs from it in two places: the Dark value is an extension, and line height and letter spacing keep Figma's pixels and percent.

The [exceptions in the design file](https://github.com/burdick-dev/prism3d/issues/882#issuecomment-8079240027) are unbound values, not additional steps. They do not exempt any code from the [source ratchet](../development/ci.md#ratchet).
