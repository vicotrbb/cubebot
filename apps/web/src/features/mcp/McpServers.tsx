import { useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Globe,
  LogIn,
  MoreHorizontal,
  Pencil,
  Plus,
  Terminal,
  Trash2,
} from 'lucide-react'
import { useCallback, useState } from 'react'
import { api, failure } from '../../api/client'
import type { Schemas } from '../../api/types'
import { useAgents } from '../../app/queries'
import {
  Alert,
  confirmAction,
  Dialog,
  Empty,
  Menu,
  Skeleton,
  Status,
  Switch,
} from '../../components/primitives'
import '../vault/vault.css'
import './mcp.css'
import { answer } from '../connections/api'
import { SharedNote, useReturn } from '../connections/Reach'
import { McpForm } from './McpForm'
import { McpSignIn } from './McpSignIn'

export type McpServer = Schemas['McpServerSummary']
export type SaveMcpServer = Schemas['SaveMcpServer']
export const MCP_KEY = ['mcp-servers']

function unchanged(server: McpServer): SaveMcpServer {
  return {
    name: server.name,
    transport: server.transport,
    command: server.command ?? null,
    args: server.args,
    url: server.url ?? null,
  }
}

type Open =
  | { step: 'form'; server?: McpServer }
  | { step: 'sign-in'; server: McpServer; added: boolean }

/** One person's own servers, or the ones administrators share with everyone. */
export function McpServers({
  personal = false,
  creates = true,
}: {
  personal?: boolean
  creates?: boolean
}) {
  const client = useQueryClient()
  const servers = useQuery({
    queryKey: MCP_KEY,
    queryFn: () => answer(api.GET('/api/mcp-servers')),
    // Renewals change a sign-in's state without anyone touching this page.
    refetchInterval: 30_000,
  })
  const [open, setOpen] = useState<Open | null>(null)
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const [shared, setShared] = useState('')
  const onReturn = useCallback((saved?: McpServer, problem = '') => {
    setError(problem)
    if (saved) setNotice(`Signed in to ${saved.name}.`)
  }, [])
  useReturn(servers.data ?? undefined, onReturn)
  const listed = (servers.data ?? []).filter(
    (item) => item.personal === personal,
  )
  const refresh = () => client.invalidateQueries({ queryKey: MCP_KEY })
  async function act(action: () => Promise<unknown>) {
    setError('')
    try {
      await action()
      await refresh()
    } catch (error) {
      setError(failure(error))
    }
  }
  const remove = async (server: McpServer) =>
    (await confirmAction({
      title: `Remove ${server.name}?`,
      body: 'Agents lose its tools from their next turn.',
      action: 'Remove',
    })) &&
    void act(() =>
      answer(
        api.DELETE('/api/mcp-servers/{server}', {
          params: { path: { server: server.id } },
        }),
      ),
    )
  const share = (server: McpServer, everyone: boolean) =>
    void act(() =>
      answer(
        api.PUT('/api/mcp-servers/{server}', {
          params: { path: { server: server.id } },
          body: {
            ...unchanged(server),
            access: everyone
              ? { mode: 'all_agents' }
              : { mode: 'explicit_grants', agents: [] },
          },
        }),
      ),
    )
  const saved = (server: McpServer, added: boolean) => {
    void refresh()
    setShared(personal && !server.personal ? server.name : '')
    setOpen(
      added && signsIn(server) ? { step: 'sign-in', server, added } : null,
    )
  }
  const add = creates && (
    <button
      type="button"
      className="btn btn--primary"
      onClick={() => setOpen({ step: 'form' })}
    >
      <Plus /> Add server
    </button>
  )
  return (
    <div className="vault-page">
      <div className="vault-page__head">
        <Lead personal={personal} />
        {listed.length > 0 && add}
      </div>
      {!creates && <TurnedOff any={listed.length > 0} />}
      {servers.isPending && <Skeleton lines={3} />}
      <Alert>{servers.error ? failure(servers.error) : error}</Alert>
      <Status>{notice}</Status>
      <SharedNote name={shared} page="/platform/mcp" />
      {creates && servers.data && listed.length === 0 && (
        <Empty
          title={
            personal ? 'No MCP servers of your own.' : 'No shared servers.'
          }
          action={add}
        >
          Add a remote URL and sign in, or a local program such as{' '}
          <code>npx -y @modelcontextprotocol/server-github</code>.
        </Empty>
      )}
      {listed.length > 0 && (
        <ul className="entries" aria-label="MCP servers">
          {listed.map((server) => (
            <Row
              key={server.id}
              server={server}
              onShare={(everyone) => share(server, everyone)}
              onSignIn={() =>
                setOpen({ step: 'sign-in', server, added: false })
              }
              onEdit={() => setOpen({ step: 'form', server })}
              onDelete={() => remove(server)}
            />
          ))}
        </ul>
      )}
      <Steps
        open={open}
        personal={personal}
        onSaved={saved}
        onSignedIn={(server) => {
          setOpen(null)
          setNotice(`Signed in to ${server.name}.`)
          void refresh()
        }}
        onClose={() => setOpen(null)}
      />
    </div>
  )
}

