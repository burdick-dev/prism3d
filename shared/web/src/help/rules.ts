import type { Code, Heading, Image, Link, List, ListItem, Nodes, Paragraph, Parents } from "mdast";
import { makeCallout, makeFigure } from "./blocks.ts";
import { linkTarget, markLink } from "./links.ts";
import type { HelpLink, HelpSection, PageProblem } from "./page.ts";

/** What one walk of a page collects. */
export interface Findings {
  readonly problems: PageProblem[];
  readonly sections: HelpSection[];
  readonly links: HelpLink[];
  readonly images: string[];
  readonly text: string[];
}

type WithoutLine<P> = P extends PageProblem ? Omit<P, "line"> : never;

interface Place {
  readonly parent: Parents;
  readonly inList: boolean;
  readonly found: Findings;
}

const plain = new Set(["root", "paragraph", "emphasis", "strong", "break", "table", "tableRow", "tableCell"]);
const imageFile = /^(?:[a-z0-9_-]+\/)*[a-z0-9_-]+\.(?:png|jpg|webp|svg)$/i;

const lineOf = (node: Nodes) => node.position?.start.line ?? 0;

function report(node: Nodes, place: Place, problem: WithoutLine<PageProblem>) {
  place.found.problems.push({ ...problem, line: lineOf(node) });
}

function anchorOf(title: string) {
  return title
    .toLowerCase()
    .replace(/[^\p{L}\p{N}\s-]/gu, "")
    .trim()
    .replace(/\s+/g, "-");
}

function textOf(node: Nodes): string {
  if ("value" in node) return node.value;
  return "children" in node ? node.children.map(textOf).join("") : "";
}

function heading(node: Heading, place: Place) {
  const { depth } = node;
  if ((depth !== 2 && depth !== 3) || place.parent.type !== "root") {
    report(node, place, { code: "heading-depth", depth });
    return;
  }
  const title = textOf(node);
  const anchor = anchorOf(title);
  // A heading of punctuation alone has no anchor, so nothing could link to it.
  if (!anchor) report(node, place, { code: "heading-text" });
  else if (place.found.sections.some((section) => section.anchor === anchor)) {
    report(node, place, { code: "duplicate-section", anchor });
  }
  place.found.sections.push({ depth, anchor, title });
  node.data = { hProperties: { id: anchor } };
}

function link(node: Link, place: Place) {
  const target = linkTarget(node.url, lineOf(node));
  if (target.kind === "unknown") report(node, place, { code: "link", url: node.url });
  else if (target.kind === "repository") report(node, place, { code: "repository-link", url: node.url });
  else {
    if (target.kind === "help") place.found.links.push(target.link);
    markLink(node, target);
  }
}

function figure(node: Paragraph, image: Image, place: Place) {
  const { url, alt, title } = image;
  if (!imageFile.test(url)) report(image, place, { code: "image-path", url });
  if (!alt || !title) {
    report(image, place, { code: "image-text" });
    return;
  }
  place.found.images.push(url);
  place.found.text.push(" ", title);
  makeFigure(node, image, title);
}

/** Returns false when the paragraph was a figure, whose children need no further checks. */
function paragraph(node: Paragraph, place: Place) {
  // The label a callout was given is not the page's own text.
  if (node.data?.hProperties?.["dataCalloutLabel"] !== undefined) return false;
  const [only] = node.children;
  if (node.children.length !== 1 || only?.type !== "image") return true;
  figure(node, only, place);
  return false;
}

function code(node: Code, place: Place) {
  if (!node.lang) report(node, place, { code: "code-language" });
  place.found.text.push(node.value);
}

function list(node: List, place: Place) {
  if (place.inList) report(node, place, { code: "nested-list" });
}

function listItem(node: ListItem, place: Place) {
  // A task list is GitHub's extension, not something the frames draw.
  if (node.checked != null) report(node, place, { code: "not-allowed", node: "taskListItem" });
}

/** A node with no check of its own is either allowed as it is or not allowed at all. */
function other(node: Nodes, place: Place) {
  if (plain.has(node.type)) return true;
  report(node, place, { code: "not-allowed", node: node.type });
  return false;
}

function block(node: Nodes, place: Place) {
  switch (node.type) {
    case "heading":
      heading(node, place);
      return true;
    case "paragraph":
      return paragraph(node, place);
    case "code":
      code(node, place);
      return true;
    case "list":
      list(node, place);
      return true;
    case "listItem":
      listItem(node, place);
      return true;
    case "blockquote":
      if (!makeCallout(node)) report(node, place, { code: "callout" });
      return true;
    default:
      return other(node, place);
  }
}

/** Check one node and prepare it for HTML. Returns false to leave its children alone. */
function visit(node: Nodes, place: Place) {
  switch (node.type) {
    case "text":
    case "inlineCode":
      place.found.text.push(node.value);
      return true;
    case "link":
      link(node, place);
      return true;
    case "image":
      report(node, place, { code: "image-inline" });
      return true;
    default:
      return block(node, place);
  }
}

// Text runs together within a line, as in `print**er**`; these start a new word.
const separate = new Set(["paragraph", "heading", "tableCell", "code", "break"]);

export function walk(node: Nodes, place: Place) {
  if (separate.has(node.type)) place.found.text.push(" ");
  if (!visit(node, place) || !("children" in node)) return;
  const inside = { ...place, parent: node, inList: place.inList || node.type === "list" };
  for (const child of node.children) walk(child, inside);
}
