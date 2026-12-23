import type { DataOwner, Mutation, RequestContext, Resource } from "@prism3d/shared/runtime";
import { connectionPath } from "./connection-api";
import { answer, host, list, noContent, type Outcome, object, outcome, RequestFailure, text } from "./requests";
import { type Choices, type Discovery, discoveryFrom, type SensorType, type Source, sensorTypes } from "./sensors";

export type Destination = { id: string; name: string; kind?: string };

export type Binding = {
  target: string;
  revision: string;
  deviceId: string;
  deviceName: string;
  entities: Choices;
  source?: Source;
};

export type Link = Source & {
  target: string;
  deviceId: string;
  deviceName: string;
  entities: Choices;
  revision?: string | undefined;
};

type Adapter = {
  owner: DataOwner;
  path: string;
  decode: (dto: unknown) => Binding;
  assignment: (link: Link) => object;
  destinations: Resource<Destination[]>;
  retryStartup?: boolean;
};

const filament = { id: "filament" };

function commonBinding(dto: Record<string, unknown>, target: unknown, type: SensorType): Binding {
  const ids = object(dto["entities"]);
  const entities: Choices = {};
  for (const role of sensorTypes[type].roles) {
    if (ids[role] != null) entities[role] = text(ids[role]);
  }
  return {
    target: text(target),
    revision: text(dto["revision"]),
    deviceId: text(dto["device_id"]),
    deviceName: text(dto["device_name"]),
    entities,
  };
}

const powerAssignment = (link: Link) => ({
  device_id: link.deviceId,
  source: link.source,
  entities: link.entities,
});

// The existing printer service mounts power bindings alongside host configuration,
// and its fleet list at the exact /api/printers path. Neither is a /api/printers/ child.
export const powerAdapter: Adapter = {
  owner: host,
  path: `${connectionPath}/power`,
  decode(value) {
    const dto = object(value);
    return commonBinding(dto, dto["printer_id"], "power");
  },
  assignment: powerAssignment,
  destinations: {
    owner: host,
    key: ["home-assistant", "printer-destinations"],
    staleTime: 0,
    read: (context) =>
      answer(context, "printers", "Could not read printers.", (value) =>
        list(value, (entry) => {
          const { id, name } = object(entry);
          return { id: text(id), name: text(name) };
        }),
      ),
  },
};

function places(value: unknown, printers: boolean) {
  return list(object(value)["places"], (entry) => {
    const { code, name, kind } = object(entry);
    return { id: text(code), name: text(name), kind: text(kind) };
  }).filter(
    ({ kind }) =>
      kind === "shelf" ||
      kind === "cabinet" ||
      kind === "dryer" ||
      (printers && (kind === "ams" || kind === "external")),
  );
}

export function climateAdapter(printers: boolean): Adapter {
  return {
    owner: filament,
    path: "place-climate",
    decode(value) {
      const dto = object(value);
      return {
        ...commonBinding(dto, dto["place"], "climate"),
        source: { source: text(dto["source"]), source_id: text(dto["source_id"]) },
      };
    },
    assignment: (link) => ({ ...powerAssignment(link), source_id: link.source_id, device_name: link.deviceName }),
    destinations: {
      owner: filament,
      key: ["home-assistant", "place-destinations", printers],
      staleTime: 0,
      read: (context) =>
        answer(context, "places", "Could not read filament places.", (value) => places(value, printers)),
    },
    retryStartup: true,
  };
}

async function readBindings(adapter: Adapter, type: SensorType, context: RequestContext) {
  const read = () =>
    answer(context, adapter.path, `Could not read saved ${type} sensors.`, (value) =>
      list(object(value)["bindings"], adapter.decode),
    );
  try {
    return await read();
  } catch (error) {
    if (!adapter.retryStartup || !(error instanceof RequestFailure) || error.status < 500 || error.ingressDenied) {
      throw error;
    }
    // The service may still be starting when Settings appears. Retry only a
    // server outage, never an empty list, access denial or cancelled read.
    await waitForStartup(context.signal);
    return read();
  }
}

function waitForStartup(signal: AbortSignal) {
  return new Promise<void>((resolve, reject) => {
    signal.throwIfAborted();
    const timer = setTimeout(() => {
      signal.removeEventListener("abort", cancel);
      resolve();
    }, 250);
    function cancel() {
      clearTimeout(timer);
      reject(new RequestFailure("Place sensor request was cancelled."));
    }
    signal.addEventListener("abort", cancel, { once: true });
  });
}

export function discoveryResource(visit: string): Resource<Discovery> {
  return {
    owner: host,
    key: ["home-assistant", "discovery", visit],
    staleTime: 0,
    read: (context) =>
      answer(context, `${connectionPath}/devices`, "Could not read devices from Home Assistant.", discoveryFrom),
  };
}

export function bindingResource(type: SensorType, adapter: Adapter): Resource<Binding[]> {
  return {
    owner: adapter.owner,
    key: ["home-assistant", type, "bindings"],
    staleTime: 0,
    read: (context) => readBindings(adapter, type, context),
  };
}

export type BindingAction = { kind: "save"; link: Link } | { kind: "remove"; binding: Binding };

export function bindingFailure(action: BindingAction) {
  return action.kind === "remove"
    ? "Could not remove the sensor."
    : action.link.revision === undefined
      ? "Could not add the sensor."
      : "Could not update the sensor.";
}

export function bindingMutation(type: SensorType, adapter: Adapter): Mutation<BindingAction, Outcome<Binding | null>> {
  const { owner, key } = bindingResource(type, adapter);
  return {
    owner,
    record: (action) => [...key, action.kind === "save" ? action.link.target : action.binding.target],
    write(action, context) {
      const { target, revision } = action.kind === "save" ? action.link : action.binding;
      const query = revision === undefined ? "" : `?${new URLSearchParams({ revision })}`;
      const path = `${adapter.path}/${encodeURIComponent(target)}${query}`;
      const fallback = bindingFailure(action);
      return outcome(
        () =>
          action.kind === "remove"
            ? noContent(context, path, fallback, { method: "DELETE" })
            : answer(context, path, fallback, adapter.decode, { method: "PUT", body: adapter.assignment(action.link) }),
        fallback,
      );
    },
    effects(result, _, cache) {
      if (result.ok || result.error.status === 409) cache.invalidate(key);
    },
  };
}
