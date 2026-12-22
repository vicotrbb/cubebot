import { useQuery, useQueryClient } from '@tanstack/react-query'
import {
  CreditCard,
  FileUp,
  KeyRound,
  LockKeyhole,
  MoreHorizontal,
  Pencil,
  Plus,
  Trash2,
} from 'lucide-react'
import { useState } from 'react'
import { api, failure, type VaultItem } from '../../api/client'
import {
  Alert,
  confirmAction,
  Dialog,
  Empty,
  Field,
  Menu,
  Skeleton,
  when,
} from '../../components/primitives'
import { answer } from '../connections/api'
import { Reach, SharedNote, useReach } from '../connections/Reach'
import { ImportLogins } from './ImportLogins'
import { expired } from './cards'
import {
  CardFields,
  cardOf,
  LoginFields,
  SecretField,
  TYPABLE,
} from './ItemForm'
import './vault.css'

type Kind = VaultItem['kind']
type Access = VaultItem['access']

/** One person's own items, or the ones administrators share with everyone. */
export function VaultItems({ personal = false }: { personal?: boolean }) {
  const client = useQueryClient()
  const items = useQuery({
    queryKey: ['vault'],
    queryFn: () => answer(api.GET('/api/vault')),
  })
  const [editing, setEditing] = useState<VaultItem | 'new' | null>(null)
  const [importing, setImporting] = useState(false)
  const [shared, setShared] = useState('')
  const [error, setError] = useState('')
  const listed = (items.data ?? []).filter((item) => item.personal === personal)
  const refresh = () => client.invalidateQueries({ queryKey: ['vault'] })
  async function remove(item: VaultItem) {
    const yes = await confirmAction({
      title: `Delete ${item.name}?`,
      body: 'Agents can no longer fill it. This cannot be undone.',
      action: 'Delete',
    })
    if (!yes) return
    setError('')
    try {
      await answer(
        api.DELETE('/api/vault/{item}', {
          params: { path: { item: item.id } },
        }),
      )
      await refresh()
    } catch (error) {
      setError(failure(error))
    }
  }
  const newItem = (
    <div className="actions">
      <button type="button" className="btn" onClick={() => setImporting(true)}>
        <FileUp /> Import from browser
      </button>
      <button
        type="button"
        className="btn btn--primary"
        onClick={() => setEditing('new')}
      >
        <Plus /> New item
      </button>
    </div>
  )
  return (
    <div className="vault-page">
      <div className="vault-page__head">
        <p className="platform__lead">
          {personal
            ? 'Your own logins, secrets and payment cards, for the agents you manage and choose. Agents use them without seeing them, and only you approve a payment with your card.'
            : 'Logins, secrets and payment cards for everyone’s agents, which use them without seeing them. An administrator approves each payment with a shared card. An agent’s own items are on its Vault tab.'}
        </p>
        {listed.length > 0 && newItem}
      </div>
      {items.isPending && <Skeleton lines={3} />}
      <Alert>{items.error ? failure(items.error) : error}</Alert>
      <SharedNote name={shared} page="/platform/vault" />
      {items.data && listed.length === 0 && (
        <Empty
          title={
            personal ? 'Your vault is empty.' : 'The shared vault is empty.'
          }
          action={newItem}
        >
          Save a login or secret, or import the passwords your browser saved,
          then choose the agents that may use them.
        </Empty>
      )}
      {listed.length > 0 && (
        <ul className="entries" aria-label="Vault items">
          {listed.map((item) => (
            <Row
              key={item.id}
              item={item}
              onEdit={() => setEditing(item)}
              onDelete={() => void remove(item)}
            />
          ))}
        </ul>
      )}
      <Dialogs
        personal={personal}
        editing={editing}
        importing={importing}
        onShared={setShared}
        onClose={() => {
          setEditing(null)
          setImporting(false)
        }}
      />
    </div>
  )
}

function Dialogs({
  personal,
  editing,
  importing,
  onShared,
  onClose,
}: {
  personal: boolean
  editing: VaultItem | 'new' | null
  importing: boolean
  onShared: (name: string) => void
  onClose: () => void
}) {
  const client = useQueryClient()
  const existing = editing && editing !== 'new' ? editing : undefined
  const saved = (name: string, everyone: boolean) => {
    onClose()
    onShared(personal && everyone ? name : '')
    void client.invalidateQueries({ queryKey: ['vault'] })
  }
  return (
    <>
      <Dialog
        open={importing}
        title="Import browser passwords"
        onClose={onClose}
      >
        {importing && (
          <ImportLogins
            personal={personal}
            onDone={(everyone) => saved('What you imported', everyone)}
          />
        )}
      </Dialog>
      <Dialog
        open={editing !== null}
        title={existing ? `Edit ${existing.name}` : 'New item'}
        onClose={onClose}
      >
        <VaultItemForm
          existing={existing}
          personal={personal}
          onDone={(item) => saved(item.name, !item.personal)}
          onCancel={onClose}
        />
      </Dialog>
    </>
  )
}

