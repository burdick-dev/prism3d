// Disposable Core protocol shared by the manual installs and Supervisor.
// Only the fixture changes readings. There is no service-call implementation.
export const version = "2026.12.4";
const devices = [
  { id: "probe", name: "Dryer probe", area_id: "workshop" },
  { id: "meter", name: "Wall meter", area_id: "workshop" },
];
const entities = [
  { ei: "sensor.dryer_humidity", di: "probe", en: "Humidity" },
  { ei: "sensor.dryer_temperature", di: "probe", en: "Temperature" },
  { ei: "sensor.room_temperature", di: "probe", en: "Room temperature" },
  { ei: "sensor.dryer_power", di: "meter", en: "Live power" },
  { ei: "sensor.dryer_energy", di: "meter", en: "Energy" },
];

function reading(entity_id, device_class, state, unit_of_measurement) {
  const state_class = device_class === "energy" ? "total_increasing" : "measurement";
  return { entity_id, state, attributes: { device_class, state_class, unit_of_measurement } };
}

function humidity(value) {
  return reading("sensor.dryer_humidity", "humidity", value, "%");
}

function power(watts) {
  return reading("sensor.dryer_power", "power", watts, "W");
}

function query(type, value, watts, energy) {
  switch (type) {
    case "config/device_registry/list":
      return devices;
    case "config/area_registry/list":
      return [{ area_id: "workshop", name: "Workshop" }];
    case "config/entity_registry/list_for_display":
      return { entities };
    case "config/entity_registry/list":
      return entities.map(({ ei, di, en }) => ({ entity_id: ei, device_id: di, name: en }));
    case "get_states":
      return [
        humidity(value),
        reading("sensor.dryer_temperature", "temperature", "46", "°C"),
        reading("sensor.room_temperature", "temperature", "19", "°C"),
        power(watts),
        reading("sensor.dryer_energy", "energy", energy, "kWh"),
      ];
  }
}

function send(socket, frame) {
  socket.send(JSON.stringify(frame));
}

function authenticate(socket, command, supervisor) {
  const token = command.access_token;
  // A second manual credential sees one missing measurement on the same source.
  const valid = supervisor ? token === supervisor.token : ["fixture-dryer", "fixture-dryer-missing"].includes(token);
  if (command.type !== "auth" || !valid) {
    send(socket, { type: "auth_invalid", message: "Invalid access" });
    return socket.close();
  }
  socket.data.authenticated = true;
  socket.data.missing = !supervisor && token === "fixture-dryer-missing";
  send(socket, { type: "auth_ok", ha_version: version });
}

export function homeAssistant(supervisor) {
  const sensors = new Set();
  let online = true;
  let value = "41";
  let watts = "187";
  let energy = "12.5";
  let snapshots = 0;
  let serviceCalls = 0;

  function change(old_state, new_state) {
    const data = { entity_id: new_state.entity_id, old_state, new_state };
    const event = { event_type: "state_changed", data, origin: "LOCAL", time_fired: new Date().toISOString() };
    for (const socket of sensors) {
      const id = socket.data.subscription;
      if (id !== undefined) send(socket, { type: "event", id, event });
    }
  }

  function setHumidity(next) {
    change(humidity(value), humidity(next));
    value = next;
  }

  function setPower(next) {
    if (watts !== next) snapshots = 0;
    change(power(watts), power(next));
    watts = next;
  }

  function control(action) {
    switch (action) {
      case "missing":
        setHumidity("unavailable");
        break;
      case "recover":
        setHumidity("37");
        break;
      case "heat":
        // The subscriber may still know only the first device linked.
        setHumidity("40");
        setPower("241");
        break;
      case "standby":
        energy = "12.5001";
        setPower("2");
        break;
      case "power-missing":
        setPower("unavailable");
        break;
      case "stats":
        return Response.json({ snapshots, serviceCalls });
      case "disconnect":
        online = false;
        for (const socket of sensors) socket.terminate();
        break;
      case "reset":
        online = true;
        energy = "12.5";
        setPower("187");
        setHumidity("41");
        break;
      default:
        return new Response(null, { status: 404 });
    }
    return new Response(null, { status: 204 });
  }

  function message(socket, message) {
    const command = JSON.parse(message);
    if (!socket.data.authenticated) return authenticate(socket, command, supervisor);
    const { id, type } = command;
    const reply = (result) => send(socket, { type: "result", id, success: true, result });
    // Both clients use the same handshake. Classify by the first command so
    // sensor failures never interrupt user verification on its own socket.
    if (type === "config/auth/list") {
      if (!supervisor || sensors.has(socket)) return socket.close();
      socket.data.identity = true;
      return reply(supervisor.accounts());
    }
    if (socket.data.identity) return socket.close();
    if (!online) return socket.terminate();
    sensors.add(socket);
    if (type === "call_service") serviceCalls++;
    if (type === "ping") return send(socket, { type: "pong", id });
    if (type === "subscribe_events" && command.event_type === "state_changed") {
      socket.data.subscription = id;
      return reply(null);
    }
    if (type === "get_states") snapshots++;
    const result = query(type, socket.data.missing ? "unavailable" : value, watts, energy);
    if (result === undefined) return socket.close();
    reply(result);
  }

  const websocket = {
    open(socket) {
      send(socket, { type: "auth_required", ha_version: version });
    },
    message,
    close(socket) {
      sensors.delete(socket);
    },
  };
  return { websocket, control };
}
