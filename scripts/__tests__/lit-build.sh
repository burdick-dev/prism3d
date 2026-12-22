#!/bin/sh
# Exercise the build gates in a disposable copy, never in the developer's checkout.
set -eu

fixture=$(mktemp -d)
trap 'rm -rf "$fixture"' EXIT
tar --exclude=node_modules --exclude=dist -cf "$fixture/web-workspace.tar" \
  .gitignore package.json bun.lock biome.json apps/sample/web host/web shared/web \
  scripts/size-budget.sh web/src/appearance-canvas.css web/src/tokens.css

cd "$fixture"
tar -xf web-workspace.tar
git init -q
bun install --frozen-lockfile
bun run build:bare
bunx biome ci --error-on-warnings apps host shared

export CI=1 NO_COLOR=1
expect_failure() {
  label=$1
  shift
  if "$@" > failure.log 2>&1; then
    printf 'Unexpected pass: %s\n' "$label" >&2
    return 1
  fi
  printf 'Rejected: %s\n' "$label"
}

source_dir=apps/sample/web/src
record="$source_dir/elements/record/record.ts"
manifest=apps/sample/web/manifest.json
config=apps/sample/web/vite.config.ts
cp "$record" record.original
cp "$manifest" manifest.original
cp "$config" config.original

# Type-only re-exports would disappear from Vite's output and must still be rejected.
mkdir -p apps/sibling/web/src "$source_dir/elements/sibling"
printf 'export type PrivateRecord = string;\n' > apps/sibling/web/src/probe.ts
printf 'export type { PrivateRecord } from "../../../sibling/web/src/probe";\n' > "$source_dir/probe.ts"
expect_failure 'cross-app import' bun run build:bare
rm "$source_dir/probe.ts"

printf 'export type PrivateField = string;\n' > "$source_dir/elements/sibling/probe.ts"
printf 'export type { PrivateField } from "../sibling/probe";\n' > "$source_dir/elements/record/probe.ts"
expect_failure 'another element private source import' bun run build:bare
rm "$source_dir/elements/record/probe.ts"

printf 'export type { PrivateField } from "./elements/sibling/probe";\n' > "$source_dir/probe.ts"
expect_failure 'direct page import of an element' bun run build:bare
rm "$source_dir/probe.ts"

# Keep the private method used so only the template analyzer rejects the binding.
sed 's/@click=${this.select}/@click=${[123, this.select]}/' record.original > "$record"
bunx tsc -p shared/web
expect_failure 'noncallable Lit template handler' bun run build:bare
cp record.original "$record"

sed 's/"tag": "sample-record"/"tag": "wrong-record"/' manifest.original > "$manifest"
expect_failure 'tag with the wrong app prefix' bun run build:bare
jq '.elements += .elements' manifest.original > "$manifest"
expect_failure 'duplicate published tag' bun run build:bare
cp manifest.original "$manifest"

sed 's/external: \["lit"\]/external: []/' config.original > "$config"
expect_failure 'bundled copy of Lit' bun run build:bare
cp config.original "$config"

printf 'export const wrongType: string = 42;\n' > "$source_dir/probe.ts"
expect_failure 'TypeScript type mismatch' bun run build:bare
printf 'export const badSpacing      = 42;\n' > "$source_dir/probe.ts"
expect_failure 'Biome formatting violation' bunx biome ci --error-on-warnings "$source_dir/probe.ts"

awk 'BEGIN { for (line = 0; line < 251; line++) print "// line" }' > "$source_dir/probe.ts"
git add "$source_dir/probe.ts"
: > empty-budget.txt
expect_failure 'oversized element source' sh scripts/size-budget.sh empty-budget.txt
git rm -fq "$source_dir/probe.ts"
sh scripts/size-budget.sh empty-budget.txt

bun run build:bare