function Row({
  item,
  onEdit,
  onDelete,
}: {
  item: VaultItem
  onEdit: () => void
  onDelete: () => void
}) {
  return (
    <li className="entry">
      <span className="entry__icon" aria-hidden="true">
        <ItemIcon kind={item.kind} />
      </span>
      <div className="entry__main">
        <span className="entry__name">{item.name}</span>
        <ItemDetail item={item} />
        {item.paused.length > 0 && (
          <span className="small mcp-trouble">
            Stopped for an agent you do not manage. Edit to see which.
          </span>
        )}
        {item.hidden.length > 0 && (
          <span className="small mcp-trouble">
            An agent’s apps use another secret of this name instead. Rename
            yours to use both.
          </span>
        )}
      </div>
      <div className="entry__meta">
        <span className="chip">{accessLabel(item.access)}</span>
        <span className="vault-filled">
          {item.last_used_at
            ? `Filled ${when(item.last_used_at)}`
            : 'Never filled'}
        </span>
        <Menu
          className="menu--right"
          trigger={<MoreHorizontal />}
          triggerClassName="btn btn--ghost btn--icon btn--sm"
          label={`Actions for ${item.name}`}
        >
          <button type="button" className="menu__item" onClick={onEdit}>
            <Pencil /> Edit
          </button>
          <button
            type="button"
            className="menu__item menu__item--danger"
            onClick={onDelete}
          >
            <Trash2 /> Delete
          </button>
        </Menu>
      </div>
    </li>
  )
}

const ICONS: Record<string, typeof KeyRound> = {
  login: KeyRound,
  card: CreditCard,
}

export function ItemIcon({ kind }: { kind: string }) {
  const Icon = ICONS[kind] ?? LockKeyhole
  return <Icon />
}

export function ItemDetail({
  item,
}: {
  item: Pick<
    VaultItem,
    'kind' | 'username' | 'site' | 'brand' | 'last4' | 'expires'
  >
}) {
  if (item.kind === 'login')
    return (
      <span className="entry__detail">
        {item.username} on {item.site}
      </span>
    )
  if (item.kind === 'secret')
    return (
      <span className="entry__detail">
        {item.site ? `Secret, sent by apps to ${item.site}` : 'Secret'}
      </span>
    )
  const lapsed = expired(item.expires ?? '')
  return (
    <span className="entry__detail card-detail">
      <span>{item.brand}</span>
      <span className="tabular" aria-label={`ending ${item.last4}`}>
        •••• {item.last4}
      </span>
      <span className="tabular">
        {lapsed ? (
          <span className="chip chip--danger">Expired {item.expires}</span>
        ) : (
          `Expires ${item.expires}`
        )}
      </span>
    </span>
  )
}

function accessLabel(access: Access) {
  if (access.mode === 'all_agents') return 'All agents'
  const count = access.agents.length
  if (count === 0) return 'No agents yet'
  return count === 1 ? '1 agent' : `${count} agents`
}

function VaultItemForm({
  existing,
  personal,
  onDone,
  onCancel,
}: {
  existing: VaultItem | undefined
  personal: boolean
  onDone: (saved: VaultItem) => void
  onCancel: () => void
}) {
  const reach = useReach(personal, existing)
  const [kind, setKind] = useState<Kind>(existing?.kind ?? 'login')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  async function save(form: HTMLFormElement) {
    const data = new FormData(form)
    const card = cardOf(data, kind, existing)
    if (typeof card === 'string') return setError(card)
    const text = (name: string) => String(data.get(name) ?? '')
    const [secret, username] = [text('secret'), text('username')]
    if (!TYPABLE.test(secret) || !TYPABLE.test(username))
      return setError(
        'The desktop types only printable ASCII and spaces; remove other characters.',
      )
    const body = {
      agent: null,
      kind,
      name: text('name'),
      site: kind === 'card' ? null : text('site').trim() || null,
      username: kind === 'login' ? username : null,
      secret: secret || null,
      ...reach.body,
      card,
    }
    setBusy(true)
    setError('')
    try {
      const saved = await (existing
        ? answer(
            api.PUT('/api/vault/{item}', {
              params: { path: { item: existing.id } },
              body,
            }),
          )
        : answer(api.POST('/api/vault', { body })))
      if (saved) onDone(saved)
    } catch (error) {
      setError(failure(error))
    } finally {
      setBusy(false)
    }
  }
  return (
    <form
      className="form"
      onSubmit={(event) => {
        event.preventDefault()
        void save(event.currentTarget)
      }}
    >
      <KindChoice value={kind} locked={Boolean(existing)} onPick={setKind} />
      <Field label="Name">
        <input
          name="name"
          required
          maxLength={255}
          placeholder={PLACEHOLDERS[kind]}
          defaultValue={existing?.name ?? ''}
        />
      </Field>
      {kind === 'login' && <LoginFields existing={existing} site={undefined} />}
      {kind === 'card' ? (
        <CardFields existing={existing} />
      ) : (
        <SecretField kind={kind} existing={existing} />
      )}
      <Reach {...reach} legend="Who may fill it" />
      <Alert>{error}</Alert>
      <div className="actions">
        <button className="btn btn--primary" disabled={busy}>
          {busy ? 'Saving…' : existing ? 'Save changes' : 'Save item'}
        </button>
        <button type="button" className="btn btn--ghost" onClick={onCancel}>
          Cancel
        </button>
      </div>
    </form>
  )
}

const PLACEHOLDERS: Record<Kind, string> = {
  login: 'GitHub',
  secret: 'Deploy token',
  card: 'Virtual card',
}

function KindChoice({
  value,
  locked,
  onPick,
}: {
  value: Kind
  locked: boolean
  onPick: (kind: Kind) => void
}) {
  if (locked) return null
  return (
    <div className="tabs" role="radiogroup" aria-label="Kind">
      {(
        [
          ['login', 'Login'],
          ['secret', 'Secret'],
          ['card', 'Payment card'],
        ] as const
      ).map(([kind, label]) => (
        <button
          key={kind}
          type="button"
          role="radio"
          aria-checked={value === kind}
          onClick={() => onPick(kind)}
        >
          {label}
        </button>
      ))}
    </div>
  )
}
