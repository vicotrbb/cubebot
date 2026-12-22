import { Link } from '@tanstack/react-router'
import { useEffect, useState } from 'react'
import type { VaultItem } from '../../api/client'
import type { AgentSummary } from '../../api/types'
import { notRetired, useAgents, useSession } from '../../app/queries'
import './connections.css'

type Access = VaultItem['access']

type Given = Pick<VaultItem, 'access' | 'paused' | 'hidden'>

/** Whose something is and which agents may use it, as its form chooses and the API takes it. */
export function useReach(personal: boolean, existing?: Given) {
  const administrator = useSession().data?.administrator === true
  const [everyone, setEveryone] = useState(!personal)
  const [access, setAccess] = useState<Access>(
    existing?.access ??
      (personal
        ? { mode: 'explicit_grants', agents: [] }
        : { mode: 'all_agents' }),
  )
  return {
    everyone,
    access,
    existing,
    offers: personal && administrator && !existing,
    body: { personal: !everyone, access },
    onAccess: setAccess,
    onEveryone: (everyone: boolean) => {
      setEveryone(everyone)
      setAccess(
        everyone
          ? { mode: 'all_agents' }
          : { mode: 'explicit_grants', agents: [] },
      )
    },
  }
}

export function Reach({
  everyone,
  access,
  existing,
  offers,
  legend,
  onAccess,
  onEveryone,
}: Omit<ReturnType<typeof useReach>, 'body'> & { legend: string }) {
  const agents = notRetired(useAgents().data)
  return (
    <>
      {offers && <Audience everyone={everyone} onChange={onEveryone} />}
      {everyone ? (
        <AccessChoice
          legend={legend}
          access={access}
          agents={agents}
          onChange={onAccess}
        />
      ) : (
        <MyAgents
          chosen={access.mode === 'explicit_grants' ? access.agents : []}
          paused={existing?.paused}
          hidden={existing?.hidden}
          onChange={(agents) => onAccess({ mode: 'explicit_grants', agents })}
        />
      )}
    </>
  )
}

function AccessChoice({
  access,
  agents,
  onChange,
  legend,
}: {
  access: Access
  agents: AgentSummary[]
  onChange: (access: Access) => void
  legend: string
}) {
  const chosen = access.mode === 'explicit_grants' ? access.agents : []
  const toggle = (id: string, on: boolean) =>
    onChange({
      mode: 'explicit_grants',
      agents: on ? [...chosen, id] : chosen.filter((agent) => agent !== id),
    })
  return (
    <fieldset className="vault-access">
      <legend>{legend}</legend>
      <label className="check">
        <input
          type="radio"
          name="access"
          checked={access.mode === 'all_agents'}
          onChange={() => onChange({ mode: 'all_agents' })}
        />
        Every agent, including ones created later
      </label>
      <label className="check">
        <input
          type="radio"
          name="access"
          checked={access.mode === 'explicit_grants'}
          disabled={agents.length === 0}
          onChange={() => onChange({ mode: 'explicit_grants', agents: chosen })}
        />
        Only the agents I choose
      </label>
      {access.mode === 'explicit_grants' && (
        <div className="vault-access__agents">
          {agents.map((agent) => (
            <label key={agent.id} className="check">
              <input
                type="checkbox"
                checked={chosen.includes(agent.id)}
                onChange={(event) => toggle(agent.id, event.target.checked)}
              />
              {agent.name}
            </label>
          ))}
        </div>
      )}
    </fieldset>
  )
}

/** Who gets what an administrator adds from their own page. */
export function Audience({
  everyone,
  onChange,
}: {
  everyone: boolean
  onChange: (everyone: boolean) => void
}) {
  const options = [
    [false, 'Just me', 'Only for agents you manage, and only ones you choose.'],
    [true, 'Everyone', 'Every agent of this installation can use it.'],
  ] as const
  return (
    <fieldset className="audience">
      <legend>Who is it for?</legend>
      {options.map(([value, label, about]) => (
        <label key={label} className="check">
          <input
            type="radio"
            name="__audience"
            checked={everyone === value}
            onChange={() => onChange(value)}
          />
          <span>
            {label}
            <span className="faint small audience__about">{about}</span>
          </span>
        </label>
      ))}
    </fieldset>
  )
}

/** The agents one of the person's own things may serve: ones they manage, and none until chosen. */
export function MyAgents({
  chosen,
  paused = [],
  hidden = [],
  busy = false,
  onChange,
}: {
  chosen: string[]
  paused?: string[] | undefined
  hidden?: string[] | undefined
  busy?: boolean
  onChange: (agents: string[]) => void
}) {
  const known = notRetired(useAgents().data)
  const mine = known.filter((agent) => agent.manages)
  const without = (id: string) => chosen.filter((agent) => agent !== id)
  const name = (id: string) =>
    known.find((agent) => agent.id === id)?.name ??
    'an agent you can no longer see'
  return (
    <fieldset className="my-agents" disabled={busy}>
      <legend>Agents that may use it</legend>
      {mine.length === 0 ? (
        <p className="small faint">
          You do not manage an agent yet. Once you do, choose it here.
        </p>
      ) : (
        <>
          <p className="small faint">
            Everyone who can use an agent can act through what you give it.
          </p>
          <div className="my-agents__list">
            {mine.map((agent) => (
              <label key={agent.id} className="check">
                <input
                  type="checkbox"
                  checked={chosen.includes(agent.id)}
                  onChange={(event) =>
                    onChange(
                      event.target.checked
                        ? [...chosen, agent.id]
                        : without(agent.id),
                    )
                  }
                />
                <span>{agent.name}</span>
              </label>
            ))}
          </div>
        </>
      )}
      {paused
        .filter((id) => chosen.includes(id))
        .map((id) => (
          <p key={id} className="notice my-agents__stopped">
            <span>
              Stopped for {name(id)}: only agents you manage can use it.
            </span>
            <button
              type="button"
              className="btn btn--sm"
              onClick={() => onChange(without(id))}
            >
              Remove
            </button>
          </p>
        ))}
      {hidden.length > 0 && (
        <p className="notice">
          Not used by {hidden.map(name).join(', ')}: another of the same name is
          used there. Rename yours to use both.
        </p>
      )}
    </fieldset>
  )
}

/** What the person just added went to everyone, so it is not in the list they are looking at. */
export function SharedNote({ name, page }: { name: string; page: string }) {
  if (!name) return null
  return (
    <p role="status" className="notice">
      {name} is shared with everyone.{' '}
      <Link to={page}>Open it with the shared ones</Link>
    </p>
  )
}

const RETURNED: Record<string, string> = {
  expired: 'That sign-in expired before it came back. Start it again.',
  signed_out: 'Sign in to the console in this browser, then start again.',
  refused: 'The sign-in was refused. Check the settings and start again.',
  unexpected: 'The sign-in came back without what it needed. Start it again.',
}

/** A vendor that sent the browser back here names what it saved, or why it did not. */
export function useReturn<T extends { id: string }>(
  items: T[] | undefined,
  onReturn: (saved: T | undefined, problem: string) => void,
) {
  useEffect(() => {
    if (!items) return
    const url = new URL(window.location.href)
    const connected = url.searchParams.get('connected')
    const problem = url.searchParams.get('sign_in_error')
    if (!connected && !problem) return
    url.searchParams.delete('connected')
    url.searchParams.delete('sign_in_error')
    window.history.replaceState(null, '', url)
    onReturn(
      items.find((item) => item.id === connected),
      problem ? (RETURNED[problem] ?? RETURNED.unexpected ?? '') : '',
    )
  }, [items, onReturn])
}
