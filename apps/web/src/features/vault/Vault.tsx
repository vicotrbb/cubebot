import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { type ReactNode, useState } from 'react'
import { api, failure, ok } from '../../api/client'
import type { AgentSummary, Schemas } from '../../api/types'
import { useSession } from '../../app/queries'
import { Alert, Empty, Skeleton, when } from '../../components/primitives'
import { agentVault, ItemForm } from './ItemForm'
import { ItemDetail } from './VaultItems'

type Item = Schemas['AgentVaultItem']

/** The agent's own items; what people give it is switched on its Connections tab. */
export function Vault({ agent }: { agent: AgentSummary }) {
  const items = useQuery({
    queryKey: ['agent-vault', agent.id],
    queryFn: () => agentVault(agent.id),
  })
  const [editing, setEditing] = useState<Item | 'new' | null>(null)
  const [error, setError] = useState('')
  const edits = agent.capabilities.includes('browser_control')
  const own = items.data?.filter((item) => item.own) ?? []
  const given = items.data?.filter((item) => !item.own && item.enabled) ?? []
  async function remove(item: Item) {
    setError('')
    try {
      const params = { path: { item: item.id } }
      await ok(api.DELETE('/api/vault/{item}', { params }))
      await items.refetch()
    } catch (error) {
      setError(failure(error))
    }
  }
  return (
    <>
      <section className="panel__section">
        <h2>Vault</h2>
        <p className="panel__lead">
          The agent types these into its desktop without seeing them. Secrets
          are never shown again after saving, and a card is typed only after a
          person approves each payment.
        </p>
        {!editing && edits && (
          <div className="actions">
            <button
              type="button"
              className="btn btn--primary btn--sm"
              onClick={() => setEditing('new')}
            >
              New item
            </button>
          </div>
        )}
        {editing && (
          <ItemForm
            agent={agent}
            existing={editing === 'new' ? undefined : editing}
            onDone={() => {
              setEditing(null)
              void items.refetch()
            }}
          />
        )}
        <Alert>{items.error ? failure(items.error) : error}</Alert>
      </section>
      <section className="panel__section">
        <h3>{agent.name}’s own</h3>
        {items.isPending && <Skeleton lines={2} />}
        {items.data && own.length === 0 && (
          <Empty title="No items of its own yet." />
        )}
        <ul className="list">
          {own.map((item) => (
            <Row key={item.id} item={item}>
              {edits && (
                <div className="actions" style={{ marginTop: 6 }}>
                  <button
                    type="button"
                    className="link-btn small"
                    onClick={() => setEditing(item)}
                  >
                    Edit
                  </button>
                  <button
                    type="button"
                    className="link-btn small"
                    onClick={() => void remove(item)}
                  >
                    Delete
                  </button>
                </div>
              )}
            </Row>
          ))}
        </ul>
      </section>
      <section className="panel__section">
        <h3>Given to {agent.name}</h3>
        <p className="panel__lead">
          Items people and administrators let it use.{' '}
          <Link
            to="/agents/$agentId/connections"
            params={{ agentId: agent.id }}
          >
            Choose them in Connections
          </Link>
        </p>
        <ul className="list">
          {given.map((item) => (
            <Row key={item.id} item={item} />
          ))}
        </ul>
      </section>
    </>
  )
}

function Row({ item, children }: { item: Item; children?: ReactNode }) {
  const me = useSession().data?.id
  const theirs = item.owner === me ? 'Yours' : 'Someone’s own'
  const from = item.personal ? theirs : 'Shared'
  return (
    <li>
      <div className="title">
        {item.name}
        <span className="chip">{item.kind}</span>
      </div>
      {(item.site || item.last4) && item.kind !== 'secret' && (
        <p className="small muted">
          <ItemDetail item={item} />
        </p>
      )}
      <p className="small faint">
        {item.own ? 'This agent only' : from}
        {item.last_used_at && `, last filled ${when(item.last_used_at)}`}
      </p>
      {children}
    </li>
  )
}
