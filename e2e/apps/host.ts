import { readFile } from "node:fs/promises";
import { resolve, sep } from "node:path";
import { createServer, type Plugin } from "vite";
import { isolatedPublications } from "./publications";
import { appPorts, browserApp } from "./selection";

const repository = resolve(import.meta.dirname, "../..");
const selected = browserApp(process.env["PRISM3D_BROWSER_APP"]);

function appDocument(): Plugin {
  const directory = resolve(import.meta.dirname, selected);
  const entry = encodeURI(`/@fs/${resolve(directory, "entry.tsx").split(sep).join("/")}`);
  return {
    name: "prism3d-test-app-document",
    configureServer(server) {
      server.middlewares.use(async (request, response, next) => {
        if (request.method !== "GET") return next();
        if (request.url === "/.isolated-ready") return response.end(selected);
        // Never answer an unhandled API or module request with the app document.
        if (!request.url || request.url.startsWith("/api/") || request.headers["sec-fetch-dest"] !== "document") {
          return next();
        }
        try {
          const html = await readFile(resolve(directory, "index.html"), "utf8");
          response.setHeader("Content-Type", "text/html; charset=utf-8");
          response.end(
            await server.transformIndexHtml(
              request.url,
              html.replace('src="/entry.tsx"', `src="${entry}"`),
              request.url,
            ),
          );
        } catch (error) {
          next(error);
        }
      });
    },
  };
}

function bareLegacyFrame(): Plugin {
  const owner = resolve(repository, "web/src", selected, "app.tsx");
  return {
    name: "prism3d-test-legacy-route-frame",
    enforce: "pre",
    resolveId(source, importer) {
      // #554–#556 will replace legacy React framing with independent published
      // routes. Until then replace only the selected route owner's Shell slot.
      if (source === "../shell" && importer === owner) return resolve(import.meta.dirname, "bare-frame.tsx");
      return null;
    },
  };
}

const server = await createServer({
  root: resolve(repository, "web"),
  configFile: false,
  appType: "custom",
  plugins: [appDocument(), bareLegacyFrame(), ...(selected === "projects" ? [] : [isolatedPublications(selected)])],
  optimizeDeps: {
    noDiscovery: true,
    include: ["react", "react/jsx-runtime", "react/jsx-dev-runtime", "react-dom", "react-dom/client"],
  },
  oxc: { jsx: { runtime: "automatic" } },
  resolve: { dedupe: ["@fontsource-variable/figtree", "react", "react-dom"] },
  server: { host: "127.0.0.1", port: appPorts[selected], strictPort: true, fs: { allow: [repository] } },
});
await server.listen();
