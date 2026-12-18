// Compares the Spoolman-compatible API's document with Spoolman's own, for the release it follows
// (ADR 0014). Every route it serves must be one Spoolman serves, taking and answering the same
// shapes, and every difference must be one the document marks `x-differs`, saying why.

// biome-ignore lint/suspicious/noExplicitAny: OpenAPI documents are plain parsed JSON.
type Node = any;

const methods = ["get", "put", "post", "patch", "delete"];

/** What a local `$ref` names in `document`, followed until it names no other. */
function resolve(document: Node, node: Node): Node {
  let current = node;
  const seen = new Set<string>();
  while (current && typeof current.$ref === "string") {
    if (seen.has(current.$ref)) throw new Error(`${current.$ref} refers to itself`);
    seen.add(current.$ref);
    const path = current.$ref.replace(/^#\//, "").split("/");
    current = path.reduce((at: Node, key: string) => at?.[key], document);
  }
  return current;
}

/** Spoolman writes an optional value as `anyOf: [X, null]`; this is X, and whether null was allowed. */
function unwrap(document: Node, node: Node): Node {
  const schema = resolve(document, node) ?? {};
  const options = schema.anyOf;
  if (!Array.isArray(options)) return schema;
  const values = options.filter((option: Node) => resolve(document, option)?.type !== "null");
  return values.length === 1 ? { ...schema, anyOf: undefined, ...resolve(document, values[0]) } : schema;
}

const types = (schema: Node): string[] =>
  (Array.isArray(schema?.type) ? schema.type : schema?.type ? [schema.type] : []).filter((type: string) => type !== "null");

/** The values a schema allows, if it lists them. */
const allowed = (schema: Node): unknown[] | undefined =>
  schema.const !== undefined ? [schema.const] : schema.enum;

class Comparison {
  readonly found: string[] = [];
  private readonly compared = new Set<string>();

  constructor(
    private readonly ours: Node,
    private readonly theirs: Node,
  ) {}

  private differ(where: string, what: string, marked: Node) {
    if (marked?.["x-differs"] === undefined) this.found.push(`${where}: ${what}`);
  }

  /** Our schema may be narrower than Spoolman's, but takes and answers nothing it would not. */
  schemas(where: string, ourNode: Node, theirNode: Node) {
    const key = `${JSON.stringify(ourNode)}|${JSON.stringify(theirNode)}`;
    if (this.compared.has(key)) return;
    this.compared.add(key);
    const ours = unwrap(this.ours, ourNode);
    const theirs = unwrap(this.theirs, theirNode);
    this.types(where, ours, theirs);
    this.values(where, ours, theirs);
    this.children(where, ours, theirs);
  }

  private types(where: string, ours: Node, theirs: Node) {
    const theirTypes = types(theirs);
    const extra = types(ours).filter((type) => !theirTypes.includes(type));
    if (theirTypes.length && extra.length) this.differ(where, `is ${extra.join(", ")}, not ${theirTypes.join(", ")}`, ours);
  }

  private values(where: string, ours: Node, theirs: Node) {
    const values = allowed(theirs);
    if (!values) return;
    const ourValues = allowed(ours);
    if (!ourValues || ourValues.some((value) => !values.includes(value))) {
      this.differ(where, `allows values Spoolman does not: ${JSON.stringify(ourValues ?? "any")}`, ours);
    }
  }

  /** A list's items, a map's values and an object's properties. */
  private children(where: string, ours: Node, theirs: Node) {
    if (theirs.items || ours.items) this.schemas(`${where}[]`, ours.items ?? {}, theirs.items ?? {});
    if (typeof theirs.additionalProperties === "object") {
      this.schemas(`${where}{}`, ours.additionalProperties ?? {}, theirs.additionalProperties);
    }
    if (theirs.properties || ours.properties) this.objects(where, ours, theirs);
  }

  private objects(where: string, ours: Node, theirs: Node) {
    const ourNames = Object.keys(ours.properties ?? {});
    const theirNames = Object.keys(theirs.properties ?? {});
    const added = ourNames.filter((name) => !theirNames.includes(name));
    const missing = theirNames.filter((name) => !ourNames.includes(name));
    if (added.length) this.differ(where, `has ${added.join(", ")}, which Spoolman does not`, ours);
    if (missing.length) this.differ(where, `lacks ${missing.join(", ")}`, ours);
    const optional = (theirs.required ?? []).filter((name: string) => !(ours.required ?? []).includes(name));
    if (optional.length) this.differ(where, `does not require ${optional.join(", ")}`, ours);
    for (const name of ourNames.filter((name) => theirNames.includes(name))) {
      this.schemas(`${where}.${name}`, ours.properties[name], theirs.properties[name]);
    }
  }

  /** The body of a request or an answer, by media type. */
  private bodies(where: string, ours: Node, theirs: Node) {
    for (const [media, content] of Object.entries<Node>(ours?.content ?? {})) {
      const their = theirs?.content?.[media];
      if (!their) this.differ(where, `answers ${media}, which Spoolman does not`, ours);
      else this.schemas(`${where} ${media}`, content.schema, their.schema);
    }
  }

  operation(where: string, ours: Node, theirs: Node, ourParameters: Node[], theirParameters: Node[]) {
    this.parameters(where, ourParameters, theirParameters);
    if (ours.requestBody || theirs.requestBody) {
      this.bodies(`${where} request`, resolve(this.ours, ours.requestBody), resolve(this.theirs, theirs.requestBody));
    }
    this.responses(where, ours, theirs);
  }

  private parameters(where: string, ourParameters: Node[], theirParameters: Node[]) {
    const theirsByName = new Map(
      theirParameters.map((parameter) => resolve(this.theirs, parameter)).map((parameter) => [parameter.name, parameter]),
    );
    for (const parameter of ourParameters.map((node) => resolve(this.ours, node))) {
      const their = theirsByName.get(parameter.name);
      if (!their || their.in !== parameter.in) this.differ(where, `takes ${parameter.name}, which Spoolman does not`, parameter);
      else this.schemas(`${where} ${parameter.name}`, parameter.schema, their.schema);
    }
  }

  private responses(where: string, ours: Node, theirs: Node) {
    const ourStatuses = Object.keys(ours.responses ?? {});
    const left = Object.keys(theirs.responses ?? {}).filter((status) => !ourStatuses.includes(status));
    if (left.length) this.differ(where, `does not answer ${left.join(", ")}`, ours);
    for (const status of ourStatuses) {
      this.response(`${where} ${status}`, resolve(this.ours, ours.responses[status]), theirs.responses?.[status]);
    }
  }

  private response(where: string, ours: Node, theirs: Node) {
    if (!theirs) this.differ(where, "Spoolman does not answer it", ours);
    else if (ours["x-differs"] !== undefined) this.found.push(`${where}: marked x-differs, but Spoolman answers it`);
    else this.bodies(where, ours, resolve(this.theirs, theirs));
  }

  paths() {
    for (const [path, item] of Object.entries<Node>(this.ours.paths ?? {})) {
      const their = this.theirs.paths?.[path];
      for (const method of methods.filter((method) => item[method])) {
        const where = `${method.toUpperCase()} ${path}`;
        const operation = item[method];
        if (!their?.[method]) {
          this.differ(where, "Spoolman does not serve it", operation);
          continue;
        }
        const ourParameters = [...(item.parameters ?? []), ...(operation.parameters ?? [])];
        const theirParameters = [...(their.parameters ?? []), ...(their[method].parameters ?? [])];
        this.operation(where, operation, their[method], ourParameters, theirParameters);
      }
    }
  }
}

/** Every unmarked difference between `ours` and Spoolman's document `theirs`, empty when there is none. */
export function differences(ours: Node, theirs: Node): string[] {
  const comparison = new Comparison(ours, theirs);
  comparison.paths();
  return comparison.found;
}
