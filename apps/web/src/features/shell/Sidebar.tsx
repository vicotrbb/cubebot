import { Link, useRouterState } from '@tanstack/react-router'
import {
  BookOpen,
  CalendarDays,
  ChevronDown,
  Folder,
  Hash,
  House,
  Inbox,
  LayoutGrid,
  Library,
  ListChecks,
  Megaphone,
  Plus,
  Settings,
  ShieldCheck,
  Star,
  UsersRound,
  Video,
  type LucideIcon,
} from 'lucide-react'
import { useState, type ReactNode } from 'react'
import type { AgentSummary, RoomSummary, Schemas } from '../../api/types'
import {
  notRetired,
  reachable,
  unread,
  useActivity,
  useAgents,
  useBroadcasts,
  useInstallation,
  usePreferences,
  useRooms,
  useSavePreferences,
  useSession,
  useStanding,
  useTasks,
  useTeams,
  useUnreadActivity,
} from '../../app/queries'
import { agentHover, taskHover } from '../../components/agentHover'
import { Cube, moodOf } from '../../components/Cube'
import { doingOf } from '../agent/doing'
import { isRunning, pileOf, titleOf } from '../tasks/status'
import { TaskMark } from '../tasks/TaskMark'
import '../tasks/tasks.css'
import { notifying } from '../watchdog/model'
import { AccountMenu, agentLimit, NewMenu } from './Menus'
import { UpdateHint } from './UpdateHint'

const TASK_TREE = 'task-tree'

export const ACTIVITY: Record<string, string> = {
  working: 'Working',
  dreaming: 'Dreaming',
  idle: 'Idle',
  sleeping: 'Sleeping',
  stopped: 'Stopped',
  unscheduled: 'Waiting for room',
  retired: 'Retired',
}

type Standing = Schemas['Standing']

type Place = { to: string; label: string; icon: LucideIcon }

const LIBRARY: Place[] = [
  { to: '/apps', label: 'Apps', icon: LayoutGrid },
  { to: '/files', label: 'Files', icon: Folder },
  { to: '/skills', label: 'Skills', icon: BookOpen },
  { to: '/kb', label: 'Knowledge base', icon: Library },
]

/** Settings pages that live outside `/platform`. */
const OWN_SETTINGS = ['/you', '/connections']

/** One page in the sidebar; folded to the rail, only its icon and its count stay in sight. */
function PlaceRow({
  to,
  label,
  icon: Icon,
  exact = false,
  fresh = false,
  here = false,
  children,
}: Place & {
  exact?: boolean
  fresh?: boolean
  here?: boolean
  children?: ReactNode
}) {
  return (
    <Link
      to={to}
      className={fresh ? 'row row--page unread' : 'row row--page'}
      activeOptions={{ exact, includeSearch: false }}
      activeProps={{ 'aria-current': 'page' }}
      {...(here ? { 'aria-current': 'page' as const } : {})}
    >
      <Icon className="row__icon" />
      <span className="row__label">{label}</span>
      {children}
    </Link>
  )
}

export function Sidebar({ page = false }: { page?: boolean }) {
  const installation = useInstallation()
  const standing = useStanding().data
  const attention = useUnreadActivity()
  const name = installation.data?.name ?? 'Cubebot'
  const tip = useRailTip()
  const path = useRouterState({ select: (state) => state.location.pathname })
  return (
    <aside
      id="sidebar"
      className={page ? 'sidebar sidebar--page' : 'sidebar'}
      aria-label="Sidebar"
      {...(page ? {} : tip.handlers)}
    >
      {page && <h1 className="sr-only">Browse</h1>}
      <header className="sidebar__head">
        <Link to="/" className="sidebar__brand" aria-label={`${name}, home`}>
          <BrandCube attention={attention} />
          <span className="sidebar__name">{name}</span>
        </Link>
        {page && <NewMenu />}
      </header>
      <nav className="sidebar__scroll" aria-label="Workspace">
        <div className="sidebar__group">
          <PlaceRow to="/" label="Home" icon={House} exact />
          <PlaceRow to="/activity" label="Activity" icon={Inbox}>
            {attention > 0 && <span className="row__badge">{attention}</span>}
          </PlaceRow>
          <TasksRow />
          <PlaceRow to="/calendar" label="Calendar" icon={CalendarDays} />
          <PlaceRow to="/meetings" label="Meetings" icon={Video} />
        </div>
        <div className="sidebar__group">
          {LIBRARY.map((place) => (
            <PlaceRow key={place.to} {...place} />
          ))}
        </div>
        <Favorites />
        <AgentsSection standing={standing} />
        <RoomsSection creatable={Boolean(standing?.can_create.rooms)} />
        <TeamsSection creatable={Boolean(standing?.can_create.teams)} />
      </nav>
      <UpdateHint />
      <nav className="sidebar__pinned" aria-label="Operations">
        <Overseen />
        <PlaceRow
          to="/platform"
          label="Settings"
          icon={Settings}
          here={OWN_SETTINGS.includes(path)}
        />
      </nav>
      {page && (
        <footer className="sidebar__foot">
          <AccountMenu up />
        </footer>
      )}
      {tip.shown && (
        <span
          className="rail-tip"
          style={{ top: tip.shown.top }}
          aria-hidden="true"
        >
          {tip.shown.text}
        </span>
      )}
    </aside>
  )
}

