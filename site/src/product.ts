import { guides } from "./install.ts";

// The static build opts in at launch. Never infer availability from a release tag or the date.
export const beta = process.env["PRISM3D_SITE_STAGE"] === "beta";

export const jobs = [
  {
    id: "print",
    title: "Print",
    description: "Send jobs, watch temperatures and keep a record of every print.",
    available: beta,
    screen: "detail",
  },
  {
    id: "manage",
    title: "Manage",
    description: "Filament and projects in one place, for one person or a team.",
    available: beta,
    screen: "spools",
  },
  {
    id: "slice",
    title: "Slice",
    description: "Prepare a model for printing in your browser using your workshop’s profiles.",
    available: false,
    screen: null,
  },
  {
    id: "model",
    title: "Model",
    description: "Edit CAD in your browser and keep each revision with its project.",
    available: false,
    screen: null,
  },
] as const;

export const apps = [
  {
    id: "filament",
    title: "Filament by Prism3D",
    description: "Spools, labels, drying and where everything is stored.",
    available: beta,
  },
  {
    id: "printers",
    title: "Printers by Prism3D",
    description: "Monitor printers and keep temperature history without installing the rest of the workshop.",
    // Standalone packaging (#567) is separate from the workshop's Printers screen.
    available: false,
  },
  {
    id: "projects",
    title: "Projects by Prism3D",
    description: "Files, revisions and what was printed from them.",
    available: beta && (guides?.has("projects") ?? true),
  },
  {
    id: "prism3d",
    title: "Prism3D",
    description: "The whole workshop in one app: printers, filament and projects together.",
    available: beta,
    feature: {
      id: "production",
      title: "Production",
      description: "A shared queue for prepared plates.",
      available: false,
    },
  },
];

// Put the full workshop first on Install, followed by the standalone products.
export const products = ["prism3d", "filament", "projects", "printers"].map((id) => {
  const app = apps.find((item) => item.id === id);
  if (!app) throw new Error(`Missing install product: ${id}`);
  return {
    slug: id === "prism3d" ? undefined : id,
    name: app.title,
    description: app.description,
    guide: guides?.get(id),
  };
});
