set positional-arguments

# List commands without installing dependencies or starting services.
default:
    @just --list

# Check the Rust toolchain and install locked web dependencies.
setup:
    cargo --version
    rustc --version
    bun install --frozen-lockfile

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
