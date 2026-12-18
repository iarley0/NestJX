# Security policy

NestJX v0.1.0 is experimental. Reports for the current development tree and the v0.1.x line are welcome. There is no long-term support or guaranteed response window.

## Report privately

Use **Security → Report a vulnerability** in the repository when [GitHub private reporting](https://docs.github.com/en/code-security/how-tos/report-and-fix-vulnerabilities/report-privately) is enabled. If that option is absent, open a public issue requesting a private contact channel only. Wait for the maintainers to establish that channel before sharing sensitive details.

Send the affected revision, OS, Node and Rust versions, relevant configuration, impact, and a minimal local reproduction with synthetic data. Remove tokens, keys, personal data and production traffic. Test only systems you own or have permission to test. Keep exploit details private while maintainers reproduce the issue, coordinate a fix and regression test, and agree on disclosure timing with you.

## Operational boundaries

- Hyper parses HTTP/1 requests. The server limits the request head to 16 KiB and uses Hyper's default 100-field cap. It rejects a missing HTTP/1.1 Host, duplicate Host, Authorization or Content-Type fields, and conflicting absolute-form authorities. See [RFC 9112, section 3.2](https://www.rfc-editor.org/rfc/rfc9112.html#section-3.2). Align reverse proxy and backend parsing and size policies. Apply a trusted host allowlist at the edge.
- The defaults are 1 MiB per body, 1,024 connections, 128 concurrent requests and a 128-entry native callback queue. The header read and body-plus-dispatch stages each have a 30-second deadline. Response bodies are buffered without an application-independent size cap. Limit returned data and use upstream connection and rate limits.
- Native rejection can occur before CORS, logging or exception filters. Use guards for authorization and DTO validation for untrusted input. CORS controls browser access to responses. It cannot authenticate a caller or replace CSRF protection.
- A disconnected client or a timeout can leave Node work running. Bound downstream operations and design writes for safe retries. A reachable, permanently pending handler can retain a JS permit.
- Hyper owns HTTP framing. The adapter rejects header injection and second sends. Unexpected controller failures use a generic 500 by default. Explicit exception bodies, custom filters, logs and application responses can expose details. Review them before deployment.

See [stress tests](tests/stress/http.test.ts), [native integration tests](packages/native/test/http.test.ts) and the [threading model](docs/threading-model.md). These checks cover specific regressions. They do not constitute a security audit.
