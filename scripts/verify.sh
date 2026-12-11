#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

echo "==> Rust format check"
cargo fmt --all -- --check

echo "==> Rust clippy"
cargo clippy --workspace --all-targets -- -D warnings

echo "==> Rust tests"
cargo test --workspace

if [ -f "apps/desktop/package.json" ]; then
  echo "==> Desktop frontend typecheck & build"
  pnpm --filter @bandito/desktop test
  pnpm --filter @bandito/desktop typecheck
  pnpm --filter @bandito/desktop build
fi

if [ -f "apps/desktop/src-tauri/Cargo.toml" ]; then
  echo "==> Tauri backend check"
  cargo check --manifest-path apps/desktop/src-tauri/Cargo.toml
fi

echo "==> ALL CHECKS PASSED"
