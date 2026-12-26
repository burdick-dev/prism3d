import type { Locator } from "@playwright/test";
import tokens from "../../../shared/web/figma-tokens.json" with { type: "json" };

function colors(group: object, prefix = ""): string[] {
  return Object.entries(group).flatMap(([name, value]) => {
    if (name.startsWith("$")) return [];
    return "$value" in value ? [`--${prefix}${name}`] : colors(value, `${prefix}${name}-`);
  });
}

// Shorthands get a unique family, weight, size and line height. Overriding any one
// longhand must stop the result from matching the token, too.
function probes() {
  const properties = new Map<string, string>();
  const names = new Map<string, string>();
  const alternate = new Map<string, string>();
  colors(tokens.color).forEach((key, i) => {
    const color = `rgb(71, 93, ${i})`;
    properties.set(key, color);
    names.set(color, key);
  });
  Object.keys(tokens.type)
    .filter((key) => !key.startsWith("$"))
    .forEach((name, i) => {
      const key = `--type-${name}`;
      const weight = 501 + i;
      const size = 19 + i;
      const line = 30 + i;
      properties.set(key, `italic ${weight} ${size}px/${line}px Probe${i}`);
      alternate.set(key, `normal ${weight + 100} ${size + 1}px/${line + 1}px Second${i}`);
      const first = `italic ${weight} ${size}px ${line}px Probe${i}`;
      const second = `normal ${weight + 100} ${size + 1}px ${line + 1}px Second${i}`;
      names.set(`${first}|${second}`, key);
    });
  const rules = (map: Map<string, string>) =>
    `:root{${Array.from(map, ([key, value]) => `${key}:${value}!important;`).join("")}}`;
  names.set("rgba(0, 0, 0, 0)", "none");
  return { css: rules(properties), second: rules(alternate), names };
}

const { css, second, names } = probes();
const color = (value: string) => names.get(value) ?? value;
const gap = (value: string) => (value === "normal" ? "0px" : value);

function stroke(borders: readonly string[], widths: readonly string[]) {
  const strokes = borders.map((value, i) => (widths[i] === "0px" ? "none" : color(value)));
  return new Set(strokes).size === 1 ? strokes[0] : strokes.join(" ");
}

interface Probe {
  readonly css: string;
  readonly second: string;
  readonly part: string;
  readonly tag: string;
  readonly pseudo: string | null;
  readonly useLabel: boolean;
}

// Runs inside Chromium, so all inputs apart from the DOM come from the argument.
function readStyles(target: HTMLElement | SVGElement, { css, second, part, tag, pseudo, useLabel }: Probe) {
  if (!target.closest(tag)) throw new Error(`Control is not in ${tag}`);
  // Labelled native controls expose their label, not the template's DOM structure.
  let node = target;
  if (useLabel) {
    if (!(target instanceof HTMLInputElement)) throw new Error("Expected a labelled input");
    const label = target.labels?.item(0);
    if (!label || (part === "group" && !label.contains(target))) return null;
    node = label;
  }
  const style = getComputedStyle(node, pseudo);
  const rect = node.getBoundingClientRect();
  const box = pseudo ? { width: Number.parseFloat(style.width), height: Number.parseFloat(style.height) } : rect;
  const font = () => [style.fontStyle, style.fontWeight, style.fontSize, style.lineHeight, style.fontFamily].join(" ");
  const geometry = {
    width: box.width,
    height: box.height,
    padding: [style.paddingTop, style.paddingRight, style.paddingBottom, style.paddingLeft].join(" "),
    radius: style.borderRadius,
    gaps: [style.rowGap, style.columnGap],
    outline: style.outlineWidth,
    offset: style.outlineOffset,
  };
  const original = font();
  const paint = {
    content: style.content,
    display: style.display,
    visibility: style.visibility,
    opacity: style.opacity,
  };
  // Only probe after measuring: changing font metrics must not affect fixed sizes.
  const probe = document.createElement("style");
  probe.textContent = css;
  document.head.append(probe);
  try {
    const first = {
      ...geometry,
      fill: style.backgroundColor,
      strokes: [style.borderTopColor, style.borderRightColor, style.borderBottomColor, style.borderLeftColor],
      widths: [style.borderTopWidth, style.borderRightWidth, style.borderBottomWidth, style.borderLeftWidth],
      mask: style.maskImage,
      outlineStyle: style.outlineStyle,
      ring: style.outlineColor,
      foreground: style.color,
      original,
      paint,
    };
    // A literal longhand may happen to equal the first probe (notably italic).
    const signature = font();
    probe.textContent = second;
    return { ...first, probed: `${signature}|${font()}` };
  } finally {
    probe.remove();
  }
}

function pseudoElement(part: string, tag: string) {
  if (part === "knob") return tag === "printers-settings" ? "::before" : "::after";
  return part === "tick" ? "::after" : null;
}

function requirePaint(
  part: string,
  { content, display, visibility, opacity }: NonNullable<ReturnType<typeof readStyles>>["paint"],
) {
  if (content === "none" || content === "normal" || display === "none" || visibility !== "visible" || opacity === "0") {
    throw new Error(`Missing visible ${part} pseudo-element`);
  }
}

export async function measure(locator: Locator, part: string, tag: string) {
  const pseudo = pseudoElement(part, tag);
  const facts = await locator.evaluate(readStyles, {
    css,
    second,
    part,
    tag,
    pseudo,
    useLabel: part === "controlLabel" || part === "group",
  });
  if (!facts) return null;
  const { strokes, widths, outlineStyle, foreground, probed, original, gaps, mask, paint, ...geometry } = facts;
  if (pseudo) requirePaint(part, paint);
  // The tick is a stroke-shaped mask. Its background paints the stroke, not the empty area around it.
  const maskedTick = part === "tick" && mask !== "none";
  return {
    ...geometry,
    gap: gaps.map(gap).join(" "),
    fill: maskedTick ? "none" : color(facts.fill),
    stroke: maskedTick ? color(facts.fill) : stroke(strokes, widths),
    ring: outlineStyle === "auto" ? "auto" : color(facts.ring),
    color: color(foreground),
    text: names.get(probed) ?? original,
  };
}
