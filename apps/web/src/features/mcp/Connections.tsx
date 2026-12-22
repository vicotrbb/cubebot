import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { Globe, Terminal } from 'lucide-react'
import { type ReactNode, useState } from 'react'
import { admin } from '../../api/admin'
import { api, failure } from '../../api/client'
import type { AgentSummary, Schemas } from '../../api/types'
import { useSession } from '../../app/queries'
import { Alert, Skeleton, Switch } from '../../components/primitives'
import { answer } from '../connections/api'
import { Mark } from '../connections/Mark'
import { ItemIcon } from '../vault/VaultItems'
import '../connections/connections.css'
import './mcp.css'

type AgentConnection = Schemas['AgentConnection']
type AgentMcpServer = Schemas['AgentMcpServer']
type AgentVaultItem = Schemas['AgentVaultItem']

const LEVEL = { read: 'Read', write: 'Read and write', full: 'Full' } as const

/** An account, MCP server or vault item, as this tab treats all three. */
type Thing = {
  kind: 'connections' | 'mcp-servers' | 'vault'
  id: string
  name: string
  about: string
  icon: ReactNode
  personal: boolean
  owner?: string | null
  all_agents: boolean
  enabled: boolean
  paused: boolean
  hidden: boolean
}

const PROBLEM: Record<string, string> = {
  sign_in_again: 'needs sign-in again',
  error: 'not working',
}

const said = (...parts: (string | false | null | undefined)[]) =>
  parts.filter(Boolean).join(' · ')

const account = (item: AgentConnection): Thing => ({
  ...item,
  kind: 'connections',
  name: item.slug,
  about: said(
    'Account',
    item.account,
    item.level && LEVEL[item.level],
    PROBLEM[item.status ?? ''],
  ),
  icon: <Mark id={item.connector} />,
  hidden: false,
})

const server = (item: AgentMcpServer): Thing => ({
  ...item,
  kind: 'mcp-servers',
  about: 'MCP server',
  icon: (
    <span className="entry__icon" aria-hidden="true">
      {item.transport === 'stdio' ? <Terminal /> : <Globe />}
    </span>
  ),
})

const VAULT = { login: 'Login', secret: 'Secret', card: 'Payment card' }

const vaultItem = (item: AgentVaultItem): Thing => ({
  ...item,
  kind: 'vault',
  about: said(
    VAULT[item.kind],
    item.username,
    item.kind !== 'card' && item.site,
    item.last4 && `ending ${item.last4}`,
  ),
  icon: (
    <span className="entry__icon" aria-hidden="true">
      <ItemIcon kind={item.kind} />
    </span>
  ),
})

/** Everything people gave this agent; its own vault items are on its Vault tab. */
async function given(agent: AgentSummary): Promise<Thing[]> {
  const params = { path: { id: agent.id } }
  const [accounts, servers, items] = await Promise.all([
    answer(api.GET('/api/agents/{id}/connections', { params })),
    answer(api.GET('/api/agents/{id}/mcp-servers', { params })),
    // Listing vault items takes the capability that shows the desktop they are typed into.
    agent.capabilities.includes('browser_view')
      ? answer(api.GET('/api/agents/{id}/vault', { params }))
      : [],
  ])
  return [
    ...(accounts ?? []).map(account),
    ...(servers ?? []).map(server),
    ...(items ?? []).filter((item) => !item.own).map(vaultItem),
  ]
}

function put(agent: string, { kind, id }: Thing, enabled: boolean) {
  const body = { enabled }
  if (kind === 'connections')
    return answer(
      api.PUT('/api/agents/{id}/connections/{connection}', {
        params: { path: { id: agent, connection: id } },
        body,
      }),
    )
  if (kind === 'mcp-servers')
    return answer(
      api.PUT('/api/agents/{id}/mcp-servers/{server}', {
        params: { path: { id: agent, server: id } },
        body,
      }),
    )
  return answer(
    api.PUT('/api/agents/{id}/vault/{item}', {
      params: { path: { id: agent, item: id } },
      body,
    }),
  )
}

/** Something personal is its owner's to hand out; an administrator may only withdraw it. */
function mayToggle(
  thing: Thing,
  agent: AgentSummary,
  administrator: boolean,
  me: string | undefined,
) {
  if (!thing.personal) return administrator && !thing.all_agents
  const on = thing.enabled || thing.paused
  return thing.owner === me ? on || agent.manages : administrator && on
}

function state(thing: Thing, mine: boolean) {
  if (thing.paused)
    return mine
      ? 'stopped: you do not manage this agent'
      : 'stopped: they do not manage this agent'
  if (thing.hidden)
    return mine
      ? 'not used here: something shared has the same name. Rename yours to use both'
      : 'not used here: another of the same name is'
  return thing.all_agents ? 'every agent' : ''
}

