import { mkdtemp, readFile, rm } from "node:fs/promises";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { createServer, type Plugin } from "vite";
import { isolatedPublications } from "./publications";
import { appPorts, browserApp } from "./selection";

const repository = resolve(import.meta.dirname, "../..");
const selected = browserApp(process.env["PRISM3D_BROWSER_APP"]);
const hostRequire = createRequire(resolve(repository, "host/web/package.json"));

function appDocument(): Plugin {
  const path = resolve(import.meta.dirname, "index.html");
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
          const html = await readFile(path, "utf8");
          response.setHeader("Content-Type", "text/html; charset=utf-8");
          response.end(await server.transformIndexHtml("/index.html", html, request.url));
        } catch (error) {
          next(error);
        }
      });
    },
  };
}

const scratch = await mkdtemp(join(tmpdir(), "prism3d-app-browser-"));
const cleanup = () => rm(scratch, { recursive: true, force: true });
try {
  const server = await createServer({
    root: import.meta.dirname,
    configFile: false,
    appType: "custom",
    plugins: [appDocument(), isolatedPublications(selected, scratch)],
    optimizeDeps: { noDiscovery: true },
    resolve: { alias: { "@fontsource-variable/figtree": hostRequire.resolve("@fontsource-variable/figtree") } },
    server: { host: "127.0.0.1", port: appPorts[selected], strictPort: true, fs: { allow: [repository] } },
  });
  await server.listen();
  for (const signal of ["SIGINT", "SIGTERM"] as const) {
    process.once(signal, () => {
      void server.close().finally(cleanup);
    });
  }
} catch (error) {
  await cleanup();
  throw error;
}
