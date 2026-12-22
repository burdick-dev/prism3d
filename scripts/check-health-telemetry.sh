#!/bin/sh
# Check the optional workshop collector against disposable HTTP and OTLP fixtures only.
set -eu
cd "$(dirname "$0")/.."
project=prism3d-health-check-$(openssl rand -hex 8)
compose() {
  docker compose --env-file /dev/null -p "$project" -f compose.yaml "$@"
}

export PRISM3D_OTLP_HOST=sink:4318
compose config --format json | jq -e '.services.telemetry == null' >/dev/null
if PRISM3D_OTLP_HOST='' compose -f compose.telemetry.yaml config -q 2>/dev/null; then
  echo "Telemetry accepted a missing OTLP destination" >&2
  exit 1
fi
images=$(compose -f compose.telemetry.yaml config --format json | jq -er '
  .services |
  select(.telemetry.ports == null and (.telemetry.networks | keys == ["health"]) and
    (with_entries(select(.value.networks | has("health")))
     | keys == ["filament", "prism3d", "proxy", "telemetry"])) |
  {collector: .telemetry.image, proxy: .proxy.image}')

fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=sink -addext subjectAltName=DNS:sink \
  -keyout "$fixture/key" -out "$fixture/cert"
chmod 644 "$fixture/cert" # The collector's non-root UID needs only the public certificate.
cat >"$fixture/fixtures.yaml" <<EOF
networks:
  health:
    internal: true
services:
  telemetry:
    environment:
      SSL_CERT_FILE: /cert
    volumes:
      - $fixture/cert:/cert:ro
  probes:
    image: $(echo "$images" | jq -r .proxy)
    networks:
      health:
        aliases: [prism3d, filament, proxy]
    command: ["caddy", "respond", "--listen", ":8080", "--status", "503", "--header", "X-Private: private-header", "private-body"]
  sink:
    image: $(echo "$images" | jq -r .collector)
    networks: [health]
    user: "$(id -u):$(id -g)"
    volumes:
      - $fixture/cert:/cert:ro
      - $fixture/key:/key:ro
    command:
      - |
        --config=yaml:
        receivers:
          otlp:
            protocols:
              http:
                endpoint: 0.0.0.0:4318
                tls: {cert_file: /cert, key_file: /key}
        exporters:
          debug: {verbosity: detailed}
        service:
          pipelines:
            metrics: {receivers: [otlp], exporters: [debug]}
EOF
check() {
  compose -f compose.telemetry.yaml -f "$fixture/fixtures.yaml" "$@"
}
test -z "$(check ps -aq)"
trap 'check down -t 1 -v; rm -rf "$fixture"' EXIT
check run --rm --no-deps telemetry validate --config=/etc/otelcol-contrib/health.yaml
check up -d --no-deps --no-build probes sink
check up -d --no-deps --no-build telemetry
for _ in $(seq 1 40); do
  check logs sink >"$fixture/log"
  if [ "$(grep -Fc 'http.status_code: Int(503)' "$fixture/log")" -ge 3 ]; then
    for url in prism3d:8080/health filament:8080/api/filament/health proxy:8080/health; do
      grep -F "http://$url" "$fixture/log" >/dev/null
    done
    grep -F 'httpcheck.status' "$fixture/log" >/dev/null
    grep -F 'httpcheck.duration' "$fixture/log" >/dev/null
    if grep -Eq 'private-body|private-header|error\.message' "$fixture/log"; then
      echo "Health metrics included a response body, header or raw error" >&2
      exit 1
    fi
    exit 0
  fi
  sleep 1
done
check logs
exit 1
