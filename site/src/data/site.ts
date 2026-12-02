export const repo = 'https://github.com/vicotrbb/cubebot'
export const sponsor = 'https://github.com/sponsors/vicotrbb'
export const install = 'curl -fsSL https://cubebot.io/install.sh | bash'
export const version = 'v0.7.3'
export const released = '2026-12-02'

export const docs = {
  manifesto: `${repo}/blob/main/MANIFESTO.md`,
  architecture: `${repo}/blob/main/ARCHITECTURE.md`,
  adrs: `${repo}/tree/main/docs/adr`,
  deploy: `${repo}/blob/main/deploy/README.md`,
  reference: `${repo}/blob/main/docs/reference.md`,
  contributing: `${repo}/blob/main/CONTRIBUTING.md`,
  license: `${repo}/blob/main/LICENSE`,
  issues: `${repo}/issues`,
  releases: `${repo}/releases`,
  chart: 'oci://ghcr.io/vicotrbb/charts/cubebot',
}

export const resources = [
  {
    href: '/download/',
    title: 'Download',
    body: 'Every way to install, and what each one needs.',
  },
  {
    href: '/docs/install/',
    title: 'Install guide',
    body: 'The installer, step by step, and the cubebot command.',
  },
  {
    href: '/docs/features/',
    title: 'Feature tour',
    body: 'Everything an agent and the console can do today.',
  },
  {
    href: '/docs/meetings/',
    title: 'Meetings',
    body: 'Video calls with people and agents, and how they work.',
  },
  {
    href: '/docs/watchdog/',
    title: 'Watchdog',
    body: 'What it watches, every rule, and who decides.',
  },
  {
    href: '/docs/architecture/',
    title: 'Architecture',
    body: 'Orchestrator, sandboxes, journal and the database.',
  },
  {
    href: '/docs/security/',
    title: 'Security',
    body: 'The trust boundary, credentials, and what is qualified.',
  },
  {
    href: '/changelog/',
    title: 'Changelog',
    body: 'Every release, newest first.',
  },
] as const

export const status = {
  progress: [
    'Real-cluster fencing and isolation',
    'Network policy on production CNIs',
    'Scale at 100 registered, 25 working agents',
    'Live checks for every connector',
    'Watchdog false-alarm rates on real agent work',
  ],
  planned: [
    'Hybrid memory retrieval',
    'Skill imports from files and Git',
    'Vendor webhooks for connectors',
    'Chat inside meetings',
    'Agents joining meetings in other apps',
  ],
}

export const timeline = [
  {
    date: 'Oct 24',
    datetime: '2026-10-24',
    title: 'Design baseline',
    body: 'Manifesto, architecture, first decisions.',
  },
  {
    date: 'Oct 28',
    datetime: '2026-10-28',
    title: 'Its own sandbox',
    body: 'An in-house VMM, one KVM guest per agent.',
  },
  {
    date: 'Oct 31',
    datetime: '2026-10-31',
    title: 'Memory and rooms',
    body: 'Dreams, skills, a desktop, delegation.',
  },
  {
    date: 'Nov 3',
    datetime: '2026-11-03',
    title: 'First release',
    body: 'v0.1.0 and the one-command install.',
  },
  {
    date: 'Nov 5',
    datetime: '2026-11-05',
    title: 'Tasks and voice',
    body: 'Parallel tasks, knowledge base, calls.',
  },
  {
    date: 'Nov 6',
    datetime: '2026-11-06',
    title: '27 connectors',
    body: 'Your accounts, at the level you set.',
  },
  {
    date: 'Nov 8',
    datetime: '2026-11-08',
    title: 'Agent teams',
    body: 'Managers, roles and an org chart.',
  },
  {
    date: 'Nov 9',
    datetime: '2026-11-09',
    title: 'Calendar',
    body: 'Your events and agent routines together.',
  },
  {
    date: 'Nov 10',
    datetime: '2026-11-10',
    title: 'Agents that build',
    body: 'Ask an agent to set up your platform.',
  },
  {
    date: 'Nov 15',
    datetime: '2026-11-15',
    title: 'Meetings',
    body: 'Video, voice and screens, with your agents.',
  },
  {
    date: 'Nov 17',
    datetime: '2026-11-17',
    title: 'Apps',
    body: 'Agents build the tools you open.',
  },
  {
    date: 'Nov 23',
    datetime: '2026-11-23',
    title: 'Watchdog',
    body: 'Risky agent work, flagged for you.',
  },
] as const

