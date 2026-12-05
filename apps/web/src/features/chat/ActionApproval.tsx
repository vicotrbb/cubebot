import {
  ChevronRight,
  CircleCheck,
  CircleX,
  GitBranch,
  Loader,
  Plug,
} from 'lucide-react'
import { useState } from 'react'
import { api, ApiError, type Turn } from '../../api/client'
import type { AgentSummary } from '../../api/types'
import { Alert } from '../../components/primitives'

type Tool = Turn['terminal'][number]
type Action = NonNullable<Tool['action']>
type State = 'pending' | 'settling' | 'approved' | 'declined' | 'used'

const PUSH = 'git_push'

/** A send, delete or push that waits for a person, shown on the call that asked. */
export const isActionAsk = (tool: Tool) => !!tool.request && !!tool.action

function refusal(status: number) {
  if (status === 403)
    return 'Only someone who may message this agent can settle this.'
  if (status === 404)
    return 'Someone already settled this. Reload to see the outcome.'
  return new ApiError(status).message
}

/** The agent's arguments, untrusted: shown as text, never markup. */
function shown(value: unknown) {
  return typeof value === 'string' ? value : JSON.stringify(value, null, 2)
}

// The complexity parser reads a property named `new` as the keyword.
type Ref = Record<string, unknown>

function Refs({ input }: { input: Action['input'] }) {
  const refs = Array.isArray(input.refs) ? (input.refs as Ref[]) : []
  return (
    <ul className="action-ask__args">
      {refs.map((update, index) => (
        <li key={index}>
          <span className="action-ask__key">{shown(update['ref'])}</span>
          <code className="tabular">{shown(update['new']).slice(0, 12)}</code>
        </li>
      ))}
    </ul>
  )
}

function Args({ input }: { input: Action['input'] }) {
  return (
    <ul className="action-ask__args">
      {Object.entries(input).map(([key, value]) => (
        <li key={key}>
          <span className="action-ask__key">{key}</span>
          <pre>{shown(value)}</pre>
        </li>
      ))}
    </ul>
  )
}

export function ActionApproval({
  agent,
  tool,
  canSettle,
}: {
  agent: AgentSummary
  tool: Tool
  canSettle: boolean
}) {
  const [state, setState] = useState<State>(
    (tool.approval as State | null) ?? 'pending',
  )
  const [open, setOpen] = useState(state === 'pending')
  const [declining, setDeclining] = useState(false)
  const [reason, setReason] = useState(tool.approval_note ?? '')
  const [error, setError] = useState('')
  const action = tool.action
  if (!action || !tool.request) return null
  const request = tool.request
  const push = action.tool === PUSH
  async function settle(decline: boolean) {
    setState('settling')
    setError('')
    const path = { params: { path: { id: agent.id, request } } }
    const { response } = decline
      ? await api.POST('/api/agents/{id}/actions/{request}/decline', {
          ...path,
          body: { reason: reason.trim() },
        })
      : await api.POST('/api/agents/{id}/actions/{request}/approve', path)
    if (response.ok) return setState(decline ? 'declined' : 'approved')
    setState('pending')
    setError(refusal(response.status))
  }
  const pending = state === 'pending'
  const panel = `action-${tool.id}`
  return (
    <div className="ask card-ask action-ask" data-state={state}>
      <div className="ask__row">
        <span className="work__icon">{push ? <GitBranch /> : <Plug />}</span>
        <button
          type="button"
          className="ask__toggle"
          aria-expanded={open}
          aria-controls={panel}
          onClick={() => setOpen(!open)}
        >
          <What action={action} />
          <ChevronRight className="ask__chevron" aria-hidden="true" />
        </button>
        {pending && canSettle ? (
          <span className="ask__actions">
            <button
              type="button"
              className="btn btn--ghost btn--sm"
              onClick={() => {
                setOpen(true)
                setDeclining(true)
              }}
            >
              Decline
            </button>
            <button
              type="button"
              className="btn btn--primary btn--sm"
              onClick={() => void settle(false)}
            >
              Approve
            </button>
          </span>
        ) : (
          <StateMark state={state} />
        )}
      </div>
      <p className="card-ask__card">{explained(agent.name, push)}</p>
      {error && (
        <div className="ask__body">
          <Alert>{error}</Alert>
        </div>
      )}
      {open && (
        <div className="action-ask__body" id={panel}>
          <Arguments action={action} />
        </div>
      )}
      {state === 'declined' && reason && (
        <p className="ask__note">Reason: {reason}</p>
      )}
      {pending && declining && canSettle && (
        <form
          className="creation-request__decline card-ask__decline"
          onSubmit={(event) => {
            event.preventDefault()
            void settle(true)
          }}
        >
          <input
            className="input"
            aria-label="Reason for declining, sent to the agent"
            value={reason}
            maxLength={2048}
            autoFocus
            placeholder={`Tell ${agent.name} why (optional)`}
            onChange={(event) => setReason(event.target.value)}
          />
          <button type="submit" className="btn btn--sm btn--danger">
            Decline
          </button>
          <button
            type="button"
            className="btn btn--ghost btn--sm"
            onClick={() => setDeclining(false)}
          >
            Cancel
          </button>
        </form>
      )}
    </div>
  )
}

function explained(name: string, push: boolean) {
  return push
    ? `${name} asks to push these commits. Approving lets it push exactly these once in the next 15 minutes.`
    : `${name} asks to make this call. Approving lets it run exactly these arguments once in the next 15 minutes.`
}

function Arguments({ action }: { action: Action }) {
  if (action.tool === PUSH) return <Refs input={action.input} />
  return <Args input={action.input} />
}

function What({ action }: { action: Action }) {
  if (action.tool === PUSH)
    return (
      <>
        <span className="work__verb">Push to</span>{' '}
        <span className="work__object">{shown(action.input.repo)}</span>
      </>
    )
  return (
    <>
      <code className="work__object">{action.tool}</code>{' '}
      <span className="work__verb">on</span>{' '}
      <span className="work__object">{action.connection}</span>
    </>
  )
}

function StateMark({ state }: { state: State }) {
  if (state === 'settling')
    return (
      <span className="ask__state" data-state="approving">
        <Loader className="spin" aria-hidden="true" /> Working
      </span>
    )
  if (state === 'approved' || state === 'used')
    return (
      <span className="ask__state" data-state="approved">
        <CircleCheck aria-hidden="true" /> Approved
      </span>
    )
  if (state === 'declined')
    return (
      <span className="ask__state" data-state="declined">
        <CircleX aria-hidden="true" /> Declined
      </span>
    )
  return (
    <span className="ask__state" data-state="pending">
      Waiting for a person
    </span>
  )
}
