const origin = "https://prism3d.invalid";

function directory(path: string): string {
  if (!path.startsWith("/") || path.includes("//") || /[\\?#]/.test(path)) throw new TypeError("Expected a local path");
  const { pathname } = new URL(path, origin);
  if (pathname !== path) throw new TypeError("Expected a normalized path");
  return pathname.endsWith("/") ? pathname : `${pathname}/`;
}

export interface InstalledApi {
  readonly id: string;
  /** Logical API directory, without the document's ingress prefix. */
  readonly apiBase: string;
}

export class AppAddresses {
  readonly #prefix: string;
  readonly #bases = new Map<string, string>();

  constructor(ingressPath: string, installed: readonly InstalledApi[]) {
    this.#prefix = directory(ingressPath || "/").slice(0, -1);
    for (const { id, apiBase } of installed) {
      if (this.#bases.has(id)) throw new TypeError(`Duplicate installed app: ${id}`);
      this.#bases.set(id, this.#prefix + directory(apiBase));
    }
  }

  apiBase(owner: string) {
    return this.#bases.get(owner);
  }

  permissions() {
    return `${this.#prefix}/api/session/permissions`;
  }
}

/** API operations name paths relative to their owner's configured directory. */
export function apiUrl(base: string, path: string): string {
  const target = new URL(path, origin + base);
  const relative = !/^[/\\\s]|^[a-z][a-z\d+.-]*:/i.test(path);
  if (!relative || target.origin !== origin || !target.pathname.startsWith(base) || target.hash) {
    throw new TypeError("API request must stay in its installed app directory");
  }
  return target.pathname + target.search;
}
