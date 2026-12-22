import { Link, useNavigate } from '@tanstack/react-router'
import {
  LogOut,
  Moon,
  Plus,
  Settings,
  Sun,
  SunMoon,
  UserRound,
} from 'lucide-react'
import { useState } from 'react'
import type { Schemas } from '../../api/types'
import {
  signOut,
  usePreferences,
  useSavePreferences,
  useSession,
  useStanding,
} from '../../app/queries'
import { applyTheme, type Theme } from '../../app/theme'
import { PersonAvatar } from '../../components/PersonAvatar'
import { Menu } from '../../components/primitives'
import { NewMeeting } from '../meetings/NewMeeting'

/** Why a member at their agent limit cannot create another; null when they can, or never could. */
export function agentLimit(standing: Schemas['Standing'] | undefined) {
  if (!standing || standing.can_create.agents) return null
  const limit = standing.agent_limit
  if (standing.role !== 'member' || limit == null) return null
  if (standing.owned_agents < limit) return null
  return `You own ${limit} of the ${limit} agents a member may have here. Retire one, or ask an administrator to raise the limit.`
}

export function NewMenu() {
  const standing = useStanding().data
  const [meeting, setMeeting] = useState(false)
  const can = standing?.can_create
  const limit = agentLimit(standing)
  return (
    <>
      <Menu
        className="menu--right"
        trigger={<Plus />}
        triggerClassName="btn btn--icon btn--sm"
        label="New"
      >
        <button
          type="button"
          className="menu__item"
          onClick={() => setMeeting(true)}
        >
          New meeting
        </button>
        {can?.agents && (
          <Link to="/agents/new" className="menu__item">
            New agent
          </Link>
        )}
        {limit && (
          <button
            type="button"
            className="menu__item"
            aria-disabled="true"
            title={limit}
          >
            New agent
            <span className="sr-only">: {limit}</span>
          </button>
        )}
        {can?.teams && (
          <Link to="/teams/new" className="menu__item">
            New team
          </Link>
        )}
        {can?.rooms && (
          <Link to="/rooms/new" className="menu__item">
            New room
          </Link>
        )}
      </Menu>
      <NewMeeting open={meeting} onClose={() => setMeeting(false)} />
    </>
  )
}

/** Who you are here, and what is yours to set; it opens upward at the foot of the phone's menu. */
export function AccountMenu({ up = false }: { up?: boolean }) {
  const session = useSession()
  const preferences = usePreferences()
  const save = useSavePreferences()
  const navigate = useNavigate()
  const theme = preferences.data?.theme ?? 'system'
  const name = session.data?.name || session.data?.login || 'You'
  const nextTheme: Record<Theme, Theme> = {
    system: 'light',
    light: 'dark',
    dark: 'system',
  }
  const ThemeIcon = theme === 'light' ? Sun : theme === 'dark' ? Moon : SunMoon
  return (
    <Menu
      className={up ? 'menu--up' : 'menu--right'}
      triggerClassName="you-menu__trigger"
      trigger={
        <>
          <PersonAvatar account={session.data?.id} name={name} />
          <span className="you-menu__who">
            <span className="you-menu__name">{name}</span>
            <span className="faint">
              {ROLES[session.data?.role ?? 'member']}
            </span>
          </span>
        </>
      }
    >
      <Link to="/you" className="menu__item">
        <UserRound /> Profile
      </Link>
      <Link to="/platform" className="menu__item">
        <Settings /> Settings
      </Link>
      <button
        type="button"
        className="menu__item"
        onClick={() => {
          const next = nextTheme[theme]
          applyTheme(next)
          if (preferences.data)
            save.mutate({ ...preferences.data, theme: next })
        }}
      >
        <ThemeIcon /> Theme: {THEMES[theme]}
      </button>
      <div className="menu__sep" role="separator" />
      <button
        type="button"
        className="menu__item"
        onClick={async () => {
          await signOut()
          await navigate({ to: '/sign-in' })
        }}
      >
        <LogOut /> Sign out
      </button>
    </Menu>
  )
}

const ROLES: Record<Schemas['Role'], string> = {
  administrator: 'Administrator',
  auditor: 'Auditor',
  member: 'Member',
  guest: 'Guest',
}

const THEMES: Record<Theme, string> = {
  system: 'System',
  light: 'Light',
  dark: 'Dark',
}
