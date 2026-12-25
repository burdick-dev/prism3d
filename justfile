set positional-arguments

# List commands without installing dependencies or starting services.
default:
    @just --list

# Check the Rust toolchain and install locked web dependencies.
setup:
    cargo --version
    rustc --version
    bun install --frozen-lockfile

# Start the throwaway workshop from this checkout at http://localhost:8080.
up *args:
    docker compose up --build -d --wait "$@"

# Stop the workshop and keep its data, or pass -v to remove the data too.
down *args:
    docker compose down "$@"

# Follow the workshop's logs, or one service's, e.g. just logs prism3d.
logs *args:
    docker compose logs -f "$@"

# Start disposable standalone Filament at http://localhost:18080.
filament-up *args:
    FILAMENT_STANDALONE_SESSION_KEY="${FILAMENT_STANDALONE_SESSION_KEY:-$(openssl rand -base64 32)}" docker compose -f compose.filament.yaml up --build -d --wait "$@"

# Stop standalone Filament and keep its data, or pass -v to remove the data too.
filament-down *args:
    FILAMENT_STANDALONE_SESSION_KEY=unused docker compose -f compose.filament.yaml down "$@"

# Serve a release with Vite against the service on port 8080: workshop, filament or projects.
dev release="workshop":
    bun run build:elements
    bun run --cwd host/web vite -c release.config.ts --mode "$1"

# Serve the prism3d.app site with live reload, without search.
site *args:
    bun run --cwd site dev "$@"

# Build the prism3d.app site and serve the result, with search.
site-preview *args:
    bun run build:site
    bun run --cwd site preview "$@"

# Preview CI for your branch and local edits, or pass repo-relative paths.
plan *paths:
    python3 -m tools.ci.local_plan "$@"

# Run Rust and web checks for a full-stack app, e.g. just check printers.
check owner: (lint-rust owner) (rust owner) (web owner)

# Check one Rust owner's formatting, Clippy and lint budget.
lint-rust owner:
    python3 -m tools.ci.rust_owners lint "$1"
    python3 -m tools.ci.ratchet clippy --owner "$1"

# Test one Rust owner or the prism3d bundle without coverage instrumentation.
rust owner:
    python3 -m tools.ci.rust_owners run "$1"

# Lint and test one web owner and build its app publication.
web owner:
    python3 -m tools.ci.web_lint "$1"
    python3 -m tools.ci.web_owners run "$1" "coverage/web/$1"

# Run a disposable browser sandbox, e.g. just e2e composed --grep sign-in.
e2e suite *args:
    python3 -m tools.e2e.sandbox "$@"

# Run the repository tooling tests.
tools:
    python3 -B -m unittest discover -s tools -t . -p '*_test.py'
