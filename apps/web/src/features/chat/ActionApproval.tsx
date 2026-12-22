import {
  ChevronRight,
  CircleCheck,
  CircleX,
  CreditCard,
  GitBranch,
  Loader,
  Plug,
} from 'lucide-react'
import { useState } from 'react'
import { api, ApiError, type Turn } from '../../api/client'
import type { AgentSummary } from '../../api/types'
import { useSession } from '../../app/queries'
import { Alert } from '../../components/primitives'
import { DeclineForm } from '../agent/CreationRequests'

type Tool = Turn['terminal'][number]
type Action = NonNullable<Tool['action']>
type Card = NonNullable<Tool['card']>
type State = 'pending' | 'settling' | 'approved' | 'declined' | 'used'
type Path = { params: { path: { id: string; request: string } } }

const PUSH = 'git_push'

const cardOf = (tool: Tool) =>
  tool.name === 'vault_fill' ? tool.card : undefined

/** A send, delete, push or card payment that waits for a person, shown on the call that asked. */
export const isActionAsk = (tool: Tool) =>
  !!tool.request && (!!cardOf(tool) || !!tool.action)

function refusal(card: boolean, status: number) {
  if (status === 403)
    return card
      ? "Only someone who may control this agent's desktop can settle this; a shared card needs an administrator, and someone’s own card needs them."
      : 'Only someone who may message this agent can settle this.'
  if (status === 404)
    return card
      ? 'Someone already settled this payment. Reload to see the outcome.'
      : 'Someone already settled this. Reload to see the outcome.'
  return new ApiError(status).message
}

function post(card: boolean, decline: boolean, path: Path, reason: string) {
  const body = { ...path, body: { reason } }
  if (card)
    return decline
      ? api.POST('/api/agents/{id}/card-fills/{request}/decline', body)
      : api.POST('/api/agents/{id}/card-fills/{request}/approve', path)
  return decline
    ? api.POST('/api/agents/{id}/actions/{request}/decline', body)
    : api.POST('/api/agents/{id}/actions/{request}/approve', path)
}

/** The agent's arguments, untrusted: shown as text, never markup. */
function shown(value: unknown) {
  return typeof value === 'string' ? value : JSON.stringify(value, null, 2)
}

function until(approved: string | null | undefined) {
  if (!approved) return ''
  return new Date(approved).toLocaleTimeString(undefined, {
    timeStyle: 'short',
  })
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
  const card = cardOf(tool)
  const settles = useMaySettle(card, canSettle)
  const action = tool.action
  if (!tool.request || !isActionAsk(tool)) return null
  const request = tool.request
  async function settle(decline: boolean) {
    setState('settling')
    setError('')
    const path = { params: { path: { id: agent.id, request } } }
    const { response } = await post(!!card, decline, path, reason.trim())
    if (response.ok) return setState(decline ? 'declined' : 'approved')
    setState('pending')
    setError(refusal(!!card, response.status))
  }
  const asking = state === 'pending' && settles
  const panel = `action-${tool.id}`
  return (
    <div
      className={card ? 'ask card-ask' : 'ask card-ask action-ask'}
      data-state={state}
    >
      <div className="ask__row">
        <Head
          card={card}
          action={action}
          open={open}
          panel={panel}
          onToggle={() => setOpen(!open)}
        />
        {asking ? (
          <Decide
            payment={!!card}
            onDecline={() => {
              setOpen(true)
              setDeclining(true)
            }}
            onApprove={() => void settle(false)}
          />
        ) : (
          <StateMark state={state} card={card} canSettle={canSettle} />
        )}
      </div>
      <Explained name={agent.name} card={card} action={action} />
      {error && (
        <div className="ask__body">
          <Alert>{error}</Alert>
        </div>
      )}
      {!card && open && (
        <div className="action-ask__body" id={panel}>
          <Arguments action={action} />
        </div>
      )}
      {state === 'declined' && reason && (
        <p className="ask__note">Reason: {reason}</p>
      )}
      {asking && declining && (
        <DeclineForm
          name={agent.name}
          reason={reason}
          className="creation-request__decline card-ask__decline"
          onReason={setReason}
          onDecline={() => void settle(true)}
          onCancel={() => setDeclining(false)}
        />
      )}
    </div>
  )
}

