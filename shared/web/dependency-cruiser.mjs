export default {
  forbidden: [
    {
      name: "no-react-framework",
      severity: "error",
      from: {},
      to: {
        path: "(^|/)(react|react-dom|@types/react(-dom)?|@vitejs/plugin-react(-swc)?|@testing-library/react|@tanstack/react-query)(/|$)",
      },
    },
    {
      name: "no-cross-app-imports",
      severity: "error",
      from: { path: "^apps/([^/]+)/" },
      to: { path: "^apps/", pathNot: "^apps/$1/" },
    },
    {
      name: "no-app-imports-from-host-or-shared",
      severity: "error",
      // Only release test fixtures import app builds or their source publications directly.
      from: { path: "^(host/web|shared/web)/", pathNot: "^host/web/(?:workshop/)?__tests__/" },
      to: { path: "^apps/" },
    },
    {
      name: "no-app-dependency-on-release-host",
      severity: "error",
      from: { path: "^(apps/|shared/web/)" },
      to: { path: "^host/web/" },
    },
    {
      name: "no-element-internals",
      severity: "error",
      from: { path: "^(apps/[^/]+/web/src/elements/[^/]+)/" },
      to: { path: "^apps/[^/]+/web/src/elements/", pathNot: "^$1/" },
    },
    {
      name: "place-elements-through-the-manifest",
      severity: "error",
      from: { path: "^apps/", pathNot: "^apps/[^/]+/web/src/elements/" },
      to: { path: "^apps/[^/]+/web/src/elements/" },
    },
  ],
  options: {
    doNotFollow: { path: "node_modules" },
    exclude: { path: "(^|/)dist(-release)?/|/vite\\.config\\.ts$" },
    tsConfig: { fileName: "shared/web/tsconfig.json" },
    tsPreCompilationDeps: true,
  },
};
