import { Link, useRouterState } from '@tanstack/react-router'
import { ChevronDown } from 'lucide-react'
import type { ReactNode } from 'react'
import { useSession } from '../../app/queries'
import { Empty, Menu } from '../../components/primitives'
import { settingsFor, settingsPages } from './settings'
import { useIsPhone } from './viewport'

/** One settings page beside the menu of every page this person may open. */
export function SettingsFrame({
  className = '',
  children,
}: {
  className?: string
  children: ReactNode
}) {
  const session = useSession()
  const phone = useIsPhone()
  const path = useRouterState({ select: (state) => state.location.pathname })
  const here = path.replace(/\/$/, '')
  const role = session.data?.role
  const groups = settingsFor(role)
  const title = settingsPages.find(([to]) => to === here)?.[1] ?? 'Settings'
  const open =
    !session.data ||
    !here.startsWith('/platform/') ||
    groups.some(({ pages }) => pages.some(([to]) => to === here))
  const menu = groups.map((group) => (
    <section key={group.title} aria-label={group.title}>
      <p className="settings-nav__group">{group.title}</p>
      {group.pages.map(([to, label]) => (
        <Link key={to} to={to} activeProps={{ 'aria-current': 'page' }}>
          {label}
        </Link>
      ))}
    </section>
  ))
  return (
    <div className="settings-frame">
      <nav className="settings-nav" aria-label="Settings">
        {phone ? (
          <Menu
            triggerClassName="btn btn--ghost settings-nav__open"
            trigger={
              <>
                Settings <ChevronDown aria-hidden="true" />
              </>
            }
          >
            {menu}
          </Menu>
        ) : (
          menu
        )}
      </nav>
      <div className="page">
        <header className="page__head">
          <h1>{title}</h1>
        </header>
        <div className={`page__body ${className}`}>
          {open ? (
            children
          ) : (
            <Empty title="This page is for administrators.">
              {role === 'auditor' &&
                'As an auditor you can read People, Groups and access, Ownership, the Audit log and Health.'}
            </Empty>
          )}
        </div>
      </div>
    </div>
  )
}