/** Only the owner of a personal card settles a payment with it. */
function useMaySettle(card: Card | null | undefined, canSettle: boolean) {
  const me = useSession().data?.id
  return canSettle && (!card?.owner || card.owner === me)
}

function Decide({
  payment,
  onDecline,
  onApprove,
}: {
  payment: boolean
  onDecline: () => void
  onApprove: () => void
}) {
  return (
    <span className="ask__actions">
      <button
        type="button"
        className="btn btn--ghost btn--sm"
        onClick={onDecline}
      >
        Decline
      </button>
      <button
        type="button"
        className="btn btn--primary btn--sm"
        onClick={onApprove}
      >
        {payment ? 'Approve payment' : 'Approve'}
      </button>
    </span>
  )
}

function Head({
  card,
  action,
  open,
  panel,
  onToggle,
}: {
  card: Card | null | undefined
  action: Action | null | undefined
  open: boolean
  panel: string
  onToggle: () => void
}) {
  if (card)
    return (
      <>
        <span className="work__icon">
          <CreditCard />
        </span>
        <p className="card-ask__what">
          <span className="work__verb">Pay</span>{' '}
          <strong className="tabular">{card.amount}</strong>{' '}
          <span className="work__verb">on</span> <strong>{card.domain}</strong>
        </p>
      </>
    )
  if (!action) return null
  return (
    <>
      <span className="work__icon">
        {action.tool === PUSH ? <GitBranch /> : <Plug />}
      </span>
      <button
        type="button"
        className="ask__toggle"
        aria-expanded={open}
        aria-controls={panel}
        onClick={onToggle}
      >
        <What action={action} />
        <ChevronRight className="ask__chevron" aria-hidden="true" />
      </button>
    </>
  )
}

function Explained({
  name,
  card,
  action,
}: {
  name: string
  card: Card | null | undefined
  action: Action | null | undefined
}) {
  if (!card)
    return (
      <p className="card-ask__card">
        {action?.tool === PUSH
          ? `${name} asks to push to this repository. Approving lets its pushes there go through for the next 15 minutes.`
          : `${name} asks to make this call. Approving lets it run exactly these arguments once in the next 15 minutes.`}
      </p>
    )
  return (
    <p className="card-ask__card">
      {name} asks to type the card <strong>{card.name}</strong>
      {card.last4 && (
        <span className="tabular">
          {' '}
          ({card.brand} ending {card.last4})
        </span>
      )}
      .{' '}
      {card.owner
        ? `Approving lets it make this payment on ${card.domain} in the next 15 minutes; another amount asks again.`
        : `Approving lets it fill this card on ${card.domain} for the next 15 minutes.`}{' '}
      The amount is what {name} read on the page; check it there before you
      approve.
    </p>
  )
}

function Arguments({ action }: { action: Action | null | undefined }) {
  if (!action || action.tool === PUSH) return null
  return (
    <ul className="action-ask__args">
      {Object.entries(action.input).map(([key, value]) => (
        <li key={key}>
          <span className="action-ask__key">{key}</span>
          <pre>{shown(value)}</pre>
        </li>
      ))}
    </ul>
  )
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

function StateMark({
  state,
  card,
  canSettle,
}: {
  state: State
  card: Card | null | undefined
  canSettle: boolean
}) {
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
        {card?.approved_until && ` until ${until(card.approved_until)}`}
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
      {card?.owner && canSettle
        ? 'Waiting for the card’s owner'
        : 'Waiting for a person'}
    </span>
  )
}