export function Connections({
  agent,
  administrator,
}: {
  agent: AgentSummary
  administrator: boolean
}) {
  const client = useQueryClient()
  const session = useSession().data
  const me = session?.id
  const key = ['agent-given', agent.id]
  const things = useQuery({ queryKey: key, queryFn: () => given(agent) })
  const people = useQuery({
    queryKey: ['directory'],
    queryFn: admin.directory,
    enabled: Boolean(things.data?.some((it) => it.personal && it.owner !== me)),
  })
  const [error, setError] = useState('')
  async function toggle(thing: Thing, enabled: boolean) {
    setError('')
    client.setQueryData<Thing[]>(key, (current) =>
      current?.map((item) =>
        item.id === thing.id ? { ...item, enabled, paused: false } : item,
      ),
    )
    try {
      await put(agent.id, thing, enabled)
    } catch (error) {
      setError(failure(error))
    }
    await client.invalidateQueries({ queryKey: key })
    for (const stale of ['connections', 'mcp-servers', 'vault'])
      void client.invalidateQueries({ queryKey: [stale] })
  }
  const whose = (thing: Thing) =>
    people.data?.people.find((person) => person.id === thing.owner)?.login
  const rows = (label: string, listed: Thing[]) => (
    <ul className="entries" aria-label={label}>
      {listed.map((thing) => {
        const mine = thing.owner === me
        const owner =
          thing.personal && !mine && `${whose(thing) ?? 'Someone'}’s own`
        return (
          <li className="entry" key={thing.id}>
            {thing.icon}
            <div className="entry__main">
              <span className="entry__name">{thing.name}</span>
              <span className="entry__detail given__detail">
                {said(owner, thing.about, state(thing, mine))}
              </span>
            </div>
            <Switch
              checked={thing.enabled || thing.paused}
              disabled={!mayToggle(thing, agent, administrator, me)}
              label={`${agent.name} may use ${thing.name}`}
              onChange={(enabled) => void toggle(thing, enabled)}
            />
          </li>
        )
      })}
    </ul>
  )
  const all = things.data
  return (
    <div className="connections">
      {things.isPending && <Skeleton lines={4} />}
      <Alert>{things.error ? failure(things.error) : error}</Alert>
      {all && session?.role !== 'guest' && session?.role !== 'auditor' && (
        <Yours
          agent={agent}
          things={all.filter((it) => it.personal && it.owner === me)}
          rows={rows}
        />
      )}
      {all && (
        <Shared
          agent={agent}
          administrator={administrator}
          things={all.filter((it) => !it.personal)}
          rows={rows}
        />
      )}
      {all && (
        <Others
          administrator={administrator}
          things={all.filter((it) => it.personal && it.owner !== me)}
          rows={rows}
        />
      )}
    </div>
  )
}

type Listed = {
  things: Thing[]
  rows: (label: string, things: Thing[]) => ReactNode
}

function Yours({ agent, things, rows }: Listed & { agent: AgentSummary }) {
  return (
    <section className="panel__section">
      <h2>Yours</h2>
      <p className="panel__lead">
        {agent.manages
          ? `Everyone who can use ${agent.name} can act through what you switch on here.`
          : `Only someone who manages ${agent.name} can give it their own things. Ask its owner for Manage access.`}
      </p>
      {things.length > 0 && rows('Yours', things)}
      {things.length === 0 && agent.manages && (
        <p className="faint">You have nothing of your own to give yet.</p>
      )}
      <Places
        label="Add your own"
        places={[
          ['/connections', 'Account'],
          ['/connections', 'MCP server', 'mcp'],
          ['/connections', 'Vault item', 'vault'],
        ]}
      />
    </section>
  )
}

function Shared({
  agent,
  administrator,
  things,
  rows,
}: Listed & { agent: AgentSummary; administrator: boolean }) {
  return (
    <section className="panel__section">
      <h2>Shared</h2>
      <p className="panel__lead">
        {administrator
          ? 'What administrators share with everyone. Switch on the ones that are not open to every agent.'
          : `What administrators share, and ${agent.name} can use.`}
      </p>
      {things.length > 0 ? (
        rows('Shared', things)
      ) : (
        <p className="faint">Nothing is shared with {agent.name}.</p>
      )}
      {administrator && (
        <Places
          label="Add for everyone"
          places={[
            ['/platform/connections', 'Account'],
            ['/platform/mcp', 'MCP server'],
            ['/platform/vault', 'Vault item'],
          ]}
        />
      )}
    </section>
  )
}

function Others({
  administrator,
  things,
  rows,
}: Listed & { administrator: boolean }) {
  if (things.length === 0) return null
  return (
    <section className="panel__section">
      <h2>From other people</h2>
      <p className="panel__lead">
        Their own accounts, servers and vault items.{' '}
        {administrator
          ? 'You can take one away from this agent, but not give it back.'
          : 'Only they decide whether this agent uses them.'}
      </p>
      {rows('From other people', things)}
    </section>
  )
}

type Place =
  | ['/connections', string, ('mcp' | 'vault')?]
  | ['/platform/connections' | '/platform/mcp' | '/platform/vault', string]

/** Where each kind is added. */
function Places({ label, places }: { label: string; places: Place[] }) {
  return (
    <p className="small given__places">
      <span className="faint">{label}:</span>
      {places.map(([to, name, tab]) => (
        <Link key={name} to={to} search={tab ? { tab } : {}}>
          {name}
        </Link>
      ))}
    </p>
  )
}
