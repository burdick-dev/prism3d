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
    id: "slice",
    title: "Slice",
    description: "Slice in the browser with the profiles your workshop already uses.",
    available: false,
    screen: null,
  },
  {
    id: "model",
    title: "Model",
    description: "Edit CAD in the browser and keep every revision with its project.",
    available: false,
    screen: null,
  },
  {
    id: "manage",
    title: "Manage",
    description: "Filament and projects in one place, for one person or a team.",
    available: beta,
    screen: "spools",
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
    description: "Connect printers, see what they are doing, keep temperature history.",
    available: beta,
  },
  {
    id: "projects",
    title: "Projects by Prism3D",
    description: "Files, revisions and what was printed from them.",
    available: beta,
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
