# Security Policy

Kora handles personal notes, local sync, and encrypted secrets. Security is a top priority.

## Core Security Guarantees
- User notes are stored locally on disk as plain Markdown; Kora never uploads user data to any Kora-operated cloud.
- Secrets stored in `kora-secrets` are encrypted at rest and redacted from process stdout/stderr before any output reaches an LLM.
- AI tool access via `kora-mcp` is scoped per topic; private topics are excluded by default.

## Reporting a Vulnerability
Please **do not** open a public GitHub issue for security vulnerabilities.
Use GitHub Security Advisories (`Security → Advisories → Report a vulnerability`) or contact the maintainer directly. We aim to respond within 48 hours.
