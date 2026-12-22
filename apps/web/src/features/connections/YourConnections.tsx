import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import { Globe, Terminal } from 'lucide-react'
import { api, failure, ok } from '../../api/client'
import type { Schemas } from '../../api/types'
import { useAgents, useSession, useStanding } from '../../app/queries'
import { Alert, Empty, Skeleton } from '../../components/primitives'
import { McpServers } from '../mcp/McpServers'
import { ItemIcon, VaultItems } from '../vault/VaultItems'
import { ConnectionsPage } from './ConnectionsPage'
import { Mark } from './Mark'
import { MyConnected } from './MyConnected'

type Service = Schemas['SharedService']
export type Tab = 'accounts' | 'mcp' | 'vault'

const TABS: [Tab, string][] = [
  ['accounts', 'Accounts'],
  ['mcp', 'MCP servers'],
  ['vault', 'Vault'],
]

/** What the signed-in person gives their own agents, whatever their role. */
export function YourConnections({ tab }: { tab: Tab }) {
  const session = useSession()
  const standing = useStanding()
  const role = session.data?.role
  if (role === 'guest' || role === 'auditor')
    return (
      <Empty title="You have no connections of your own.">
        {role === 'guest'
          ? 'Guests use the agents they are given. An administrator can make you a member to connect accounts.'
          : 'Auditors read what others do and connect nothing. An administrator can change your role.'}
      </Empty>
    )
  if (!standing.data) return <Skeleton lines={4} />
  return (
    <div className="yours">
      <nav className="tabs" aria-label="Your connections">
        {TABS.map(([id, label]) => (
          <Link
            key={id}
            to="/connections"
            search={id === 'accounts' ? {} : { tab: id }}
            activeOptions={{ exact: true }}
            aria-current={tab === id ? 'page' : undefined}
          >
            {label}
          </Link>
        ))}
      </nav>
      <Panel tab={tab} creates={standing.data.can_create.connections} />
      {role === 'member' && <Shared tab={tab} />}
    </div>
  )
}

function Panel({ tab, creates }: { tab: Tab; creates: boolean }) {
  if (tab === 'vault') return <VaultItems personal />
  if (tab === 'mcp') return <McpServers personal creates={creates} />
  return creates ? <ConnectionsPage personal /> : <MyConnected />
}

const KIND: Record<Tab, string> = {
  accounts: 'connection',
  mcp: 'mcp_server',
  vault: 'vault_item',
}

/** What administrators share that this person's agents can use: names, never settings. */
function Shared({ tab }: { tab: Tab }) {
  const agents = useAgents()
  const services = useQuery({
    queryKey: ['shared-services'],
    queryFn: () => ok(api.GET('/api/shared-services')),
  })
  const shown = services.data?.filter((item) => item.kind === KIND[tab]) ?? []
  const names = (ids: string[]) =>
    ids
      .map((id) => agents.data?.find((agent) => agent.id === id)?.name)
      .filter(Boolean)
      .join(', ')
  if (services.isPending) return null
  return (
    <section className="yours__shared" aria-labelledby="shared-title">
      <h2 id="shared-title" className="platform__h2">
        Shared with your agents
      </h2>
      <Alert>{services.error ? failure(services.error) : ''}</Alert>
      {services.data && shown.length === 0 ? (
        <p className="faint">
          {agents.data?.some((agent) => agent.manages)
            ? 'Administrators share none of these with your agents.'
            : 'Once you manage an agent, what administrators share with it shows here.'}
        </p>
      ) : (
        <ul className="entries" aria-label="Shared with your agents">
          {shown.map((service) => (
            <li className="entry" key={service.id}>
              <ServiceIcon service={service} />
              <div className="entry__main">
                <span className="entry__name">{service.name}</span>
                <span className="entry__detail">
                  Used by {names(service.agents)}
                </span>
              </div>
            </li>
          ))}
        </ul>
      )}
    </section>
  )
}

function ServiceIcon({ service }: { service: Service }) {
  if (service.kind === 'connection') return <Mark id={service.sort} />
  return (
    <span className="entry__icon" aria-hidden="true">
      {service.kind === 'vault_item' ? (
        <ItemIcon kind={service.sort} />
      ) : service.sort === 'stdio' ? (
        <Terminal />
      ) : (
        <Globe />
      )}
    </span>
  )
}
