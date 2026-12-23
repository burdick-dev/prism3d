import { defineSignIn } from "../../../../host/web/src/sign-in/sign-in";

const mounted = new Set<HTMLElement>();

export function unmount() {
  for (const element of mounted) element.remove();
  mounted.clear();
}

export function mount(product?: "filament") {
  defineSignIn();
  const element = document.createElement("prism3d-sign-in");
  if (product) element.setAttribute("product", product);
  document.body.append(element);
  mounted.add(element);
  return element;
}

export function asInput(node: HTMLElement) {
  if (!(node instanceof HTMLInputElement)) throw new Error("Expected an input");
  return node;
}

export function asButton(node: HTMLElement) {
  if (!(node instanceof HTMLButtonElement)) throw new Error("Expected a button");
  return node;
}
