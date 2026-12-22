import {
  createFileRoute,
  Link,
  Outlet,
  useChildMatches,
  useNavigate,
} from '@tanstack/react-router'
import { ChevronDown, ChevronLeft, Monitor, PanelRight, X } from 'lucide-react'
import { can, type AgentSummary, type Session } from '../api/types'
import { useAgent, useSession, useStanding } from '../app/queries'
import { Cube, moodOf } from '../components/Cube'
import { Empty, Menu, Skeleton } from '../components/primitives'
import { AgentProvider } from '../features/agent/context'
import { Glance } from '../features/agent/Glance'
import { tabsFor, type AgentTab } from '../features/agent/tabs'
import { CreationRequests } from '../features/agent/CreationRequests'
import { CallButton } from '../features/call/CallScreen'
import { Conversation } from '../features/chat/Conversation'
import { useConversation } from '../features/chat/useConversation'
import { LoginBanner } from '../features/desktop/LoginBanner'
import { doingOf } from '../features/agent/doing'
import { FavoriteButton } from '../features/shell/Sidebar'
import { useIsPhone } from '../features/shell/viewport'
import '../features/agent/agent.css'

export const Route = createFileRoute('/_app/agents/$agentId')({
  component: AgentScreen,
})

function AgentScreen() {
  const { agentId } = Route.useParams()
  // Remount per agent so the conversation state starts fresh instead of resetting in effects.
  return <AgentScreenFor key={agentId} agentId={agentId} />
}

function AgentScreenFor({ agentId }: { agentId: string }) {
  const session = useSession()
  const solo = useStanding().data?.solo ?? false
  const { agent, isPending } = useAgent(agentId)
  const phone = useIsPhone()
  const wide = useIsPhone('(min-width: 1360px)')
  const navigate = useNavigate()
  const children = useChildMatches()
  const panelOpen = children.length > 0
  const conversation = useConversation(agentId)
  if (isPending || !session.data)
    return (
      <div className="page__body">
        <Skeleton lines={3} width="40%" />
      </div>
    )
  if (!agent)
    return (
      <Empty title="This agent is unavailable.">
        It may have been retired, or you no longer have access to it.
      </Empty>
    )
  const me = session.data
  const tabs = tabsFor(agent, me, solo)
  const firstTab = tabs[0]
  const readable = can(agent, 'conversation_read', me) || me.administrator
  return (
    <AgentProvider
      value={{
        agent,
        session: me,
        turns: conversation.turns.flatMap((turn) => turn.call?.turns ?? [turn]),
        streaming: conversation.streaming,
        addTurn: conversation.add,
      }}
    >
      <div className="agent-screen" data-panel={panelOpen}>
        <AgentHeader
          agent={agent}
          me={me}
          phone={phone}
          firstTab={wide ? undefined : firstTab}
          panelOpen={panelOpen}
        />
        {can(agent, 'browser_view', me) && (
          <LoginBanner
            agent={agent}
            takeLabel={phone ? 'Open desktop' : 'Take control'}
            onTake={() =>
              void navigate({
                to: '/agents/$agentId/desktop',
                params: { agentId: agent.id },
                search: { take: true },
              })
            }
          />
        )}
        {can(agent, 'conversation_send', me) && (
          <CreationRequests
            agent={agent}
            shownTurns={conversation.turns.flatMap((turn) =>
              (turn.call?.turns ?? [turn]).map((said) => said.id),
            )}
          />
        )}
        <div className="agent-split">
          {readable ? (
            <Conversation
              agent={agent}
              accountId={me.id}
              you={me.login}
              canSend={can(agent, 'conversation_send', me)}
              turns={conversation.turns}
              streaming={conversation.streaming}
              loaded={conversation.loaded}
              readError={conversation.readError}
              add={conversation.add}
              edit={conversation.edit}
              onOpenThread={(turn) =>
                void navigate({
                  to: '/agents/$agentId/thread/$turnId',
                  params: { agentId: agent.id, turnId: turn.id },
                })
              }
            />
          ) : (
            <Empty title="You can see this agent, not its conversation.">
              Ask an administrator for conversation access if you need to read
              or send messages.
            </Empty>
          )}
          <Side agent={agent} tabs={tabs} wide={wide} open={children[0]} />
        </div>
      </div>
    </AgentProvider>
  )
}

