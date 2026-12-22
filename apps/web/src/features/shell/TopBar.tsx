import { Link, useRouterState } from '@tanstack/react-router'
import { PanelLeft, Search } from 'lucide-react'
import { useAgents, useRooms, useTasks, useTeams } from '../../app/queries'
import { crumbs } from '../../app/title'
import { titleOf } from '../tasks/status'
import { AccountMenu, NewMenu } from './Menus'

/** The one bar every page shares: where you are, search, and what is yours. */
export function TopBar({
  folded,
  onFold,
  onSearch,
}: {
  folded: boolean
  onFold: () => void
  onSearch: () => void
}) {
  return (
    <header className="topbar">
      <div className="topbar__left">
        <button
          type="button"
          className="btn btn--ghost btn--icon btn--sm"
          aria-label={folded ? 'Open the sidebar' : 'Fold the sidebar'}
          title={`${folded ? 'Open' : 'Fold'} the sidebar  ⌘\\`}
          aria-expanded={!folded}
          aria-controls="sidebar"
          onClick={onFold}
        >
          <PanelLeft />
        </button>
        <Trail />
      </div>
      <button type="button" className="topbar__search" onClick={onSearch}>
        <Search aria-hidden="true" />
        <span>Search or jump to…</span>
        <kbd>⌘K</kbd>
      </button>
      <div className="topbar__right">
        <NewMenu />
        <AccountMenu />
      </div>
    </header>
  )
}

function Trail() {
  const path = useRouterState({ select: (state) => state.location.pathname })
  const agents = useAgents().data ?? []
  const rooms = useRooms().data ?? []
  const teams = useTeams().data ?? []
  const tasks = useTasks().data ?? []
  const trail = crumbs(path, [
    ...agents,
    ...rooms,
    ...teams,
    ...tasks.map((task) => ({ id: task.id, name: titleOf(task) })),
  ])
  return (
    <nav aria-label="Breadcrumb" className="trail">
      <ol>
        {trail.map(({ label, to }, index) => (
          <li key={label + index}>
            {index === trail.length - 1 ? (
              <span aria-current="page">{label}</span>
            ) : to ? (
              <Link to={to} activeOptions={{ exact: true }}>
                {label}
              </Link>
            ) : (
              <span>{label}</span>
            )}
          </li>
        ))}
      </ol>
    </nav>
  )
}
