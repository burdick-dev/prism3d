type ImportElement = (name: string) => Promise<unknown>;

export type ElementPublication = {
  readonly tag: string;
  readonly module: string;
  readonly stylesheet: string;
};

interface PublishedConstructor extends CustomElementConstructor {
  readonly disabledFeatures?: readonly string[];
}

function isElementModule(value: unknown): value is { readonly element: PublishedConstructor } {
  return (
    typeof value === "object" &&
    value !== null &&
    "element" in value &&
    typeof value.element === "function" &&
    value.element.prototype instanceof HTMLElement
  );
}

function registerLightDom(tag: string, element: PublishedConstructor) {
  // Native registration also blocks closed roots and calls to Element.prototype.attachShadow.
  class LightDomEntry extends element {
    static override readonly disabledFeatures = [...(element.disabledFeatures ?? []), "shadow"];
  }
  customElements.define(tag, LightDomEntry);
}

function addStylesheet(href: string) {
  const link = document.createElement("link");
  link.rel = "stylesheet";
  link.href = href;
  const ready = new Promise<void>((resolve, reject) => {
    link.addEventListener("load", () => resolve(), { once: true });
    link.addEventListener("error", () => reject(new Error(`Element stylesheet unavailable: ${href}`)), { once: true });
  });
  document.head.append(link);
  return { link, ready };
}

async function register(publication: ElementPublication, importElement: ImportElement) {
  const { link, ready } = addStylesheet(publication.stylesheet);
  try {
    await ready;
    const module = await importElement(publication.module);
    if (!isElementModule(module)) throw new Error(`Missing element constructor: ${publication.module}`);
    registerLightDom(publication.tag, module.element);
  } catch (error) {
    link.remove();
    throw error;
  }
}

export function elementLoader(importElement: ImportElement = (name) => import(/* @vite-ignore */ name)) {
  const loads = new Map<string, Promise<void>>();
  return async (publication: ElementPublication) => {
    let ready = loads.get(publication.tag);
    if (!ready) {
      // Retain failed loads too; a new document is needed to retry an imported module.
      ready = register(publication, importElement);
      loads.set(publication.tag, ready);
    }
    await ready;
    return document.createElement(publication.tag);
  };
}