/** Names what the pointer or focus is on while the sidebar is folded; agents and tasks show their card instead. */
function useRailTip() {
  const [shown, setShown] = useState<{ text: string; top: number } | null>(null)
  const show = (event: { target: EventTarget }) => {
    const row = (event.target as Element).closest('.row')
    const label = row?.querySelector('.row__label')
    if (!row || !label || row.matches('.row--agent')) return setShown(null)
    const box = row.getBoundingClientRect()
    setShown({
      text: label.textContent ?? '',
      top: box.top + box.height / 2,
    })
  }
  const hide = () => setShown(null)
  return {
    shown,
    handlers: {
      onPointerOver: show,
      onPointerLeave: hide,
      onFocus: show,
      onBlur: hide,
      onClick: hide,
    },
  }
}

/** Cubebot's own cube: its eyes follow you, it works while any agent works and looks up when something needs you. */
function BrandCube({ attention }: { attention: number }) {
  const agents = reachable(useAgents().data)
  const busy = agents.some((agent) => agent.activity === 'working')
  const mood = attention > 0 ? 'waiting' : busy ? 'working' : 'idle'
  return <Cube mood={mood} size={28} follow className="sidebar__mark" />
}

/** What administrators run and auditors read. */
function Overseen() {
  const role = useSession().data?.role
  if (role !== 'administrator' && role !== 'auditor') return null
  return (
    <>
      <BroadcastRow />
      <WatchdogRow />
    </>
  )
}

function WatchdogRow() {
  const findings = notifying(useActivity().data)
  return (
    <PlaceRow to="/watchdog" label="Watchdog" icon={ShieldCheck}>
      {findings > 0 && (
        <span className="row__badge" title="Findings that need you">
          {findings}
        </span>
      )}
    </PlaceRow>
  )
}

