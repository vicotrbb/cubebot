# Cubebot engineering rules

Read `ARCHITECTURE.md` and the relevant accepted decisions in `docs/adr` before changing behavior. Code rules are in `CONTRIBUTING.md`.

- Keep backend, agent runtime, and tool executor in Rust. The frontend uses TanStack Start, React, TypeScript, Bun, and Vite.
- Applications live in `apps/orchestrator`, `apps/agent`, `apps/sandbox`, and `apps/web`. The agent runs its tools in its own process; there is no separate tool runner.
- `apps/sandbox` (`cubebot-sandbox`) owns the VMM ([In-house VMM as the agent sandbox](docs/adr/sandbox.md#in-house-vmm-as-the-agent-sandbox)): KVM through `libc` and `nix` ioctls, no VMM crates. It is the only crate that may use `unsafe`, and only for KVM, guest memory and the tap device ioctl. A `kvm` sandbox is a KVM guest; the `container` runtime runs the agent image directly. The runtime is always declared and never reported stronger than it is.
- Keep app-specific behavior inside its app's modules. Only genuinely shared code belongs under `modules/`: communication contracts in `protocol`, provider adapters in `providers`, and connectors in `connectors` ([Native connectors](docs/adr/identity.md#native-connectors)). Shared modules never depend on apps.
- Keep orchestrator rules in cohesive modules; do not add a service or crate per table. Agents never connect directly to PostgreSQL.
- Connectors and providers show their real, unmodified brand marks from `modules/brand/logos.ts`, never stand-in glyphs.
- Shared connections, MCP servers and vault items default to all eligible agents, with explicit-grant mode available for each ([Installation-wide connection access by default](docs/adr/identity.md#installation-wide-connection-access-by-default)). Personal ones reach only agents their owner manages and has chosen, checked when granted and at every use; being an administrator does not count ([Personal connections, MCP servers and vault items](docs/adr/identity.md#personal-connections-mcp-servers-and-vault-items)).
- Administrators read nobody's private content: content access comes only from `effective_human_grants`, and running an agent (status, cost, budget, stop) from `may_operate`. A new route that returns what people or agents wrote needs a grant check and a case in `apps/orchestrator/tests/administrators.rs` ([Administrator content access](docs/adr/identity.md#administrator-content-access)).
- Every function in a `src/` directory must have cyclomatic complexity <= 15. Tests, scripts and tooling are outside the gate. Refactor responsibilities instead of suppressing the gate or raising its threshold.
- `just check` is the local and CI quality gate. `just smoke` verifies the built HTTP services. New source languages need a supported complexity checker before adding executable code.
- Do not add source exclusions for first-party code. Dependencies, build products, and the exact generated route-tree file are excluded; documentation examples are not executable source.
- Keep lockfiles current. Use meaningful behavior tests, and state which checks actually ran.
- Never treat a liveness response, successful build, or mock provider as proof of agent, security, recovery, or scale qualification.
