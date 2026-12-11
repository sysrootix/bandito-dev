# Repository Guidelines for Agents & Contributors

- Follow the crate boundaries in `docs/ARCHITECTURE.md` and the visual rules in `docs/DESIGN_SYSTEM.md`.
- Never commit personal data, real vaults, or secret keys.
- Keep main UI screens understandable to non-developers (friendly Russian/English copy, no raw developer jargon on home screens).
- Keep the product brand centralized in `apps/desktop/src/config/brand.ts` so renaming is trivial.
- Every Rust crate must compile cleanly (`cargo clippy --workspace --all-targets -- -D warnings`) and have unit tests (`cargo test --workspace`).
- Always verify changes with `./scripts/verify.sh` before finishing.