function TasksRow() {
  const tasks = useTasks()
  const preferences = usePreferences()
  const save = useSavePreferences()
  const running = tasks.data?.filter(isRunning) ?? []
  const waiting = running.filter((task) => pileOf(task) === 'needs_you').length
  const collapsed = preferences.data?.collapsed.includes(TASK_TREE) ?? false
  return (
    <>
      <div className="row-tree">
        <PlaceRow to="/tasks" label="Tasks" icon={ListChecks} exact>
          {waiting > 0 && (
            <span className="row__badge" title="Tasks that need you">
              {waiting}
            </span>
          )}
        </PlaceRow>
        {running.length > 0 && (
          <button
            type="button"
            className="row-tree__toggle"
            aria-expanded={!collapsed}
            aria-controls="task-tree"
            aria-label={`${collapsed ? 'Show' : 'Hide'} ${running.length} running ${running.length === 1 ? 'task' : 'tasks'}`}
            onClick={() => {
              const current = preferences.data
              if (!current) return
              save.mutate({
                ...current,
                collapsed: collapsed
                  ? current.collapsed.filter((item) => item !== TASK_TREE)
                  : [...current.collapsed, TASK_TREE],
              })
            }}
          >
            <ChevronDown />
          </button>
        )}
      </div>
      {running.length > 0 && !collapsed && (
        <ul id="task-tree" className="task-tree">
          {running.map((task) => (
            <li key={task.id}>
              <Link
                to="/tasks/$taskId"
                params={{ taskId: task.id }}
                className="row row--page"
                activeProps={{ 'aria-current': 'page' }}
                {...taskHover(task.id)}
              >
                <TaskMark task={task} />
                <span className="row__label">{titleOf(task)}</span>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </>
  )
}

function BroadcastRow() {
  const feed = useBroadcasts(true)
  const last = feed.data?.messages.at(-1)?.sequence ?? 0
  const fresh = last > (feed.data?.read_sequence ?? 0)
  return (
    <PlaceRow to="/broadcast" label="Broadcast" icon={Megaphone} fresh={fresh}>
      {fresh && <span className="row__dot" aria-label="New broadcasts" />}
    </PlaceRow>
  )
}

function Favorites() {
  const agents = useAgents()
  const rooms = useRooms()
  const preferences = usePreferences()
  const favorites = preferences.data?.favorites ?? []
  const favoriteAgents = favorites
    .filter((item) => item.kind === 'agent')
    .map((item) =>
      notRetired(agents.data).find((agent) => agent.id === item.id),
    )
    .filter((agent): agent is AgentSummary => Boolean(agent))
  const favoriteRooms = favorites
    .filter((item) => item.kind === 'room')
    .map((item) => live(rooms.data).find((room) => room.id === item.id))
    .filter((room): room is RoomSummary => Boolean(room))
  if (favoriteAgents.length === 0 && favoriteRooms.length === 0) return null
  return (
    <Section id="favorites" title="Favorites">
      {favoriteAgents.map((agent) => (
        <AgentRow key={agent.id} agent={agent} />
      ))}
      {favoriteRooms.map((room) => (
        <RoomRow key={room.id} room={room} />
      ))}
    </Section>
  )
}

function AgentsSection({ standing }: { standing: Standing | undefined }) {
  const agents = useAgents()
  const creatable = Boolean(standing?.can_create.agents)
  const limit = agentLimit(standing)
  return (
    <Section
      id="agents"
      title="Agents"
      label="Agents"
      add={
        creatable || limit
          ? { to: '/agents/new', label: 'Add agent', unavailable: limit }
          : undefined
      }
    >
      {agents.isPending && <RowSkeleton />}
      {agents.isSuccess && reachable(agents.data).length === 0 && (
        <p className="row row--note faint">
          {creatable ? 'No agents yet.' : 'No agents shared with you.'}
        </p>
      )}
      {reachable(agents.data).map((agent) => (
        <AgentRow key={agent.id} agent={agent} />
      ))}
    </Section>
  )
}

function TeamsSection({ creatable }: { creatable: boolean }) {
  const teams = useTeams()
  if (teams.data?.length === 0 && !creatable) return null
  return (
    <Section
      id="teams"
      title="Teams"
      label="Teams"
      add={creatable ? { to: '/teams/new', label: 'Add team' } : undefined}
    >
      {teams.data?.length === 0 && (
        <p className="row row--note faint">No teams yet.</p>
      )}
      {teams.data?.map((team) => (
        <Link
          key={team.id}
          to="/teams/$teamId"
          params={{ teamId: team.id }}
          className="row row--team"
          activeProps={{ 'aria-current': 'page' }}
        >
          <UsersRound className="row__icon" />
          <span className="row__label">{team.name}</span>
          <span className="faint small tabular">{team.members.length}</span>
        </Link>
      ))}
    </Section>
  )
}

function RoomsSection({ creatable }: { creatable: boolean }) {
  const rooms = useRooms()
  return (
    <Section
      id="rooms"
      title="Rooms"
      label="Rooms"
      add={creatable ? { to: '/rooms/new', label: 'Add room' } : undefined}
    >
      {live(rooms.data).length === 0 && rooms.isSuccess && (
        <p className="row row--note faint">No rooms yet.</p>
      )}
      {live(rooms.data).map((room) => (
        <RoomRow key={room.id} room={room} />
      ))}
    </Section>
  )
}

function Section({
  id,
  title,
  label,
  add,
  children,
}: {
  id: string
  title: string
  label?: string
  add?: Add | undefined
  children: ReactNode
}) {
  const preferences = usePreferences()
  const save = useSavePreferences()
  const collapsed = preferences.data?.collapsed.includes(id) ?? false
  return (
    <section className="section">
      <div className="section__bar">
        <button
          type="button"
          className="section__head"
          aria-expanded={!collapsed}
          onClick={() => {
            const current = preferences.data
            if (!current) return
            save.mutate({
              ...current,
              collapsed: collapsed
                ? current.collapsed.filter((item) => item !== id)
                : [...current.collapsed, id],
            })
          }}
        >
          <ChevronDown
            className={collapsed ? 'section__chev collapsed' : 'section__chev'}
          />
          {title}
        </button>
        {add && <AddButton add={add} />}
      </div>
      {!collapsed && (
        <div
          className="section__body"
          role="navigation"
          aria-label={label ?? title}
        >
          {children}
        </div>
      )}
    </section>
  )
}

type Add = {
  to: '/agents/new' | '/rooms/new' | '/teams/new'
  label: string
  /** Shown instead of creating, such as at the member agent limit. */
  unavailable?: string | null
}

/** Stays focusable when unavailable so the reason reaches keyboard and screen-reader users too. */
function AddButton({ add }: { add: Add }) {
  if (add.unavailable)
    return (
      <button
        type="button"
        className="btn btn--ghost btn--icon btn--sm section__add"
        aria-disabled="true"
        aria-label={`${add.label}: ${add.unavailable}`}
        title={add.unavailable}
      >
        <Plus />
      </button>
    )
  return (
    <Link
      to={add.to}
      className="btn btn--ghost btn--icon btn--sm section__add"
      aria-label={add.label}
      title={add.label}
    >
      <Plus />
    </Link>
  )
}

function AgentRow({ agent }: { agent: AgentSummary }) {
  const mood = moodOf(agent)
  const fresh = unread(agent)
  return (
    <Link
      to="/agents/$agentId"
      params={{ agentId: agent.id }}
      className={fresh ? 'row row--agent unread' : 'row row--agent'}
      data-activity={agent.activity}
      activeProps={{ 'aria-current': 'page' }}
      {...agentHover(agent.id)}
    >
      <Cube avatar={agent.avatar} mood={mood} size={24} />
      <span className="row__text">
        <span className="row__label">{agent.name}</span>
        <span className="row__doing">{doingOf(agent)}</span>
      </span>
      {(agent.pending_login || agent.pending_creations > 0) && (
        <span className="row__flag">Needs you</span>
      )}
      <span
        className={`dot dot--${agent.activity}`}
        title={ACTIVITY[agent.activity] ?? agent.activity}
      />
    </Link>
  )
}

function RoomRow({ room }: { room: RoomSummary }) {
  const fresh = unread(room)
  return (
    <Link
      to="/rooms/$roomId"
      params={{ roomId: room.id }}
      className={fresh ? 'row row--room unread' : 'row row--room'}
      activeProps={{ 'aria-current': 'page' }}
    >
      {room.team ? (
        <UsersRound className="row__icon" aria-label="Team room" />
      ) : (
        <Hash className="row__icon" />
      )}
      <span className="row__mono" aria-hidden="true">
        {room.name.slice(0, 2)}
      </span>
      <span className="row__label">{room.name}</span>
      {room.team && <span className="row__hint">team</span>}
      <span className="faint small tabular">{room.members.length}</span>
    </Link>
  )
}

/** Archived rooms are listed for administrators and auditors who could read them, only to open their history. */
function live(rooms: RoomSummary[] = []) {
  return rooms.filter((room) => !room.archived)
}

function RowSkeleton() {
  return (
    <div className="row row--note" aria-hidden="true">
      <span className="skeleton" style={{ width: '70%' }} />
    </div>
  )
}

export function FavoriteButton({
  kind,
  id,
}: {
  kind: 'agent' | 'room'
  id: string
}) {
  const preferences = usePreferences()
  const save = useSavePreferences()
  const current = preferences.data
  const starred = current?.favorites.some(
    (item) => item.kind === kind && item.id === id,
  )
  return (
    <button
      type="button"
      className="btn btn--ghost btn--icon"
      aria-pressed={starred}
      aria-label={starred ? 'Remove from favorites' : 'Add to favorites'}
      title={starred ? 'Remove from favorites' : 'Add to favorites'}
      onClick={() => {
        if (!current) return
        save.mutate({
          ...current,
          favorites: starred
            ? current.favorites.filter(
                (item) => !(item.kind === kind && item.id === id),
              )
            : [...current.favorites, { kind, id }],
        })
      }}
    >
      <Star fill={starred ? 'currentColor' : 'none'} />
    </button>
  )
}
