import { useQuery } from '@tanstack/react-query'
import { Search } from 'lucide-react'
import { useCallback, useMemo, useState } from 'react'
import { api, failure } from '../../api/client'
import { Alert, Skeleton, Status, when } from '../../components/primitives'
import { answer, CATALOG_KEY, CONNECTIONS_KEY, Personal } from './api'
import { Mark } from './Mark'
import {
  CATEGORIES,
  type Category,
  type Connection,
  type Manifest,
  categories,
  matches,
  standing,
} from './model'
import { SharedNote, useReturn } from './Reach'
import { Sheet } from './Sheet'
import './connections.css'

export function ConnectionsPage({ personal = false }: { personal?: boolean }) {
  const catalog = useQuery({
    queryKey: CATALOG_KEY,
    queryFn: () => answer(api.GET('/api/connectors')),
    staleTime: Infinity,
  })
  const connections = useQuery({
    queryKey: CONNECTIONS_KEY,
    queryFn: () => answer(api.GET('/api/connections')),
    // Health checks and renewals change status without anyone touching this page.
    refetchInterval: 30_000,
  })
  const [query, setQuery] = useState('')
  const [category, setCategory] = useState<Category | null>(null)
  const [open, setOpen] = useState<{ id: string; account?: string } | null>(
    null,
  )
  const [returned, setReturned] = useState({ text: '', failed: false })
  const [shared, setShared] = useState('')
  const onReturn = useCallback((saved?: Connection, problem = '') => {
    if (saved) setOpen({ id: saved.connector, account: saved.id })
    const text = saved ? `Signed in as ${saved.account ?? saved.slug}.` : ''
    setReturned({ text: problem || text, failed: Boolean(problem) })
  }, [])
  useReturn(connections.data ?? undefined, onReturn)

  const connectors = catalog.data?.connectors ?? []
  const byConnector = useMemo(() => {
    const grouped = new Map<string, Connection[]>()
    for (const c of connections.data ?? [])
      if (c.personal === personal)
        grouped.set(c.connector, [...(grouped.get(c.connector) ?? []), c])
    return grouped
  }, [connections.data, personal])
  const shown = connectors.filter((m) => matches(m, query, category))
  const opened = connectors.find((m) => m.id === open?.id)

  return (
    <Personal.Provider value={personal}>
      <div className="connectors">
        <p className="platform__lead">
          {personal
            ? 'Your own accounts, such as your mailbox or your repositories, for the agents you manage and choose. Agents never see a password or token.'
            : 'Accounts everyone’s agents act through, such as a team mailbox or a repository. Every agent can use one unless you limit it. Accounts for your own agents only belong in Your connections.'}
        </p>
        <Notices
          returned={returned}
          error={catalog.error ?? connections.error}
        />
        <SharedNote name={shared} page="/platform/connections" />
        <Toolbar
          connectors={connectors}
          query={query}
          category={category}
          onQuery={setQuery}
          onCategory={setCategory}
        />
        {catalog.isPending && <Skeleton lines={4} />}
        {catalog.data && shown.length === 0 && (
          <p className="connectors__none">
            Nothing matches “{query}”. Try a product such as Gmail, or the
            generic HTTP API for any other service.
          </p>
        )}
        <ul className="connectors__grid" aria-label="Connectors">
          {shown.map((manifest) => (
            <Card
              key={manifest.id}
              manifest={manifest}
              connections={byConnector.get(manifest.id) ?? []}
              onOpen={() => setOpen({ id: manifest.id })}
            />
          ))}
        </ul>
        {opened && catalog.data && (
          <Sheet
            catalog={catalog.data}
            manifest={opened}
            connections={byConnector.get(opened.id) ?? []}
            all={connections.data ?? []}
            focus={open?.account}
            onShared={(connection) => {
              setShared(connection.slug)
              setOpen(null)
            }}
            onClose={() => setOpen(null)}
          />
        )}
      </div>
    </Personal.Provider>
  )
}

function Notices({
  returned,
  error,
}: {
  returned: { text: string; failed: boolean }
  error: unknown
}) {
  return (
    <>
      <Status>{returned.failed ? '' : returned.text}</Status>
      <Alert>{returned.failed ? returned.text : ''}</Alert>
      <Alert>{error ? failure(error) : ''}</Alert>
    </>
  )
}

function Toolbar({
  connectors,
  query,
  category,
  onQuery,
  onCategory,
}: {
  connectors: Manifest[]
  query: string
  category: Category | null
  onQuery: (query: string) => void
  onCategory: (category: Category | null) => void
}) {
  return (
    <div className="connectors__bar">
      <label className="connectors__search">
        <Search aria-hidden="true" />
        <input
          type="search"
          placeholder="Search connectors and tools"
          aria-label="Search connectors and tools"
          value={query}
          onChange={(event) => onQuery(event.target.value)}
        />
      </label>
      <div
        className="tabs connectors__filters"
        role="group"
        aria-label="Categories"
      >
        <button
          type="button"
          aria-pressed={category === null}
          onClick={() => onCategory(null)}
        >
          All
        </button>
        {categories(connectors).map((id) => (
          <button
            key={id}
            type="button"
            aria-pressed={category === id}
            onClick={() => onCategory(category === id ? null : id)}
          >
            {CATEGORIES[id]}
          </button>
        ))}
      </div>
    </div>
  )
}

function Card({
  manifest,
  connections,
  onOpen,
}: {
  manifest: Manifest
  connections: Connection[]
  onOpen: () => void
}) {
  const { tone, text } = standing(connections, when)
  return (
    <li>
      <button
        type="button"
        className="connector"
        data-tone={tone}
        onClick={onOpen}
      >
        <span className="connector__head">
          <Mark id={manifest.id} />
          <span className="connector__name">{manifest.name}</span>
        </span>
        <span className="connector__description">{manifest.description}</span>
        <span className="connector__standing">
          {tone !== 'none' && (
            <span className="connector__dot" aria-hidden="true" />
          )}
          <span className="connector__status">{text}</span>
        </span>
      </button>
    </li>
  )
}
