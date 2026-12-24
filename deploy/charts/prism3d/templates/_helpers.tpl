{{- define "prism3d.name" -}}
prism3d-{{ .Release.Name }}
{{- end -}}

{{- define "prism3d.labels" -}}
app.kubernetes.io/name: prism3d
app.kubernetes.io/instance: {{ .Release.Name | quote }}
{{- end -}}

{{- define "prism3d.sharedEnv" -}}
- name: PRISM3D_PUBLIC_URL
  value: {{ required "Set publicUrl to the browser origin" .Values.publicUrl | quote }}
{{- include "prism3d.database" . }}
{{- end -}}

{{- define "prism3d.database" }}
- name: DATABASE_URL
  valueFrom:
    secretKeyRef:
      name: {{ required "Set existingSecret to a dedicated Secret" .Values.existingSecret | quote }}
      key: DATABASE_URL
- name: PRISM3D_MACHINES_DATABASE_URL
  valueFrom:
    secretKeyRef:
      name: {{ .Values.existingSecret | quote }}
      key: PRISM3D_MACHINES_DATABASE_URL
{{- end -}}

{{- define "prism3d.filamentDatabase" -}}
- name: PRISM3D_FILAMENT_DATABASE_URL
  valueFrom:
    secretKeyRef:
      name: {{ required "Set existingSecret to a dedicated Secret" .Values.existingSecret | quote }}
      key: PRISM3D_FILAMENT_DATABASE_URL
{{- end -}}

{{- define "prism3d.production" -}}
- name: WORKFLOW_PROFILE
  value: {{ ternary "with_workflow" "without_workflow" .Values.workflow | quote }}
{{- if .Values.workflow }}
- name: PRISM3D_PRODUCTION_DATABASE_URL
  valueFrom:
    secretKeyRef:
      name: {{ .Values.existingSecret | quote }}
      key: PRISM3D_PRODUCTION_DATABASE_URL
- name: PRISM3D_HOST_GRANT_HISTORY
  valueFrom:
    secretKeyRef:
      name: {{ .Values.existingSecret | quote }}
      key: PRISM3D_HOST_GRANT_HISTORY
{{- end }}
{{- end }}

{{- define "prism3d.probe" -}}
exec:
  command: ["curl", "-fsS", "--max-time", "3", {{ . | quote }}]
timeoutSeconds: 4
periodSeconds: 5
{{- end -}}

{{- define "prism3d.projects" -}}
- name: projects
  image: {{ required "Set projects.image or disable Projects" .Values.projects.image | quote }}
  securityContext:
    runAsUser: 10001
    allowPrivilegeEscalation: false
  env:
    - name: PRISM3D_PUBLIC_URL
      value: {{ .Values.publicUrl | quote }}
    - name: DATABASE_URL
      valueFrom:
        secretKeyRef:
          name: {{ .Values.existingSecret | quote }}
          key: PRISM3D_PROJECTS_DATABASE_URL
    - name: PROJECT_BIND
      value: "127.0.0.1:8084"
    - name: PROJECT_SEARXNG_ENABLED
      value: "false"
    - name: PROJECT_STORAGE_SETTINGS_KEY_FILE
      value: /run/project-settings/key
    {{- if .Values.workflow }}
    - name: PROJECT_STAGING_DIR
      value: /run/project-staging
    {{- end }}
    {{- with .Values.projects.storageSecret }}
    {{- $secret := . }}
    {{- range $key := list "PROJECT_S3_ENDPOINT" "PROJECT_S3_REGION" "PROJECT_S3_BUCKET" "PROJECT_S3_ACCESS_KEY_ID" "PROJECT_S3_SECRET_ACCESS_KEY" }}
    - name: {{ $key }}
      valueFrom:
        secretKeyRef: {name: {{ $secret | quote }}, key: {{ $key }}}
    {{- end }}
    {{- end }}
    {{- with .Values.projects.connectorsSecret }}
    {{- $secret := . }}
    {{- range $key := list "PROJECT_DISCOVER_KEY" "PROJECT_COMMUNITY_KEY" "PROJECT_MYMINIFACTORY_CLIENT_ID" "PROJECT_MYMINIFACTORY_CLIENT_SECRET" }}
    - name: {{ $key }}
      valueFrom:
        secretKeyRef: {name: {{ $secret | quote }}, key: {{ $key }}, optional: true}
    {{- end }}
    {{- end }}
  readinessProbe:
    {{- include "prism3d.probe" "http://127.0.0.1:8084/health" | nindent 4 }}
  volumeMounts:
    - name: project-settings
      mountPath: /run/project-settings
      readOnly: true
    {{- if .Values.workflow }}
    - name: staging
      mountPath: /run/project-staging
      subPath: private
    {{- end }}
{{- end -}}