function TurnedOff({ any }: { any: boolean }) {
  return (
    <p className="notice">
      An administrator turned off adding your own servers.
      {any && ' The ones you added keep working.'}
    </p>
  )
}

function Lead({ personal }: { personal: boolean }) {
  return (
    <p className="platform__lead">
      {personal
        ? 'Your own Model Context Protocol servers, for the agents you manage and choose. Agents call their tools as '
        : 'Model Context Protocol servers for everyone. Each is available to every agent unless you limit it. Agents call their tools as '}
      <code>server__tool</code>.
    </p>
  )
}

/** Adding a server is two steps: its settings, then its sign-in. */
function Steps({
  open,
  personal,
  onSaved,
  onSignedIn,
  onClose,
}: {
  open: Open | null
  personal: boolean
  onSaved: (server: McpServer, added: boolean) => void
  onSignedIn: (server: McpServer) => void
  onClose: () => void
}) {
  return (
    <Dialog open={open !== null} title={titleOf(open)} onClose={onClose}>
      {open?.step === 'form' && (
        <McpForm
          existing={open.server}
          personal={personal}
          onDone={onSaved}
          onCancel={onClose}
        />
      )}
      {open?.step === 'sign-in' && (
        <McpSignIn
          server={open.server}
          added={open.added}
          onDone={(done) => (done ? onSignedIn(open.server) : onClose())}
        />
      )}
    </Dialog>
  )
}

function titleOf(open: Open | null) {
  if (open?.step === 'sign-in') return `Sign in to ${open.server.name}`
  return open?.server ? `Edit ${open.server.name}` : 'Add an MCP server'
}

/** A remote server without a pasted token may want a sign-in. */
function signsIn(server: McpServer) {
  return (
    server.transport === 'http' &&
    !server.secret_names.some((name) => name.toLowerCase() === 'authorization')
  )
}

function Row({
  server,
  onShare,
  onSignIn,
  onEdit,
  onDelete,
}: {
  server: McpServer
  onShare: (everyone: boolean) => void
  onSignIn: () => void
  onEdit: () => void
  onDelete: () => void
}) {
  const agents = useAgents()
  const Icon = server.transport === 'stdio' ? Terminal : Globe
  const everyone = server.access.mode === 'all_agents'
  return (
    <li className="entry">
      <span className="entry__icon" aria-hidden="true">
        <Icon />
      </span>
      <div className="entry__main">
        <span className="entry__name">{server.name}</span>
        <span className="entry__detail mcp-detail">{detail(server)}</span>
        <Trouble server={server} />
      </div>
      <div className="entry__meta">
        <span className="faint small mcp-reach">
          {reach(server, agents.data?.length ?? 0)}
        </span>
        {server.problem && (
          <button type="button" className="btn btn--sm" onClick={onSignIn}>
            Sign in again
          </button>
        )}
        {!server.personal && (
          <span className="mcp-share">
            <Switch
              checked={everyone}
              label={`${server.name} is available to every agent`}
              onChange={onShare}
            />
            <span className="small" aria-hidden="true">
              All agents
            </span>
          </span>
        )}
        <Menu
          className="menu--right"
          trigger={<MoreHorizontal />}
          triggerClassName="btn btn--ghost btn--icon btn--sm"
          label={`Actions for ${server.name}`}
        >
          {signsIn(server) && (
            <button type="button" className="menu__item" onClick={onSignIn}>
              <LogIn /> {server.signed_in ? 'Sign in again' : 'Sign in'}
            </button>
          )}
          <button type="button" className="menu__item" onClick={onEdit}>
            <Pencil /> Edit
          </button>
          <button
            type="button"
            className="menu__item menu__item--danger"
            onClick={onDelete}
          >
            <Trash2 /> Remove
          </button>
        </Menu>
      </div>
    </li>
  )
}

/** Why the server, or one of its agents, gets less than its row suggests. */
function Trouble({ server }: { server: McpServer }) {
  const said = [
    server.problem,
    server.paused.length > 0 &&
      'Stopped for an agent you do not manage. Edit to see which.',
    server.hidden.length > 0 &&
      'An agent uses another server of this name instead. Rename yours to use both.',
  ].filter(Boolean)
  return said.map((text) => (
    <span key={String(text)} className="small mcp-trouble">
      {text}
    </span>
  ))
}

function detail(server: McpServer) {
  const line =
    server.transport === 'stdio'
      ? [server.command, ...server.args].join(' ')
      : (server.url ?? '')
  if (server.signed_in) return `${line} · signed in`
  const secrets = server.secret_names.length
  if (secrets === 0) return line
  const kind = server.transport === 'stdio' ? 'variable' : 'header'
  return `${line} · ${secrets} ${kind}${secrets === 1 ? '' : 's'}`
}

function reach(server: McpServer, total: number) {
  if (server.access.mode === 'all_agents')
    return total === 1 ? '1 agent' : `${total} agents`
  const count = server.access.agents.length
  if (count === 0) return 'No agents yet'
  return count === 1 ? '1 agent' : `${count} agents`
}
