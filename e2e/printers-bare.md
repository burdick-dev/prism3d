# Printers without another app

From the repository root, with Bun and Playwright Chromium available:

```sh
bun install --frozen-lockfile
bun run --filter @prism3d/printers build
PRISM3D_BARE_APP=printers bun run --filter @prism3d/host build
cd e2e
bun install --frozen-lockfile
bunx playwright install chromium
bunx playwright test -c printers-bare.config.ts
```

Each test listens on its own OS-assigned `127.0.0.1` port. It serves the built Printers manifest and asset files, the host's built shared modules, and the repository's element loader in a minimal HTML document. It does not start the release shell or install Settings, Filament, or another app.

The disposable HTTP fixture supplies invented printer reports, Guest and Admin permission previews, and a native SSE stream. Chromium checks a live insertion without remounting or blurring the existing card, a tagged slot without Filament or any peer request, and the native stop confirmation's focus, Escape, and explicit submit. This proves the built browser composition, not product backend authorization or device behavior. It requires no Docker, workshop setup, or live equipment.