/** Beside the conversation: the open page's panel, else who the agent is when there is room. */
function Side({
  agent,
  tabs,
  wide,
  open,
}: {
  agent: AgentSummary
  tabs: AgentTab[]
  wide: boolean
  open: { routeId: string; pathname: string } | undefined
}) {
  if (!open) return wide ? <Glance agent={agent} tabs={tabs} /> : null
  return (
    <aside
      className="panel"
      aria-label="Details"
      data-wide={open.routeId.endsWith('/trace/$turnId') || undefined}
    >
      <div className="panel__head">
        <PanelTabs agentId={agent.id} tabs={tabs} current={open.pathname} />
        <Link
          to="/agents/$agentId"
          params={{ agentId: agent.id }}
          className="btn btn--ghost btn--icon btn--sm"
          aria-label="Back to conversation"
        >
          <X />
        </Link>
      </div>
      <div className="panel__body">
        <Outlet />
      </div>
    </aside>
  )
}

function AgentHeader({
  agent,
  me,
  phone,
  firstTab,
  panelOpen,
}: {
  agent: AgentSummary
  me: Session
  phone: boolean
  firstTab: AgentTab | undefined
  panelOpen: boolean
}) {
  const mood = moodOf(agent)
  return (
    <header className="agent-head">
      {phone && (
        <Link
          to="/"
          className="btn btn--ghost btn--icon"
          aria-label="Back to home"
        >
          <ChevronLeft />
        </Link>
      )}
      <Cube agentId={agent.id} avatar={agent.avatar} mood={mood} size={28} />
      <div className="agent-head__title">
        <h1>{agent.name}</h1>
        <p className="faint small agent-head__doing">
          <span className={`dot dot--${agent.activity}`} />
          <span className="agent-head__status">{doingOf(agent)}</span>
        </p>
      </div>
      <div className="agent-head__actions">
        <FavoriteButton kind="agent" id={agent.id} />
        {can(agent, 'conversation_send', me) &&
          agent.desired_state !== 'retired' && <CallButton agent={agent} />}
        {can(agent, 'browser_view', me) && (
          <Link
            to="/agents/$agentId/desktop"
            params={{ agentId: agent.id }}
            className="btn btn--sm"
            aria-label="Desktop"
          >
            <Monitor />
            <span className="agent-head__word">Desktop</span>
            {agent.desktop_active && (
              <span className="dot dot--working" aria-label="live" />
            )}
          </Link>
        )}
        {firstTab && !panelOpen && (
          <Link
            to={firstTab.to}
            params={{ agentId: agent.id }}
            className="btn btn--sm"
            aria-label="Details"
          >
            <PanelRight />
            <span className="agent-head__word">Details</span>
          </Link>
        )}
      </div>
    </header>
  )
}

function PanelTabs({
  agentId,
  tabs,
  current,
}: {
  agentId: string
  tabs: AgentTab[]
  current: string | undefined
}) {
  const open = tabs.find(
    (tab) =>
      tab.to.replace('$agentId', agentId) === current?.replace(/\/$/, ''),
  )
  return (
    <nav className="panel__tabs" aria-label="Agent details">
      <Menu
        triggerClassName="btn btn--ghost panel__here"
        trigger={
          <>
            {open && <open.icon aria-hidden="true" />}
            {open?.label ?? 'Details'}
            <ChevronDown aria-hidden="true" />
          </>
        }
      >
        {tabs.map(({ to, label, icon: Icon }) => (
          <Link
            key={to}
            to={to}
            params={{ agentId }}
            className="menu__item"
            activeProps={{ 'aria-current': 'page' }}
          >
            <Icon /> {label}
          </Link>
        ))}
      </Menu>
    </nav>
  )
}
