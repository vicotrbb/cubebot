# Contributing

Read [ARCHITECTURE](ARCHITECTURE.md) and the relevant [decisions](docs/adr/README.md) before changing behavior. [AGENTS.md](AGENTS.md) holds the repository rules for people and coding agents alike.

## Set up

You need Rust through rustup, Bun 1.4.0, Node 24.18.0, uv 0.11.26, just 1.55.1, ShellCheck, and a C compiler. The repository pins Rust 1.96.0 and Python 3.14.6.

```sh
just bootstrap   # install the locked dependencies and the complexity checker
just check       # formatting, lint, complexity gate, tests and builds
just smoke       # start the built services, check them, stop them
```

Run the API and the console in two terminals, then open <http://localhost:3000>:

```sh
just dev-api
just dev-web
```

To run the whole platform from source as an installation would, use `just up` (and `just admin` to create the administrator); `just down` stops it and keeps your data. Building the `kvm` sandbox also needs `make`, `gcc`, `flex`, `bison`, `bc` and the libelf headers.

`just integration` runs the database, HTTP and OpenID Connect tests against a throwaway PostgreSQL. The [operator and API reference](docs/reference.md) covers configuration, the local database and container builds.

## Layout

| Path                | What lives there                                                      |
| ------------------- | --------------------------------------------------------------------- |
| `apps/orchestrator` | The control plane: identity, PostgreSQL, HTTP API and agent lifecycle |
| `apps/agent`        | The agent runtime, which runs its own tools inside its sandbox        |
| `apps/sandbox`      | `cubebot-sandbox`, the in-house KVM virtual machine monitor           |
| `apps/web`          | The console and installable app (TanStack Start)                      |
| `modules/`          | Shared contracts, model providers and connectors                      |
| `deploy/`           | The installer, Docker Compose files and the Helm chart                |
| `site/`             | The public website                                                    |
| `docs/adr/`         | Accepted product and architecture decisions                           |

## Before you open a change

```sh
just check        # formatting, lint, complexity gate, tests, builds
just smoke        # built HTTP services
just integration  # when you touch PostgreSQL, HTTP or identity
```

Say in the change which of these you ran. A passing build, liveness response or mock provider is not evidence of agent, security, recovery or scale behavior.

## Code rules

- **Errors keep their cause.** Wrap an error with context instead of replacing it; never `map_err(|_| ...)` a failure you could carry. Use `#[source]` or `#[from]` on error variants so the chain reaches the log. Redact secrets, not causes.
- **Tracing at boundaries.** Instrument entry and exit points: HTTP handlers, provider calls, Kubernetes calls, database transactions and agent-loop steps. Log once where an error is handled, not at every layer it passes through. Never log credentials, tokens or model-visible secrets.
- **Compile-time-checked SQL.** Use `sqlx::query!` and `query_as!` so queries are checked against the schema at build time, and commit the prepared `.sqlx` metadata so offline builds keep working. Runtime-built SQL needs a reason in the change.
- **Complexity gate on `src` only.** `just complexity` fails any function above cyclomatic complexity 15 in files under a `src/` directory. Tests, scripts and tooling are outside that gate, though Clippy, ESLint and Ruff still apply their own rules there. Refactor instead of raising the limit or adding exclusions.

Existing code predates the first three rules: it uses runtime `sqlx::query` throughout and often discards error causes. Apply the rules to code you write or touch; do not rewrite unrelated code in the same change.

## Decisions

A change that contradicts an accepted decision needs a maintainer's agreement first: open an issue describing it before you start. Once agreed, amend the decision's section in its area document and record what it replaced under **What changed**, as the [decision index](docs/adr/README.md) describes.

## License

Contributions are accepted under the [Apache License 2.0](LICENSE).
