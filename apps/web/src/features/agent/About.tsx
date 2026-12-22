import { useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { Link } from '@tanstack/react-router'
import { api, ApiError, failure, ok } from '../../api/client'
import {
  admin,
  type DefinitionRevision,
  type LifecycleAction,
} from '../../api/admin'
import { can, type AgentSummary } from '../../api/types'
import { keys, useInstallation } from '../../app/queries'
import { moodOf, type Avatar } from '../../components/Cube'
import {
  Alert,
  confirmAction,
  Field,
  Status,
  Switch,
} from '../../components/primitives'
import { Markdown } from '../chat/Markdown'
import { useDescribedModel, useModelListing } from './AgentModel'
import { AvatarBuilder } from './AvatarBuilder'
import { Personality } from './Personality'
import './about.css'

export function About({ agent }: { agent: AgentSummary }) {
  const client = useQueryClient()
  const refresh = () => client.invalidateQueries({ queryKey: keys.agents })
  if (!can(agent, 'agent_manage'))
    return (
      <section className="panel__section">
        <h2>Instructions</h2>
        <p className="panel__lead">
          The agent reads these at the start of every turn. Only people who
          manage it change them.
        </p>
        <Markdown text={agent.instructions ?? ''} />
      </section>
    )
  return (
    <>
      <Identity agent={agent} onSaved={refresh} />
      <Personality agent={agent} />
      <Instructions agent={agent} onSaved={refresh} />
      <Behaviour agent={agent} onSaved={refresh} />
      <Capabilities agent={agent} onSaved={refresh} />
      <Lifecycle agent={agent} onChanged={refresh} />
      <Tools agentId={agent.id} />
    </>
  )
}

function definition(agent: AgentSummary) {
  return {
    expected_revision: agent.revision,
    name: agent.name,
    instructions: agent.instructions ?? '',
    idle_policy: agent.idle_policy,
    idle_delay_seconds: agent.idle_delay_seconds,
    dreaming_model: agent.dreaming_model ?? null,
    task_lanes: agent.task_lanes,
  }
}

function useSave(onSaved: () => Promise<unknown>) {
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const [busy, setBusy] = useState(false)
  async function save(action: () => Promise<unknown>, done = 'Saved.') {
    setBusy(true)
    setError('')
    setNotice('')
    try {
      await action()
      await onSaved()
      setNotice(done)
    } catch (error) {
      setError(failure(error))
    } finally {
      setBusy(false)
    }
  }
  return { save, error, notice, busy }
}

function Identity({
  agent,
  onSaved,
}: {
  agent: AgentSummary
  onSaved: () => Promise<unknown>
}) {
  const { save, error, notice, busy } = useSave(onSaved)
  const [name, setName] = useState(agent.name)
  const [title, setTitle] = useState(agent.title)
  const [avatar, setAvatar] = useState<Avatar>(agent.avatar)
  const changed =
    name !== agent.name ||
    title.trim() !== agent.title ||
    JSON.stringify(avatar) !== JSON.stringify(agent.avatar)
  return (
    <section className="panel__section">
      <h2>About</h2>
      <form
        className="form"
        onSubmit={(event) => {
          event.preventDefault()
          void save(() =>
            admin.setAvatar(
              agent.id,
              { ...definition(agent), name, title },
              avatar,
            ),
          )
        }}
      >
        <AvatarBuilder
          value={avatar}
          mood={moodOf(agent)}
          onChange={setAvatar}
        />
        <Field label="Name">
          <input
            value={name}
            onChange={(event) => setName(event.target.value)}
            required
            maxLength={255}
          />
        </Field>
        <Field label="Title" hint="Shown on its cards">
          <input
            value={title}
            onChange={(event) => setTitle(event.target.value)}
            maxLength={64}
            placeholder="Research lead"
          />
        </Field>
        <Wallpaper agent={agent} />
        <Alert>{error}</Alert>
        <Status>{notice}</Status>
        <div className="actions">
          <button
            className="btn btn--primary btn--sm"
            disabled={busy || !changed}
          >
            {busy ? 'Saving…' : 'Save'}
          </button>
        </div>
      </form>
    </section>
  )
}

function Wallpaper({ agent }: { agent: AgentSummary }) {
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const [busy, setBusy] = useState(false)
  async function set(file: File | null) {
    setError('')
    setNotice('')
    if (file && file.size > 4 * 1024 * 1024)
      return setError('Choose an image of at most 4 MiB.')
    setBusy(true)
    try {
      const response = await fetch(`/api/agents/${agent.id}/wallpaper`, {
        method: file ? 'PUT' : 'DELETE',
        body: file,
        credentials: 'same-origin',
      })
      if (!response.ok) throw new ApiError(response.status)
      setNotice(file ? 'Wallpaper set.' : 'Wallpaper reset to the default.')
    } catch (error) {
      setError(failure(error))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Field label="Desktop wallpaper" hint="JPEG or PNG, up to 4 MiB">
      <div className="actions">
        <label className="btn btn--sm">
          Choose image
          <input
            type="file"
            accept="image/jpeg,image/png"
            disabled={busy}
            className="sr-only"
            onChange={(event) => {
              const file = event.currentTarget.files?.[0]
              event.currentTarget.value = ''
              if (file) void set(file)
            }}
          />
        </label>
        <button
          type="button"
          className="link-btn small"
          disabled={busy}
          onClick={() => void set(null)}
        >
          Reset
        </button>
      </div>
      <Alert>{error}</Alert>
      <Status>{notice}</Status>
    </Field>
  )
}

function Instructions({
  agent,
  onSaved,
}: {
  agent: AgentSummary
  onSaved: () => Promise<unknown>
}) {
  const { save, error, notice, busy } = useSave(onSaved)
  const [text, setText] = useState(agent.instructions ?? '')
  const [revisions, setRevisions] = useState<DefinitionRevision[] | null>(null)
  const [viewing, setViewing] = useState<DefinitionRevision | null>(null)
  return (
    <section className="panel__section">
      <h2>Instructions</h2>
      <p className="panel__lead">
        The agent reads these at the start of every turn. Revision{' '}
        {agent.instructions_revision}.
      </p>
      <form
        className="form"
        onSubmit={(event) => {
          event.preventDefault()
          void save(() =>
            ok(
              api.POST('/api/agents/{id}/definition', {
                params: { path: { id: agent.id } },
                body: {
                  request_id: crypto.randomUUID(),
                  ...definition(agent),
                  instructions: text,
                },
              }),
            ),
          )
        }}
      >
        <Field label="Instructions">
          <textarea
            value={text}
            rows={10}
            maxLength={65536}
            onChange={(event) => setText(event.target.value)}
          />
        </Field>
        <Alert>{error}</Alert>
        <Status>{notice}</Status>
        <div className="actions">
          <button
            className="btn btn--primary btn--sm"
            disabled={busy || text === (agent.instructions ?? '')}
          >
            {busy ? 'Saving…' : 'Save instructions'}
          </button>
          <button
            type="button"
            className="link-btn small"
            onClick={() =>
              void admin
                .agentRevisions(agent.id)
                .then((list) => setRevisions([...list].reverse()))
                .catch(() => setRevisions([]))
            }
          >
            History
          </button>
        </div>
      </form>
      {revisions && (
        <ul className="list">
          {revisions.length === 0 && (
            <li className="small faint">No earlier revisions.</li>
          )}
          {revisions.map((revision) => (
            <li key={revision.revision}>
              <div className="title small">
                Revision {revision.revision}
                <span className="faint" style={{ fontWeight: 400 }}>
                  · instructions rev {revision.instructions_revision} ·{' '}
                  {revision.name}
                </span>
                <button
                  type="button"
                  className="link-btn small"
                  onClick={() =>
                    setViewing(viewing === revision ? null : revision)
                  }
                >
                  {viewing === revision ? 'Hide' : 'Show'}
                </button>
              </div>
              {viewing === revision && (
                <pre className="small">{revision.instructions}</pre>
              )}
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

function Behaviour({
  agent,
  onSaved,
}: {
  agent: AgentSummary
  onSaved: () => Promise<unknown>
}) {
  const { save, error, notice, busy } = useSave(onSaved)
  return (
    <section className="panel__section">
      <h2>Behaviour</h2>
      <form
        className="form"
        onSubmit={(event) => {
          event.preventDefault()
          const data = new FormData(event.currentTarget)
          void save(() =>
            ok(
              api.POST('/api/agents/{id}/definition', {
                params: { path: { id: agent.id } },
                body: {
                  request_id: crypto.randomUUID(),
                  ...definition(agent),
                  idle_delay_seconds: Number(data.get('idle_minutes')) * 60,
                  dreaming_model:
                    String(data.get('dreaming_model')).trim() || null,
                  task_lanes: Number(data.get('task_lanes')),
                },
              }),
            ),
          )
        }}
      >
        <Field
          label="Idle minutes before sleeping"
          hint="It dreams while it sleeps"
        >
          <input
            name="idle_minutes"
            type="number"
            required
            min={1}
            max={1440}
            defaultValue={Math.round(agent.idle_delay_seconds / 60)}
          />
        </Field>
        <Field label="Delegated tasks at once" hint="1 to 4 task lanes">
          <input
            name="task_lanes"
            type="number"
            required
            min={1}
            max={4}
            defaultValue={agent.task_lanes}
          />
        </Field>
        <DreamingModel agent={agent} />
        <Alert>{error}</Alert>
        <Status>{notice}</Status>
        <div className="actions">
          <button className="btn btn--primary btn--sm" disabled={busy}>
            {busy ? 'Saving…' : 'Save behaviour'}
          </button>
        </div>
      </form>
    </section>
  )
}

function DreamingModel({ agent }: { agent: AgentSummary }) {
  const described = useDescribedModel(agent.id)
  const thinking = described.data?.chosen ?? described.data?.default ?? null
  const listing = useModelListing(agent.id, thinking?.provider ?? null)
  const saved = agent.dreaming_model ?? ''
  const [value, setValue] = useState(saved)
  if (described.isPending || listing.isLoading)
    return (
      <Field label="Dreaming model">
        <select disabled aria-busy="true">
          <option>Loading models…</option>
        </select>
      </Field>
    )
  if (!listing.data)
    return (
      <Field label="Dreaming model" hint="Empty uses its own model">
        <input
          name="dreaming_model"
          maxLength={200}
          value={value}
          placeholder="A model ID its provider can use"
          onChange={(event) => setValue(event.target.value)}
        />
      </Field>
    )
  const ids = listing.data.map((choice) => choice.id)
  return (
    <Field label="Dreaming model" hint="Runs while it sleeps">
      <select
        name="dreaming_model"
        value={value}
        onChange={(event) => setValue(event.target.value)}
      >
        <option value="">
          Same as its own model{thinking ? ` (${thinking.model})` : ''}
        </option>
        {saved && !ids.includes(saved) && (
          <option value={saved}>{saved}</option>
        )}
        {ids.map((id) => (
          <option key={id} value={id}>
            {id}
          </option>
        ))}
      </select>
    </Field>
  )
}

function Capabilities({
  agent,
  onSaved,
}: {
  agent: AgentSummary
  onSaved: () => Promise<unknown>
}) {
  const { save, error, busy } = useSave(onSaved)
  return (
    <section className="panel__section">
      <h2>Capabilities</h2>
      <div className="capability">
        <div>
          <p className="capability__name" id={`broadcast-${agent.id}`}>
            Broadcast to every agent
          </p>
          <p className="faint small">
            Lets {agent.name} post in the Broadcast channel, which reaches every
            agent at once. A broadcast never answers another broadcast.
          </p>
        </div>
        <Switch
          checked={agent.broadcast}
          label={`${agent.name} may broadcast to every agent`}
          disabled={busy || agent.desired_state === 'retired'}
          onChange={(broadcast) =>
            void save(() =>
              ok(
                api.POST('/api/agents/{id}/definition', {
                  params: { path: { id: agent.id } },
                  body: {
                    request_id: crypto.randomUUID(),
                    ...definition(agent),
                    broadcast,
                  },
                }),
              ),
            )
          }
        />
      </div>
      <div className="capability">
        <div>
          <p className="capability__name">Knowledge base</p>
          <p className="faint small">
            Lets {agent.name} search, read and write the wiki every person and
            agent shares. Off, it keeps nothing from there and cannot reach it.
          </p>
        </div>
        <Switch
          checked={agent.knowledge_base}
          label={`${agent.name} may use the knowledge base`}
          disabled={busy || agent.desired_state === 'retired'}
          onChange={(knowledge_base) =>
            void save(() =>
              ok(
                api.POST('/api/agents/{id}/definition', {
                  params: { path: { id: agent.id } },
                  body: {
                    request_id: crypto.randomUUID(),
                    ...definition(agent),
                    knowledge_base,
                  },
                }),
              ),
            )
          }
        />
      </div>
      <div className="capability">
        <div>
          <p className="capability__name">Create agents, rooms and teams</p>
          <p className="faint small">
            Lets {agent.name} ask to create agents, rooms and teams for you.
            Nothing is created until a person approves it in its conversation,
            and it is created as that person.
          </p>
        </div>
        <Switch
          checked={agent.creates}
          label={`${agent.name} may ask to create agents, rooms and teams`}
          disabled={busy || agent.desired_state === 'retired'}
          onChange={(creates) =>
            void save(() =>
              ok(
                api.POST('/api/agents/{id}/definition', {
                  params: { path: { id: agent.id } },
                  body: {
                    request_id: crypto.randomUUID(),
                    ...definition(agent),
                    creates,
                  },
                }),
              ),
            )
          }
        />
      </div>
      <Alert>{error}</Alert>
    </section>
  )
}

const held: Partial<Record<LifecycleAction, string>> = {
  start: 'running',
  stop: 'stopped',
}
const ACTIONS: { action: LifecycleAction; label: string; danger?: boolean }[] =
  [
    { action: 'start', label: 'Start' },
    { action: 'stop', label: 'Stop' },
    { action: 'restart', label: 'Restart' },
    { action: 'retire', label: 'Retire', danger: true },
  ]

export function Lifecycle({
  agent,
  onChanged,
}: {
  agent: AgentSummary
  onChanged: () => Promise<unknown>
}) {
  const { save, error, notice, busy } = useSave(onChanged)
  const retired = agent.desired_state === 'retired'
  return (
    <section className="panel__section">
      <h2>Lifecycle</h2>
      <p className="panel__lead">
        Desired state: <strong>{agent.desired_state}</strong>. An agent's
        computer stays on: idle, it sleeps and dreams without stopping. Stop
        turns the computer off until you start it or a message arrives; the
        Status tab shows what actually runs. Stopping or retiring keeps the
        workspace and memory.
      </p>
      <div className="actions">
        {ACTIONS.map(({ action, label, danger }) => (
          <button
            key={action}
            type="button"
            className={danger ? 'btn btn--danger btn--sm' : 'btn btn--sm'}
            disabled={busy || retired || agent.desired_state === held[action]}
            onClick={async () => {
              const go =
                !danger ||
                (await confirmAction({
                  title: `Retire ${agent.name}?`,
                  body: 'It cannot be started again.',
                  action: 'Retire',
                }))
              if (!go) return
              void save(
                () => admin.lifecycle(agent.id, action, agent.revision),
                `${label} requested.`,
              )
            }}
          >
            {label}
          </button>
        ))}
      </div>
      <Alert>{error}</Alert>
      <Status>{notice}</Status>
    </section>
  )
}

function Tools({ agentId }: { agentId: string }) {
  const installation = useInstallation()
  const flags = installation.data
  return (
    <section className="panel__section">
      <h2>Tools</h2>
      <p className="panel__lead">
        Tool access is set for the whole installation in the controller
        configuration.
      </p>
      <dl className="kv">
        <dt>Terminal and files</dt>
        <dd>{flags?.terminal_enabled ? 'On' : 'Off'}</dd>
        <dt>Computer use and browser</dt>
        <dd>{flags?.computer_use_enabled ? 'On' : 'Off'}</dd>
        <dt>MCP servers</dt>
        <dd>
          <Link to="/agents/$agentId/connections" params={{ agentId }}>
            Manage in Connections
          </Link>
        </dd>
      </dl>
    </section>
  )
}