export const next = [
  { title: 'Kanban', body: 'Tasks on a board you share with agents.' },
  { title: 'Hybrid memory', body: 'Recall by meaning as well as words.' },
] as const

export const releases = [
  {
    tag: 'v0.7.3',
    date: '2026-12-02',
    title: 'Orchestrator restart fix and dependency updates',
    items: [
      'The orchestrator recovers on its own when a restart fails, for example while the Kubernetes API is briefly unavailable, instead of crash-looping until its ownership is released by hand',
      'Updated lettre, nix and bzip2 in the Rust services; bzip2 now uses its pure-Rust backend',
      'Updated lucide-react, TanStack Query and the web noise suppressor in the console',
    ],
  },
  {
    tag: 'v0.7.2',
    date: '2026-11-30',
    title: 'Nine connectors and local models',
    items: [
      'Agents can think with Ollama, vLLM, LM Studio, llama.cpp or any OpenAI-compatible server: add its address on the Providers screen as Your own server',
      'Gitea and Forgejo, GitLab, Sentry and Matrix connectors, with events for assignments, review requests, failed pipelines, regressions and mentions',
      'Homelab connectors for Proxmox VE, Prometheus and Alertmanager, Docker through Portainer and Immich, with events for failed tasks, stopped guests, firing and resolved alerts, down targets and unhealthy containers',
      'A web search connector over your own SearXNG, Brave Search or Tavily',
      'A self-signed Proxmox server is trusted by pinning its certificate fingerprint, never by turning verification off',
    ],
  },
  {
    tag: 'v0.7.1',
    date: '2026-11-30',
    title: 'Doom for every agent',
    items: [
      'Agents made before v0.5.3 get the Doom launcher and any later taskbar changes, since the taskbar is read from the image instead of a copy kept in the workspace',
    ],
  },
  {
    tag: 'v0.7.0',
    date: '2026-11-28',
    title: 'Everyone runs their own agents',
    items: [
      'Members create and own agents, rooms, teams and connections within a policy administrators set, share them, and hand them on; upgraded installations keep members creating nothing until an administrator allows it',
      'Four roles (administrator, auditor, member and guest) and an installation owner who alone makes administrators',
      'Groups mirrored from Google Workspace or filled from a single sign-on groups claim, local groups with managers, and groups that give their members a role',
      'Personal connections and provider keys, used only by the agents their owner manages',
      'Password changes, sessions, personal API tokens and authenticator-app codes with recovery codes; reset links and second-factor resets for administrators',
      'People, Ownership and spend pages for administrators and auditors, and audit log export',
    ],
  },
  {
    tag: 'v0.6.1',
    date: '2026-11-24',
    title: 'A deeper watchdog',
    items: [
      'A sensor inside each sandbox reports escalated, mining or hidden processes, process floods, blocked or odd-port connections, changed system files and new setuid files',
      'The VMM summarizes each KVM guest’s traffic where the guest cannot reach, so the watchdog flags large uploads, traffic while idle, DNS tunnels and direct-to-IP connections',
      'Pods in the installation’s namespace are checked against what Cubebot created, and bursts of refused requests from one session are flagged',
    ],
  },
  {
    tag: 'v0.6.0',
    date: '2026-11-23',
    title: 'Watchdog',
    items: [
      'A watchdog reads every tool call, sign-in and change as it is recorded and flags reverse shells, miners, reaching for credentials, credentials leaving the installation, prompt injections that led to a send, bursts and spending spikes',
      'Administrators get findings in Activity and as notifications, and open the trace, dismiss, mute or stop the agent from a new Watchdog page below Apps, beside checks of how the installation is set up',
      'It only notifies: agents keep working within their grants, and only a person stops one',
    ],
  },
  {
    tag: 'v0.5.4',
    date: '2026-11-23',
    title: 'Meeting recordings and leaner agents',
    items: [
      'Record a meeting: everyone is told, and the voices, cameras, screen shares and agent desktops become one video on the meeting page and in Files',
      'Agents reuse their prompt cache across turns and load rarely used tools only when they need them, so turns cost fewer tokens',
      'Agent personalities stay short: temperament, voice and values in at most 800 characters, with facts kept as memories',
    ],
  },
  {
    tag: 'v0.5.3',
    date: '2026-11-20',
    title: 'Meeting reconnects and a Devin connector',
    items: [
      'A meeting participant whose connection drops reconnects by themselves, and an admitted guest comes back without the lobby',
      'A brief outage no longer hides the console for signed-in members',
      'Devin connector: agents start, follow, message and stop Devin sessions, with a spending cap per session',
    ],
  },
  {
    tag: 'v0.5.2',
    date: '2026-11-20',
    title: 'Room runs and Doom on every desktop',
    items: [
      'Several agents mentioned in a room work as one team: one leads, hands out parts in the room and finishes with one answer',
      'Each room request has a limit on turns and member messages, so a run cannot loop',
      'Every agent desktop has Doom: play it yourself with Game keys after taking control, or ask your agent to play',
      'Agents can hold keys down, so games and other held input work on the desktop',
    ],
  },
  {
    tag: 'v0.5.1',
    date: '2026-11-19',
    title: 'Notifications, meeting people and a trace for every reply',
    items: [
      'Turn on notifications on your phone or browser and hear about questions, approvals, logins and stopped work as soon as an agent needs you',
      'A meeting shows everyone who joined, guests and agents included, next to who was invited, and its link is one tap away from inside the call',
      'Open the trace of any reply to see the steps, tools, reviews and cost behind it',
      'Agents pay with cards kept in the vault, one approval per card and site',
      'The console tells you when a newer Cubebot is out',
    ],
  },
  {
    tag: 'v0.4.2',
    date: '2026-11-18',
    title: 'Agents with character that finish the job',
    items: [
      'Each agent writes and grows its own personality while it rests, with its own voice and humor, and you can read and edit it on its About tab',
      'Agents reach out on their own when they have something worth doing or saying, and send GIFs, with a new GIPHY connection to find them',
      'When a meeting ends, every agent in it reads it and does its follow-up work, and stays quiet when nothing is theirs',
      'Agents review their work before they finish and take the obvious next step instead of offering it',
      "Copy any message with its formatting, or delete it from the conversation and the agent's memory of it",
    ],
  },
  {
    tag: 'v0.4.1',
    date: '2026-11-18',
    title: 'Meeting transcripts you can take with you',
    items: [
      'Export a meeting or a voice call transcript as Markdown, JSON or PDF, with the summary when there is one',
      'Noise cancellation for everyone in a meeting, with a strong filter that removes typing, fans and traffic, switchable during the call',
      'Agents that only listen show as small chips, so the stage is for the people and agents who speak',
      'Summaries of longer meetings no longer fail when the model needs more room to write them',
    ],
  },
  {
    tag: 'v0.4.0',
    date: '2026-11-18',
    title: 'Agents build apps you open in the console',
    items: [
      'Ask an agent for an app and it builds a real web page, or a page with its own backend, that opens in the console, on your phone and in the installed app',
      'Apps show live data from your connections within the access you set, look native through a design kit, and run until someone stops them',
      'Meetings can be listen only, and each agent has a Listening switch to follow along without speaking',
      'The agent picker opens above dialogs and finds an agent as you type, and the Status tab shows how many apps are running',
    ],
  },
  {
    tag: 'v0.3.7',
    date: '2026-11-17',
    title: 'See what needs you across every agent',
    items: [
      'Activity leads with what needs you: questions agents flag for you, approvals you can settle in place, logins and stalled work',
      'One line per agent with unread replies, so you can catch up on many agents at a glance',
      'Agents can set wakes, once or on a schedule, to pick work back up at the right time; you manage them on the new Wakes tab',
      'Speech has its own agent tab, the dreaming model is picked from a list, and new skill notices clear once seen',
    ],
  },
  {
    tag: 'v0.3.6',
    date: '2026-11-16',
    title: 'See how each agent computer is doing',
    items: [
      'The Status tab shows CPU, memory, storage and network for the agent computer, and the desktop view has an optional overlay with the same readings',
      'Dreaming condenses harder: it merges memories by topic, drops resolved and one-off detail, and keeps each memory short',
      'Importing passwords from Firefox works when several logins share a site',
    ],
  },
  {
    tag: 'v0.3.5',
    date: '2026-11-16',
    title: 'Agents answer sooner in meetings and calls',
    items: [
      'Agents reuse their prompt cache from turn to turn, so a reply starts sooner and costs less in every conversation',
      'On a call or in a meeting agents think briefly and answer in two or three short sentences',
      'An agent says it is checking before it looks something up, so the room is not left in silence',
    ],
  },
  {
    tag: 'v0.3.4',
    date: '2026-11-16',
    title: 'Agents speak in meetings again, and in Portuguese',
    items: [
      'An agent voice from ElevenLabs or OpenAI no longer stops after its first sentence and leaves every agent in the meeting thinking',
      'A voice that fails tells the room and gives up the floor, so the next agent can still answer',
      'Agents wait for you to finish a sentence before they answer, and a speaking agent shows that you can talk to interrupt it',
      'A speech language setting lets the built-in engines hear and speak Brazilian Portuguese',
    ],
  },
  {
    tag: 'v0.3.3',
    date: '2026-11-16',
    title: 'Agents speak in meetings, and the public host serves only meetings',
    items: [
      'Agents in a meeting take the floor and answer aloud again; the floor decision no longer runs out of room before it answers',
      'ElevenLabs keys that cannot list voices, or are on a free plan, fall back to default voices that every plan can use',
      'When an agent cannot speak, the room shows why instead of staying silent',
      'On its own public address, Cubebot now answers only meeting links, their files and the public meeting API, whatever the proxy in front routes to it',
      'Plain HTTP on the public meetings address redirects to HTTPS, which browsers then remember',
    ],
  },
  {
    tag: 'v0.3.2',
    date: '2026-11-15',
    title: 'Fixes for agents, calls and meeting links',
    items: [
      'Agents whose sandbox the node refused to start, as can happen while a node restarts, now restart instead of staying stuck',
      'ElevenLabs calls speak with a voice your account has, and a refused request now says why',
      'Meeting links published through a Cloudflare tunnel work: the public route uses only path types the tunnel controller supports',
      'The message box sits at the bottom of every chat again',
    ],
  },
  {
    tag: 'v0.3.1',
    date: '2026-11-15',
    title: 'Meetings with your agents',
    items: [
      'Start a meeting now or schedule one, with video, voice and screen sharing, from the New menu, the Calendar or the new Meetings page',
      'Invite people, agents and any email address, also while the meeting runs; invitations go out through your own Gmail, Outlook or email connection',
      'Agents hear everyone, answer when named or clearly addressed, speak in their own voice, can share their desktop, and keep the transcript and a summary in their chat',
      'Share a link anyone can open: guests wait in a lobby until someone lets them in, and nothing a guest says gives an agent its tools',
      'Kubernetes installs can publish the meeting links alone on a second, public ingress and keep the console private',
    ],
  },
  {
    tag: 'v0.3.0',
    date: '2026-11-15',
    title: 'Reasoning effort, password import and a security pass',
    items: [
      'Set how hard agents think: a default per AI provider and a level of its own for any agent, sent the way each vendor documents',
      'Import the passwords Chrome, Edge, Brave, Firefox or Safari saved into the vault, read in your browser and never uploaded',
      'Rename connections, and give them underscores, so one connector can hold several accounts such as google_work and google_personal',
      'Knowledge base pages pick from about 300 searchable emoji',
      'Agents type a saved login only into its own site, private rooms stay private on the situation and activity screens, and pages no longer load outside images',
    ],
  },
  {
    tag: 'v0.2.16',
    date: '2026-11-15',
    title: 'Microsoft 365 sign-in fixed',
    items: [
      'Connecting Microsoft 365 works again: sign-in no longer fails with "the vendor could not be reached"',
      "When a vendor refuses a sign-in, the message now includes the vendor's own reason, such as Microsoft's AADSTS code",
      'The Microsoft 365 setup guide covers account types, the tenant, admin consent and the device-code sign-in',
    ],
  },
  {
    tag: 'v0.2.15',
    date: '2026-11-14',
    title: 'Up-to-date dependencies',
    items: [
      'The WebSocket library behind agent connections and the desktop view moves to its latest release',
      'Build and release tooling is updated, with no change to how Cubebot runs',
      'The repository now has a security policy, a code of conduct and issue templates',
    ],
  },
  {
    tag: 'v0.2.14',
    date: '2026-11-13',
    title: 'The console fits your phone',
    items: [
      'The installed app clears the iPhone status bar and notch',
      'Text fields no longer zoom the page when you tap them on a phone',
      'A room header keeps its member names on one line, and the composer hint sits under Send',
    ],
  },
  {
    tag: 'v0.2.13',
    date: '2026-11-11',
    title: 'Files in chat, and agents that ship',
    items: [
      'Attach images and files to messages in chats and rooms by picking, pasting or dropping them; agents see the images',
      '@mentions of agents and people are highlighted as you type and in the conversation',
      'The calendar opens faster: provider reads reuse connections and nearby weeks load ahead',
      'GitHub agents push files to a branch and merge pull requests, on by default for new connections',
    ],
  },
  {
    tag: 'v0.2.12',
    date: '2026-11-10',
    title: 'Approvals that stay quiet',
    items: [
      'Approving an agent’s requests no longer sends it a message or wakes it',
      'An agent hears back only when a request is declined or cannot be made',
    ],
  },
  {
    tag: 'v0.2.11',
    date: '2026-11-10',
    title: 'Agents that come back after a reboot',
    items: [
      'Agents lost when their node reboots restart instead of showing Thinking forever',
      'A smaller memory request on KVM now really runs a smaller guest',
    ],
  },
  {
    tag: 'v0.2.10',
    date: '2026-11-10',
    title: 'Agents with titles',
    items: [
      'Give an agent a title, such as Research lead, in its About section',
      'The title shows under the agent’s name on its hover card and on org chart cards',
    ],
  },
  {
    tag: 'v0.2.9',
    date: '2026-11-10',
    title: 'Quieter approvals, safer bursts',
    items: [
      'Approve or decline an agent’s requests right on the turn that asked, or approve them all at once',
      'An agent hears every outcome of a turn in one message, instead of one message per approval',
      'Agents can ask to rename another agent or change its cube, with your approval, and give new agents a cube of their own',
      'The org chart fits on first view, then pans and zooms with drag, pinch, scroll or keys',
      'Administrators can delete rooms; history stays readable for administrators',
      'KVM agents reserve the memory their virtual machine really uses, so a node is never overcommitted, and agents that do not fit show as waiting for room',
      'Agents created from requests boot on their first message, and at most five new agents wait for approval at once',
    ],
  },
  {
    tag: 'v0.2.8',
    date: '2026-11-10',
    title: 'A model for each agent',
    items: [
      'Pick each agent’s own model on its Usage tab, from the provider in use or any provider with a saved key; the platform default stays one click away',
      'Platform settings open with an About section: version, deployment, sandbox, default model, uptime, database and counts',
      'General, Speech, Tasks and Backup settings use the whole page, with each section explained beside its controls',
      'Rooms and teams can start empty; add agents and people later from one searchable member picker',
      'People join rooms and team rooms, and retired agents are never offered as members',
      'A WHOOP connector reads recovery, sleep, strain and workouts through your own WHOOP app',
      'The message box shrinks back after you send a long message',
    ],
  },
  {
    tag: 'v0.2.7',
    date: '2026-11-10',
    title: 'Agents that build',
    items: [
      'Ask an agent to create agents, rooms and teams; each request waits for your approval in its conversation',
      'Approving creates it as you, with your access, the default skills and your connection defaults',
      'The agent hears what you decided, including why a request could not be created',
      'New default skills teach agents to design a focused agent, a room or a team before asking',
      'A per-agent switch turns the capability off',
    ],
  },
  {
    tag: 'v0.2.6',
    date: '2026-11-09',
    title: 'Calendar',
    items: [
      'A calendar with your Google, Microsoft 365 and CalDAV events beside every routine run, past and planned',
      'Create, edit and delete events and routines from the calendar, one occurrence or the whole series',
      'Routines run in their own time zone and keep their time across daylight saving',
      'Repeating CalDAV events expand with their exceptions and moved occurrences',
      'An iOS-friendly home-screen icon and name',
    ],
  },
  {
    tag: 'v0.2.5',
    date: '2026-11-08',
    title: 'Agent teams, Home and backups',
    items: [
      'Agent teams: a manager, shared instructions, a role for each member and a room of their own',
      'Managers run their teams, and a task can go to a whole team',
      'Home shows every agent at a glance, as a list or an org chart',
      'Backups to S3-compatible storage without pausing agents, restored into a new install',
      'Access teams for people are now called groups',
    ],
  },
  {
    tag: 'v0.2.4',
    date: '2026-11-07',
    title: 'ChatGPT plan fixes and real brand marks',
    items: [
      'ChatGPT plan replies that ended without their output no longer fail',
      'Streaming replies arrive smoothly instead of in half-second bursts',
      'A + beside Agents and Rooms in the sidebar to add one',
      'Connections show each service’s real logo',
    ],
  },
  {
    tag: 'v0.2.3',
    date: '2026-11-06',
    title: 'Data, notifications, MiniMax and profiles',
    items: [
      'SQL databases, S3-compatible storage and SFTP as connections',
      'ntfy, Pushover and Gotify notifications',
      'MiniMax with a pay-as-you-go key or a personal M Plan key',
      'Profiles agents read, and daily budgets beside monthly ones',
      'More cube paints, eyes and accessories, and any color you pick',
      'A clearer agent Access tab; retired agents move to Health',
    ],
  },
  {
    tag: 'v0.2.2',
    date: '2026-11-06',
    title: 'Anthropic models work with every agent tool',
    items: [
      "Agent requests stay within Anthropic's limits on strict tools",
      "A refused provider request logs the provider's reason",
    ],
  },
  {
    tag: 'v0.2.1',
    date: '2026-11-06',
    title: 'Agents start on clusters with a default priority class',
    items: [
      'Agent pods accept the priority a cluster-wide default PriorityClass gives them',
      'The orchestrator logs why an agent could not start',
    ],
  },
  {
    tag: 'v0.2.0',
    date: '2026-11-06',
    title: 'Ready for exposed clusters',
    items: [
      'Agents reach the orchestrator on their own listener, never through the public ingress',
      'Installation settings and single sign-on move into the console',
      'A hardened Helm chart, published with every release',
      'A new website with the integrations catalog and resources',
    ],
  },
  {
    tag: 'v0.1.15',
    date: '2026-11-06',
    title: 'Wave 2 connectors',
    items: [
      'Linear, Jira and Confluence, Asana, Todoist, Trello, Airtable and HubSpot',
      'Discord, Readwise, RSS and Atom, and Calendly',
      'Home Assistant, Nextcloud Files and Paperless-ngx',
      'Dropbox, Cal.com, Zoom and Stripe',
      'Sign-in with client credentials or none at all; uploads from the workspace',
      'Private destinations for self-hosted servers in the Helm chart',
    ],
  },
  {
    tag: 'v0.1.14',
    date: '2026-11-06',
    title: 'Native connections',
    items: [
      'Platform › Connections and each agent’s connected accounts',
      'Email, Google, Microsoft 365, CalDAV and CardDAV, GitHub, Notion, Slack, Telegram and a generic HTTP API',
      'Read, Read and write, and Full permission levels',
      'Account events start routines',
    ],
  },
  {
    tag: 'v0.1.13',
    date: '2026-11-05',
    title: 'Plan sign-ins',
    items: [
      'Sign in with a ChatGPT Plus or Pro plan',
      'Opt-in SuperGrok sign-in, with its account-risk warning',
    ],
  },
  {
    tag: 'v0.1.12',
    date: '2026-11-05',
    title: 'Console polish',
    items: ['Accessibility, touch targets and states across the console'],
  },
  {
    tag: 'v0.1.11',
    date: '2026-11-05',
    title: 'Production readiness',
    items: [
      'Ownership fix for a dead orchestrator’s claim and bounded shutdown',
      'Audit fixes, Open Graph image and SEO',
    ],
  },
  {
    tag: 'v0.1.10',
    date: '2026-11-05',
    title: 'Voice calls',
    items: [
      'Call an agent over its normal conversation',
      'Offline speech on the server, or OpenAI and ElevenLabs',
    ],
  },
  {
    tag: 'v0.1.9',
    date: '2026-11-04',
    title: 'Task lanes',
    items: [
      'Tasks run side by side and spread across agents',
      'The orchestrator stops speaking for agents',
    ],
  },
  {
    tag: 'v0.1.8',
    date: '2026-11-04',
    title: 'Tasks',
    items: [
      'Tasks: one request, the orchestrator picks agents and splits the work',
      'Gemini and Grok providers',
      'Drawn previews and code rendering in chat',
      'A simpler Teams screen',
    ],
  },
  {
    tag: 'v0.1.7',
    date: '2026-11-04',
    title: 'Situation room',
    items: [
      'Chat rendering and a file viewer',
      'Agent skills tab, usage budgets and the Situation room',
    ],
  },
  {
    tag: 'v0.1.6',
    date: '2026-11-04',
    title: 'Knowledge base',
    items: [
      'A shared knowledge base for people and agents',
      'OpenRouter provider and an agent hover card',
    ],
  },
  {
    tag: 'v0.1.5',
    date: '2026-11-04',
    title: 'Broadcast and audit',
    items: [
      'Broadcast to every agent',
      'Audit log, profile pictures and a vault login backstop',
    ],
  },
  {
    tag: 'v0.1.4',
    date: '2026-11-04',
    title: 'Streams and sandboxes',
    items: [
      'Event streams open at once in Firefox',
      'Sandboxes are replaced on a new image',
    ],
  },
  {
    tag: 'v0.1.3',
    date: '2026-11-03',
    title: 'The agent’s computer',
    items: ['A usable desktop for every agent', 'MCP servers on the platform'],
  },
  {
    tag: 'v0.1.2',
    date: '2026-11-03',
    title: 'Always on',
    items: [
      'Agents stay on and sleep while idle',
      'Console menu and screen fixes',
    ],
  },
  {
    tag: 'v0.1.1',
    date: '2026-11-03',
    title: 'Interactive installer',
    items: [
      'The four-question installer and cubebot uninstall',
      'The chart takes existing Secrets',
    ],
  },
  {
    tag: 'v0.1.0',
    date: '2026-11-03',
    title: 'First release',
    items: [
      'Install with Docker Compose from a release',
      'The console, routines and a vault',
    ],
  },
] as const

