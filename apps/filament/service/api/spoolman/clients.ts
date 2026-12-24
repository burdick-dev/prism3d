// Checks a client's contract, in `clients/`, against the Spoolman-compatible API's document
// (ADR 0014): every call it makes is one the document describes, every body it sends is one the
// document takes, and every field it reads is one the document answers. A field it `needs`, and
// fails without, must always be sent.

// biome-ignore lint/suspicious/noExplicitAny: OpenAPI documents and contracts are plain parsed data.
type Node = any;

export interface Call {
  what: string;
  method?: string;
  path?: string;
  websocket?: string;
  body?: Record<string, unknown>;
  answers: Record<string, { needs?: string[]; reads?: string[] }>;
}

export interface Contract {
  client: string;
  source: string;
  read: string;
  calls: Call[];
}

function resolve(document: Node, node: Node): Node {
  let current = node;
  while (current && typeof current.$ref === "string") {
    const path = current.$ref.replace(/^#\//, "").split("/");
    current = path.reduce((at: Node, key: string) => at?.[key], document);
  }
  return current;
}

const types = (schema: Node): string[] => (Array.isArray(schema?.type) ? schema.type : schema?.type ? [schema.type] : []);

/** The JSON type of `value`, as a schema names it. */
function typeOf(value: unknown): string {
  if (value === null) return "null";
  if (Array.isArray(value)) return "array";
  if (typeof value === "number") return Number.isInteger(value) ? "integer" : "number";
  return typeof value;
}

/** One step of a pointer from `at`: into any item of a list for `*`, else into a property, which
 * must always be sent when it is `needed`. A string says why the step can't be taken. */
function step(document: Node, at: Node, segment: string, needed: boolean): Node | string {
  if (segment === "*") {
    return types(at).includes("array") ? resolve(document, at.items) : "no list at *";
  }
  const next = at?.properties?.[segment];
  if (!next) return `no ${segment}`;
  if (needed && !at.required?.includes(segment)) return `${segment} is not always sent`;
  return resolve(document, next);
}

/** Walks `pointer`, where `*` is any item of a list, and says where it stops or is not always sent.
 * Where a schema is one of several, the pointer may follow any of them. */
function follow(document: Node, schema: Node, pointer: string, needed: boolean): string | undefined {
  const options = resolve(document, schema)?.oneOf;
  if (Array.isArray(options)) {
    const problems = options.map((option: Node) => follow(document, option, pointer, needed));
    return problems.includes(undefined) ? undefined : problems[0];
  }
  let at = resolve(document, schema);
  for (const segment of pointer.split("/").slice(1)) {
    at = step(document, at, segment, needed);
    if (typeof at === "string") return `${pointer}: ${at}`;
  }
  return undefined;
}

/** Whether `template`, such as `/field/{entity_type}`, names `path`, such as `/field/spool`. */
function names(template: string, path: string): boolean {
  const segments = template.split("/");
  const values = path.split("/");
  return segments.length === values.length && segments.every((segment, i) => matchesSegment(segment, values[i]));
}

/** Each parameter consumes at least one character. Match the literals around it in order. */
function matchesSegment(template: string, value: string): boolean {
  const parts = template.split(/\{[^{}]+\}/);
  if (parts.length === 1) return template === value;
  const prefix = parts[0];
  const suffix = parts[parts.length - 1];
  if (!value.startsWith(prefix) || !value.endsWith(suffix)) return false;
  let end = prefix.length;
  for (const literal of parts.slice(1, -1)) {
    const next = value.indexOf(literal, end + 1);
    if (next === -1) return false;
    end = next + literal.length;
  }
  return end < value.length - suffix.length;
}

/** The path item a call's path reaches: its own, or else a template that names it. */
function pathItem(document: Node, path: string): Node {
  const paths = document.paths ?? {};
  if (paths[path]) return paths[path];
  const template = Object.keys(paths).find((template) => template.includes("{") && names(template, path));
  return template ? paths[template] : undefined;
}

/** The operation a call reaches, or why it reaches none. */
function operationOf(document: Node, call: Call): Node | string {
  const path = call.websocket ?? call.path ?? "";
  const method = call.websocket ? "get" : (call.method ?? "");
  const operation = pathItem(document, path)?.[method];
  if (!operation) return `${method.toUpperCase()} ${path} is not served`;
  if (call.websocket && !operation.responses?.["299"]) return `${path} is not a websocket`;
  return operation;
}

function bodyProblems(document: Node, operation: Node, body: Record<string, unknown>): string[] {
  const schema = resolve(document, resolve(document, operation.requestBody)?.content?.["application/json"]?.schema);
  if (!schema) return ["sends a body, which is not taken"];
  return Object.entries(body).flatMap(([name, value]) => {
    const property = resolve(document, schema.properties?.[name]);
    if (!property) return [`sends ${name}, which is not taken`];
    const allowed = types(property);
    const type = typeOf(value);
    const fits = allowed.includes(type) || (type === "integer" && allowed.includes("number"));
    return fits ? [] : [`sends ${name} as ${type}, not ${allowed.join(" or ")}`];
  });
}

function answerProblems(document: Node, operation: Node, call: Call): string[] {
  return Object.entries(call.answers).flatMap(([status, fields]) => {
    const response = resolve(document, operation.responses?.[status]);
    if (!response) return [`expects ${status}, which is not described`];
    const schema = response.content?.["application/json"]?.schema;
    const pointers = [
      ...(fields.needs ?? []).map((pointer) => [pointer, true] as const),
      ...(fields.reads ?? []).map((pointer) => [pointer, false] as const),
    ];
    if (pointers.length && !schema) return [`reads ${status}, which has no JSON body`];
    return pointers.flatMap(([pointer, needed]) => {
      const problem = follow(document, schema, pointer, needed);
      return problem ? [`${status} ${problem}`] : [];
    });
  });
}

/** Every way `contract` does not fit `document`, empty when it fits. */
export function misfits(document: Node, contract: Contract): string[] {
  return contract.calls.flatMap((call) => {
    const where = call.websocket ? `websocket ${call.websocket}` : `${call.method?.toUpperCase()} ${call.path}`;
    const operation = operationOf(document, call);
    if (typeof operation === "string") return [`${contract.client}: ${operation}`];
    const problems = [
      ...(call.body ? bodyProblems(document, operation, call.body) : []),
      ...answerProblems(document, operation, call),
    ];
    return problems.map((problem) => `${contract.client} ${where}: ${problem}`);
  });
}
