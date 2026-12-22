import { settingsPages } from '../features/shell/settings'

type Named = readonly { id: string; name: string }[]
export type Crumb = { label: string; to?: string }

const SETTINGS: Crumb = { label: 'Settings', to: '/platform' }

/** The first part of a path: its name, and whether it has a page of its own to go back to. */
const AREAS: Record<string, Crumb> = {
  activity: { label: 'Activity', to: '/activity' },
  agents: { label: 'Agents' },
  apps: { label: 'Apps', to: '/apps' },
  broadcast: { label: 'Broadcast', to: '/broadcast' },
  calendar: { label: 'Calendar', to: '/calendar' },
  files: { label: 'Files', to: '/files' },
  kb: { label: 'Knowledge base', to: '/kb' },
  meetings: { label: 'Meetings', to: '/meetings' },
  menu: { label: 'Browse', to: '/menu' },
  platform: SETTINGS,
  rooms: { label: 'Rooms' },
  skills: { label: 'Skills', to: '/skills' },
  tasks: { label: 'Tasks', to: '/tasks' },
  teams: { label: 'Teams' },
  watchdog: { label: 'Watchdog', to: '/watchdog' },
}

const PAGES = new Map<string, string>([
  ['/agents/new', 'New agent'],
  ['/rooms/new', 'New room'],
  ['/skills/new', 'New skill'],
  ['/teams/new', 'New team'],
  ...settingsPages,
])

/** Where a path sits, outermost first; what cannot be named yet is left to the page itself. */
export function crumbs(path: string, named: Named = []): Crumb[] {
  const [area, id, part] = path.split('/').filter(Boolean)
  if (!area) return [{ label: 'Home', to: '/' }]
  const own = PAGES.get(`/${area}`)
  if (own) return [SETTINGS, { label: own, to: `/${area}` }]
  const trail = AREAS[area] ? [AREAS[area]] : []
  if (!id) return trail
  const to = `/${area}/${id}`
  const label = PAGES.get(to) ?? named.find((item) => item.id === id)?.name
  if (!label) return trail
  trail.push({ label, to })
  if (part)
    trail.push({
      label: part.charAt(0).toUpperCase() + part.slice(1),
      to: path,
    })
  return trail
}

/** The page's name for the browser tab; a part of an agent or room goes by its owner's name. */
export function pageTitle(path: string, named: Named = []): string {
  const page = crumbs(path, named)
    .slice(0, 2)
    .filter((crumb) => crumb.to)
    .at(-1)
  return page ? `${page.label} · Cubebot` : 'Cubebot'
}
