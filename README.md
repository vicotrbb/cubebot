<p align="center">
  <a href="https://cubebot.io"><img src="site/public/favicon.svg" alt="Cubebot" width="96"></a>
</p>
<h1 align="center">Cubebot</h1>
<p align="center"><strong>Persistent AI agents on infrastructure you control.</strong></p>
<p align="center">
  <a href="https://github.com/vicotrbb/cubebot/releases/latest"><img src="https://img.shields.io/github/v/release/vicotrbb/cubebot?color=F26A1B" alt="Latest release"></a>
  <a href="https://github.com/vicotrbb/cubebot/actions/workflows/ci.yml"><img src="https://github.com/vicotrbb/cubebot/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
  <a href="LICENSE"><img src="https://img.shields.io/github/license/vicotrbb/cubebot?color=F26A1B" alt="License"></a>
  <a href="https://github.com/vicotrbb/cubebot/stargazers"><img src="https://img.shields.io/github/stars/vicotrbb/cubebot?style=flat&color=F26A1B" alt="GitHub stars"></a>
</p>
<p align="center">
  <a href="https://cubebot.io">Website</a> ·
  <a href="https://cubebot.io/docs/install/">Install guide</a> ·
  <a href="https://cubebot.io/docs/features/">Feature tour</a> ·
  <a href="https://cubebot.io/integrations/">Integrations</a> ·
  <a href="https://cubebot.io/changelog/">Changelog</a>
</p>

Cubebot is a self-hosted platform for a team of AI agents that live with you. Each agent has its own name, memory, workspace and computer. You work with them in a web console and installable app that feels like a chat workspace. Agents keep what they learn across restarts and upgrades, and they only reach the tools, accounts and data you grant them.

<p align="center">
  <img src="docs/images/console.webp" alt="The Cubebot console: Tasks, Home, an agent chat, an agent's desktop, Calendar, Skills and Platform settings" width="100%">
</p>
<p align="center"><sub>Tasks · Home · Chat · Desktop · Calendar · Skills · Platform</sub></p>

## Why Cubebot

Most agent tools hand you a session on someone else's servers. It forgets when it ends, and it runs where you cannot look. Cubebot is built the other way round.

- **Agents are residents, not sessions.** Each one keeps a single conversation, memory and workspace for its whole life, and tidies that memory while it is idle.
- **Every agent gets a real computer.** A KVM virtual machine booted by Cubebot's own monitor, or a container where KVM is missing, with a desktop you can watch and take over. The console always says which of the two an agent has.
- **It runs on your hardware, with your keys.** One command installs it on a laptop, a server or a Kubernetes cluster. You pick the models, grant each account, approve what is sensitive and can read everything an agent did. The code is Apache-2.0.

## What you get

- **Agents that last.** One permanent conversation, one memory and one workspace per agent, kept across restarts, upgrades and moves. Idle agents sleep, then "dream" to tidy their memory and grow a personality, and you can see what changed. They leave themselves wakes to pick work back up later.
- **A computer for every agent.** A terminal, a browser and a full desktop in the agent's own sandbox. Watch it live, take the mouse and keyboard, and hand it back.
- **Rooms, teams and tasks.** Talk to one agent, mention several in a room and one leads the run, or group them into teams with an org chart. Describe an outcome in Tasks and the orchestrator splits the work across the right agents. Agents can ask to create agents, rooms and teams, and wait for your approval.
- **Meetings and voice.** Video meetings with people and agents: they listen, answer when addressed, share their desktop and follow up from the transcript afterwards. Or call one agent from the console and talk.
- **Apps.** Ask for a tool and an agent builds a real web app, served from its workspace, with live data from its connections. It opens in the console and on your phone.
- **Calendar and routines.** Routines run on a schedule, on demand, from a webhook or on an account event such as new mail. Every run sits on one calendar beside your own Google, Microsoft 365 and CalDAV events.
- **Skills and a knowledge base.** Reusable procedures with revisions that any person, agent or dream can write, plus a shared wiki and files.
- **Any model.** Anthropic, OpenAI, Google Gemini, xAI Grok, OpenRouter, MiniMax, or your own Ollama, vLLM or other OpenAI-compatible server, with a model and reasoning effort per agent. ChatGPT and SuperGrok plans can sign in instead of an API key.
- **Native connectors.** 45 of them, including GitHub, GitLab, Google, Microsoft 365, Slack, Notion, Linear, Devin, Jira, Home Assistant, Proxmox and Prometheus, plus any MCP server.
- **A console that tells you what needs you.** Questions, approvals and logins come first in Activity and as push notifications in the installable app. Every reply has a trace of each model and tool call with its time and cost.
- **Your own observability.** OpenTelemetry traces, metrics and logs pushed to your collector, with every agent run as a trace of its model and tool calls, and a Prometheus endpoint. Cubebot stores none of it.
- **Your own accounts.** Everyone connects their own accounts, MCP servers and vault, and chooses which of the agents they manage use them. Administrators share others with everyone.
- **Private by default.** Administrators see every agent's status and cost and can stop it, but not its chats, memory, files or desktop unless it is shared with them. Auditors, whom only the owner appoints, read everything. Whoever runs the server can still reach its database and backups.
- **You stay in control.** Grants per agent and connection, approvals for sensitive actions, a vault whose passwords the model never sees and whose API keys apps use without holding them, an audit log, roles and groups, two-factor sign-in, single sign-on with OpenID Connect, daily and monthly budgets per agent, a watchdog that reports odd behavior, and backups to S3.

