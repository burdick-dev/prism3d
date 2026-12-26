import { readFileSync } from "node:fs";
import { preview, version } from "./build.ts";

interface Guide {
  readonly version: string;
  readonly file: string;
  readonly compose: string;
  readonly requirements: string;
  readonly start: string;
  readonly open: string;
  readonly helm: string;
}

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function text(fields: Record<string, unknown>, key: string) {
  const value = fields[key];
  if (typeof value !== "string" || !value.trim()) throw new Error(`Missing release guide field: ${key}`);
  return value;
}

function checkReferences(guide: Guide, chart: string) {
  const { version, start, helm, compose } = guide;
  const archive = `${chart}-compose-${version}.tar.gz`;
  const download = `https://github.com/prism3d-app/prism3d/releases/download/v${version}/${archive}`;
  const image = chart === "prism3d" ? chart : `prism3d-${chart}`;
  const words = helm.split(/[\s"']+/);
  if (
    !start.includes(download) ||
    !words.includes(`oci://ghcr.io/prism3d-app/charts/${chart}`) ||
    words[words.indexOf("--version") + 1] !== version ||
    !compose.split(/[\s"']+/).includes(`ghcr.io/prism3d-app/${image}:${version}`)
  ) {
    throw new Error(`Inconsistent package references for ${chart}`);
  }
}

function releaseGuide(value: unknown, chart: string, file: string, channel: string): Guide {
  if (!object(value) || value["file"] !== file) throw new Error(`Missing packaged ${file}`);
  const guide = {
    version: text(value, "version"),
    file,
    compose: text(value, "compose"),
    requirements: text(value, "requirements"),
    start: text(value, "start"),
    open: text(value, "open"),
    helm: text(value, "helm"),
  };
  if (!eligible(guide.version, channel)) throw new Error(`Unexpected release channel for ${chart}`);
  checkReferences(guide, chart);
  return guide;
}

function eligible(value: string, channel: string) {
  const match = /^[1-9]\d{3}\.(?:[1-9]|1[0-2])\.(?:0|[1-9]\d*)(-beta\.[1-9]\d*)?$/.exec(value);
  return Boolean(match && (match[1] ? channel === "beta" : channel === "stable"));
}

function readGuides(path: string): ReadonlyMap<string, Guide> {
  const data: unknown = JSON.parse(readFileSync(path, "utf8"));
  if (!object(data) || !object(data["guides"]) || data["tag"] !== version || !version?.startsWith("v")) {
    throw new Error("Installation inputs do not match the verified release");
  }
  const channel = text(data, "channel");
  const guides = data["guides"];
  if (!eligible(version.slice(1), channel) || Object.keys(guides).length !== 2) {
    throw new Error("Unexpected public release or distribution");
  }
  return new Map([
    ["prism3d", releaseGuide(guides["workshop"], "prism3d", "compose.yaml", channel)],
    ["filament", releaseGuide(guides["filament"], "filament", "compose.filament.yaml", channel)],
  ]);
}

// Never expose even a valid staged input on the pre-beta site or a Pages preview.
const path = process.env["PRISM3D_SITE_GUIDES"];
export const guides = path && !preview && process.env["PRISM3D_SITE_STAGE"] === "beta" ? readGuides(path) : undefined;
