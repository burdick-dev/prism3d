# Exporting tokens and shared components from Figma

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

1. Run the read-only script below in the Prism3D design file (`E9YEKj0NUFqlP2XJBoXli2`) using a tool that runs Figma Plugin API code in an async function and returns its result. If you cannot run the script, ask someone with access for its JSON output.

   With Figma MCP, load Figma's [figma-use guidance](https://github.com/figma/mcp-server-guide/blob/main/skills/figma-use/SKILL.md), call `create_session` once for the task and pass the session ID and file key to `use_figma`.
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

The [exceptions in the design file](https://github.com/prism3d-app/prism3d/issues/882#issuecomment-8079240027) are unbound values, not additional steps. They do not exempt any code from the [source ratchet](../development/ci.md#ratchet).

## Component spec

After a master or variant changes, run the following **read-only** script in the same
[design file and script environment](#how-to-export). Save the returned JSON outside the checkout and run
`python3 -m tools.design.components import PATH_TO_JSON`. Review the diff of
[`figma-components.json`](../../shared/web/figma-components.json), then run
`python3 -m tools.design.components check --base origin/main` and `sh e2e/run-components.sh`.
Refresh the token export first if a Color, Size or text style changed. The import validates
the whole dump before replacing the spec. Fix a missing binding, duplicate variant or
unsupported layout at the source, not in the JSON.

`components` keys each master by name and each variant by Figma's property list. It records the
control and its named parts, not sample text or a screen's children. Printer card includes the
card surface, name and model; other publications inside it are independent. The card set stays
on Printers to preserve prototype links. `other` inventories the remaining Components masters,
excluding prototype pages. Button is now Action. Badge `432:375` belongs to set `1235:1078`.

Padding is top, right, bottom, left. The `sizes` table gives the pixels observed at uses of Size
variables. Each name and value must match the committed token export. Numbers are unbound values, including the
1px gap on small detail tiles. The 14px Mode inset inside East's duct control is outside the
card surface. A numeric dimension is fixed; `HUG` and `FILL` are not. A null paint means none.
`text: null` means Figma assigned no style (Checkbox and selected Fleet status labels); do not
guess a token from the displayed font. Text here hugs its content. Focus rings use the
outline's stroke, thickness and distance from the control.

```js
const ids = ["132:1247", "1235:1075", "1235:1078", "371:62", "1235:1077", "393:258",
  "1235:1079", "1235:1080", "1235:1076", "1243:196218"];
const page = await figma.getNodeByIdAsync("465:415");
if (page?.type !== "PAGE") throw Error("Missing Components page");
await figma.setCurrentPageAsync(page);
const other = page.findAllWithCriteria({ types: ["COMPONENT_SET", "COMPONENT"] })
  .filter(n => n.parent?.type !== "COMPONENT_SET" && !ids.includes(n.id)).map(n => n.name).sort();
const collections = await figma.variables.getLocalVariableCollectionsAsync();
const variables = await figma.variables.getLocalVariablesAsync();
const styles = await figma.getLocalTextStylesAsync();
const sizes = {};
const components = {};
function binding(alias, collection) {
  const v = variables.find(v => v.id === alias?.id);
  if (!v || v.variableCollectionId !== collections.find(c => c.name === collection)?.id)
    throw Error("Missing " + collection + " binding " + alias?.id);
  return v.name;
}
function length(n, key) {
  const alias = n.boundVariables?.[key];
  if (!alias) return n[key];
  const name = binding(alias, "Size");
  if (name in sizes && sizes[name] !== n[key]) throw Error("Conflicting sizes: " + name);
  sizes[name] = n[key];
  return name;
}
function paint(n, key) {
  const paints = n[key].filter(p => p.visible !== false);
  if (!paints.length) return null;
  if (paints.length !== 1) throw Error("Multiple paints: " + n.id);
  return binding(paints[0].boundVariables?.color, "Color");
}
function part(n) {
  if (!n) throw Error("Missing component part");
  if (n.type === "TEXT") {
    if (n.layoutSizingHorizontal !== "HUG" || n.layoutSizingVertical !== "HUG")
      throw Error("Extend text sizing for " + n.id);
    return { fill: paint(n, "fills"), text: n.textStyleId ? styles.find(s => s.id === n.textStyleId)?.name : null };
  }
  if (n.name === "Focus ring")
    return { stroke: paint(n, "strokes"), outline: n.strokeWeight, offset: -n.x - n.strokeWeight };
  const ink = n.name === "Tick" ? n.children[0] : n;
  if (!ink) throw Error("Missing tick");
  const p = { fill: paint(n, "fills"), stroke: paint(ink, "strokes") };
  p.width = n.layoutSizingHorizontal === "FIXED" ? n.width : n.layoutSizingHorizontal;
  p.height = n.layoutSizingVertical === "FIXED" ? n.height : n.layoutSizingVertical;
  if ("topLeftRadius" in n) {
    const radii = ["topLeftRadius", "topRightRadius", "bottomRightRadius", "bottomLeftRadius"].map(k => length(n, k));
    if (new Set(radii).size !== 1) throw Error("Mixed corners: " + n.id);
    p.radius = radii[0];
  }
  if ("layoutMode" in n && n.layoutMode !== "NONE") {
    p.padding = ["paddingTop", "paddingRight", "paddingBottom", "paddingLeft"].map(k => length(n, k));
    p.gap = length(n, "itemSpacing");
  }
  return p;
}
for (const id of ids) {
  const set = await figma.getNodeByIdAsync(id);
  if (set?.type !== "COMPONENT_SET" || components[set.name]) throw Error("Missing or duplicate set: " + id);
  const variants = components[set.name] = {};
  for (const n of set.children) {
    if (variants[n.name]) throw Error("Duplicate variant: " + n.id);
    const parts = variants[n.name] = { root: part(n) };
    const find = name => n.findOne(t => t.name === name);
    const texts = n.findAllWithCriteria({ types: ["TEXT"] });
    if (set.name === "Printer card") {
      const group = n.name.includes("compact") ? "Name and model" : "Printer name";
      const names = texts.filter(t => t.parent?.name === group);
      parts.name = part(names[0]);
      parts.model = part(names[1]);
      continue;
    }
    if (set.name === "Toggle") parts.knob = part(find("Knob"));
    else parts.label = part(texts[0]);
    if (set.name === "Field") parts.input = part(find("Input"));
    if (set.name === "Checkbox") parts.box = part(find("Box"));
    if (find("Tick")) parts.tick = part(find("Tick"));
    if (find("Focus ring")) parts.focus = part(find("Focus ring"));
    if (texts[1]) parts.value = part(texts[1]);
    if (texts[2]) parts.caption = part(texts[2]);
    if (set.name === "Fleet status" && find("Status")) parts.dot = part(find("Status"));
    if (set.name === "Reading tile" && find("Indicator")) parts.dot = part(find("Indicator"));
  }
}
return { other, sizes, components };
```
