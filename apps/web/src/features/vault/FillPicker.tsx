import { useEffect, useState } from 'react'
import type { components } from '../../api/schema'
import type { AgentSummary, Schemas } from '../../api/types'
import { useSession } from '../../app/queries'
import { agentVault, fillItem } from './ItemForm'

type Item = Schemas['AgentVaultItem']

export function FillPicker({
  agent,
  holding,
}: {
  agent: AgentSummary
  holding: boolean
}) {
  const me = useSession().data?.id
  const [items, setItems] = useState<Item[]>([])
  const [choice, setChoice] = useState('')
  const [status, setStatus] = useState('')
  useEffect(() => {
    void agentVault(agent.id)
      // A secret with a site goes to that site through apps and is never typed.
      .then((items) =>
        setItems(
          items.filter(
            (item) =>
              item.enabled &&
              // Someone else's own item is typed by the agent, never by another person.
              (!item.personal || item.owner === me) &&
              (item.kind !== 'secret' || !item.site),
          ),
        ),
      )
      .catch(() => setItems([]))
  }, [agent.id, me])
  if (!holding || items.length === 0) return null
  async function fill() {
    const [item, field] = choice.split(':') as [string, FillField]
    setStatus('Filling…')
    const problem = await fillItem(agent.id, item, field)
    setStatus(problem ?? 'Filled.')
  }
  return (
    <div className="actions" style={{ padding: '10px 20px 0' }}>
      <select
        className="input"
        style={{ width: 'auto' }}
        aria-label="Vault item to fill"
        value={choice}
        onChange={(event) => setChoice(event.target.value)}
      >
        <option value="">Fill from vault…</option>
        {items.flatMap((item) =>
          FIELDS[item.kind].map(([field, label]) => (
            <option key={`${item.id}:${field}`} value={`${item.id}:${field}`}>
              {item.name}: {label}
            </option>
          )),
        )}
      </select>
      <button
        type="button"
        className="btn btn--sm"
        disabled={!choice}
        onClick={() => void fill()}
      >
        Fill
      </button>
      {status && (
        <span className="muted small" role="status">
          {status}
        </span>
      )}
    </div>
  )
}

type FillField = components['schemas']['VaultField']

const FIELDS: Record<Item['kind'], [FillField, string][]> = {
  login: [
    ['username', 'username'],
    ['secret', 'password'],
  ],
  secret: [['secret', 'secret']],
  card: [
    ['holder', 'cardholder name'],
    ['number', 'card number'],
    ['expiry', 'expiry MM/YY'],
    ['expiry_month', 'expiry month'],
    ['expiry_year', 'expiry year'],
    ['cvc', 'security code'],
  ],
}
