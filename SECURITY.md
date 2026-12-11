# Security Policy

Bandito handles personal notes, local sync, and encrypted secrets. Security is a top priority.

## Core Security Guarantees
- Bandito stores notes locally as plain Markdown. When you sync to Bandito Cloud, it sends a snapshot of your topics, notes and portable settings. Cloud sign-in credentials, calendar subscriptions and the local secret store stay on the device.
- Secrets stored in `bandito-secrets` are encrypted at rest and redacted from process stdout/stderr before any output reaches an LLM.
- AI tool access via `bandito-mcp` is scoped per topic; private topics are excluded by default.

## Reporting a Vulnerability
Please **do not** open a public GitHub issue for security vulnerabilities.
Use GitHub Security Advisories (`Security → Advisories → Report a vulnerability`) or contact the maintainer directly. We aim to respond within 48 hours.