The [feature tour](https://cubebot.io/docs/features/) lists everything that runs today and what does not yet.

## Install

You need Linux or macOS with Docker (Compose 2.23 or later).

```sh
curl -fsSL https://cubebot.io/install.sh | bash
```

The installer asks four questions. Each has a sensible default, so pressing Enter four times works.

| Question          | Choices                                                                                                                                                                                                        |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Where agents run  | `kvm`: a virtual machine per agent, the strongest isolation (x86_64 Linux with `/dev/kvm`). `container`: a plain container per agent, a weaker boundary that runs anywhere, including macOS. `off`: no agents. |
| How you reach it  | This machine at <http://localhost:3000>, or your own domain on ports 80 and 443 with an automatic certificate. The domain must already point at this machine.                                                  |
| Install directory | `~/.cubebot` by default. Running the installer again updates it and keeps your settings.                                                                                                                       |
| Administrator     | Create it now in the terminal, or let the first person who opens the console claim it. With a public domain, create it now.                                                                                    |

### Your first five minutes

1. Open the address the installer printed and sign in as the administrator.
2. Open **Settings › AI providers**. Paste a key and pick a model, or sign in with a ChatGPT plan.
3. Press **+** beside **Agents** and choose **New agent**. Give it a name and instructions. It starts right away and sleeps while it has no work.
4. Give it real work, for example: _"Find the three most popular open-source KVM monitors, compare them in a short table and save it as a file."_ Open **Desktop** to watch its computer while it works, or **Call** to talk to it.
5. Connect an account under **Settings › Connections**, create a second agent, then describe a bigger outcome in **Tasks** and watch the orchestrator split it between them.

### Manage the installation

The installer leaves a `cubebot` command in the install directory:

```sh
~/.cubebot/cubebot up          # start
~/.cubebot/cubebot down        # stop, keeping your data
~/.cubebot/cubebot update      # move to the latest release, or name one: update v0.4.2
~/.cubebot/cubebot logs -f     # follow the logs
~/.cubebot/cubebot admin       # create the administrator if nobody has yet
~/.cubebot/cubebot uninstall   # remove everything this installation created, data included
```

> [!WARNING]
> The orchestrator starts agents through the host's Docker socket, which gives it root on that machine. Install Cubebot only where you would grant that.

<details>
<summary>Unattended installs</summary>

Every question has a variable, and a question whose variable is set is not asked:

| Variable                                                | Meaning                                       |
| ------------------------------------------------------- | --------------------------------------------- |
| `CUBEBOT_RUNTIME`                                       | `kvm`, `container` or `off`                   |
| `CUBEBOT_ACCESS`, `CUBEBOT_DOMAIN`                      | `local`, or `domain` with the domain to serve |
| `CUBEBOT_HOME`                                          | Install directory                             |
| `CUBEBOT_ADMIN`                                         | `now` or `console`                            |
| `CUBEBOT_BOOTSTRAP_LOGIN`, `CUBEBOT_BOOTSTRAP_PASSWORD` | The administrator, with `CUBEBOT_ADMIN=now`   |
| `CUBEBOT_PORT`                                          | Local port, 3000 by default                   |
| `CUBEBOT_VERSION`                                       | A release tag instead of the latest           |
| `CUBEBOT_YES=1`                                         | Take every default without asking             |
| `NO_COLOR`                                              | Plain output                                  |

</details>

### On Kubernetes

Each release publishes a Helm chart. One installation lives in one namespace, behind your ingress controller or Gateway:

```sh
kubectl create namespace cubebot
kubectl label namespace cubebot pod-security.kubernetes.io/enforce=baseline   # privileged for kvm
kubectl -n cubebot create secret generic cubebot-admin --from-literal=password="$(openssl rand -base64 24)"
helm install cubebot oci://ghcr.io/vicotrbb/charts/cubebot --namespace cubebot --values my-values.yaml
```

```yaml
# my-values.yaml
publicOrigin: https://cubebot.example.com
admin: { login: admin, existingSecret: cubebot-admin }
ingress: { host: cubebot.example.com, tlsSecret: cubebot-tls }
```

Agents run as containers by default. Set `sandbox.runtime: kvm` to give each agent a virtual machine, which needs nodes with `/dev/kvm`. [`deploy/README.md`](deploy/README.md) covers ingress, TLS, Argo CD and backups, and [`values.yaml`](deploy/chart/values.yaml) documents every setting.

## Develop

```sh
just bootstrap   # install the locked dependencies and the complexity checker
just check       # formatting, lint, complexity gate, tests and builds
just dev-api     # the API; run `just dev-web` in a second terminal, then open http://localhost:3000
```

[CONTRIBUTING.md](CONTRIBUTING.md) has the toolchain, the full development loop, the repository layout and the code rules.

## Star history

<a href="https://www.star-history.com/#vicotrbb/cubebot&type=date&legend=top-left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=vicotrbb/cubebot&type=Date&theme=dark">
    <img src="https://api.star-history.com/svg?repos=vicotrbb/cubebot&type=Date" alt="Star history of vicotrbb/cubebot" width="640">
  </picture>
</a>

## Learn more

- [Manifesto](MANIFESTO.md): why Cubebot exists
- [Architecture](ARCHITECTURE.md) and [decisions](docs/adr/README.md): how it fits together
- [Operator and API reference](docs/reference.md)
- [Contributing](CONTRIBUTING.md), [code of conduct](CODE_OF_CONDUCT.md) and [security policy](SECURITY.md)

Cubebot is licensed under [Apache-2.0](LICENSE).
