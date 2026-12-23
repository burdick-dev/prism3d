{{- define "prism3d.health" -}}
{{- if not (regexMatch "^[a-zA-Z0-9]([a-zA-Z0-9.-]*[a-zA-Z0-9])?(:[0-9]{1,5})?$" .Values.otlpHost) }}
{{- fail "otlpHost must be a host[:port] without credentials, scheme or path" }}
{{- end }}
- name: telemetry
  image: otel/opentelemetry-collector-contrib:0.167.0@sha256:f563e1c93442c64c14b6922c9ec92ef611b74af509987e17014e685d64f2b8d0
  securityContext:
    allowPrivilegeEscalation: false
    readOnlyRootFilesystem: true
    capabilities:
      drop: [ALL]
  args: ["--config=/etc/otelcol-contrib/health.yaml"]
  env:
    - name: PRISM3D_HEALTH_URL
      value: http://127.0.0.1:8082/health
    - name: FILAMENT_HEALTH_URL
      value: http://127.0.0.1:8082/api/filament/health
    - name: CADDY_HEALTH_URL
      value: http://127.0.0.1:8080/health
    - name: PRISM3D_OTLP_HOST
      value: {{ .Values.otlpHost | quote }}
  volumeMounts:
    - name: ingress
      mountPath: /etc/otelcol-contrib/health.yaml
      subPath: health.yaml
      readOnly: true
{{- end -}}