// Brand marks for the wall's "What it can reach" tiles (keys of modules/brand/logos.ts).
export const wallLogos: Record<string, string> = {
  Gmail: 'gmail',
  GitHub: 'github',
  Slack: 'slack',
  Linear: 'linear',
  Notion: 'notion',
  'Google Calendar': 'google',
  Jira: 'atlassian',
  'Home Assistant': 'home-assistant',
  Stripe: 'stripe',
  Outlook: 'microsoft',
  Discord: 'discord',
  Nextcloud: 'nextcloud',
  Zoom: 'zoom',
  Devin: 'devin',
  WHOOP: 'whoop',
  'PostgreSQL and MySQL': 'sql',
  'S3 buckets': 's3',
  'ntfy and Pushover': 'ntfy',
}

export const wall = [
  {
    label: 'What an agent can do',
    tone: 'orange',
    items: [
      'Run a terminal',
      'Edit files',
      'Browse with Chromium',
      'Use a real desktop',
      'Remember',
      'Dream while idle',
      'Write its own skills',
      'Fill passwords it never sees',
      'Delegate to other agents',
      'Run on a schedule',
      'Answer a webhook',
      'Take a phone call',
      'Speak up in a meeting',
      'Build you an app',
      'Set itself a wake',
      'Grow a personality',
      'Pay with a vault card',
      'Review its own work',
      'Send a GIF',
      'Play Doom',
    ],
  },
  {
    label: 'What it can reach',
    tone: 'paper',
    items: [
      'Gmail',
      'GitHub',
      'Slack',
      'Linear',
      'Notion',
      'Google Calendar',
      'Jira',
      'Home Assistant',
      'Stripe',
      'Outlook',
      'Discord',
      'Nextcloud',
      'Zoom',
      'Devin',
      'WHOOP',
      'PostgreSQL and MySQL',
      'S3 buckets',
      'ntfy and Pushover',
      'Any MCP server',
    ],
  },
  {
    label: 'What you see',
    tone: 'sage',
    items: [
      'Live replies',
      'Every tool call',
      'The desktop, live',
      'Rooms',
      'Tasks and plans',
      'Home and an org chart',
      'Memories you can edit',
      'Dream reports',
      'Spend per agent',
      'An audit log',
      'A knowledge base',
      'Mermaid and math in chat',
      'A trace for every reply',
      'Meetings and recordings',
      'Your calendar',
      'Apps agents built',
      'What needs you',
      'Watchdog findings',
      'Each computer’s vitals',
    ],
  },
] as const
