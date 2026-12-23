export type PreviewFormat = "text" | "png" | "jpeg" | "webp" | "stl" | "obj" | "3mf";

// A name can offer a preview, never attest to the safety of its contents.
const formats = new Map<string, PreviewFormat>([
  ["txt", "text"],
  ["md", "text"],
  ["csv", "text"],
  ["gcode", "text"],
  ["svg", "text"],
  ["scad", "text"],
  ["json", "text"],
  ["png", "png"],
  ["jpg", "jpeg"],
  ["jpeg", "jpeg"],
  ["webp", "webp"],
  ["stl", "stl"],
  ["obj", "obj"],
  ["3mf", "3mf"],
]);

export function formatOf(name: string) {
  const extension = /\.([a-z0-9]+)$/i.exec(name);
  return extension && formats.get(extension[1]?.toLowerCase() ?? "");
}
