export const appPorts = { filament: 4181, printers: 4182, projects: 4183, settings: 4184, help: 4185 } as const;

export function browserApp(value: string | undefined): keyof typeof appPorts {
  switch (value) {
    case "filament":
    case "help":
    case "printers":
    case "projects":
    case "settings":
      return value;
    default:
      throw new Error(`Set PRISM3D_BROWSER_APP to one of: ${Object.keys(appPorts).join(", ")}`);
  }
}
