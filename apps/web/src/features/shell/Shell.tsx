import { useEffect, useState, type ReactNode } from 'react'
import type { Session } from '../../api/types'
import { usePreferences, useSavePreferences } from '../../app/queries'
import { ConfirmHost } from '../../components/primitives'
import { AgentHoverCard } from '../agent/AgentHoverCard'
import { FloatingPreviews } from '../desktop/FloatingPreview'
import { CommandPalette } from './CommandPalette'
import { MobileBar } from './MobileBar'
import { Sidebar } from './Sidebar'
import { TopBar } from './TopBar'
import { useIsPhone } from './viewport'
import './shell.css'

const SIDEBAR = 'sidebar'

/** The sidebar folds to a rail of icons and cubes. A narrow window starts folded, and opening it there is not kept. */
function useFold() {
  const narrow = useIsPhone('(max-width: 1100px)')
  const preferences = usePreferences().data
  const save = useSavePreferences()
  const chosen = preferences?.collapsed.includes(SIDEBAR) ?? false
  const [open, setOpen] = useState(false)
  const toggle = () => {
    if (!preferences) return
    save.mutate({
      ...preferences,
      collapsed: chosen
        ? preferences.collapsed.filter((item) => item !== SIDEBAR)
        : [...preferences.collapsed, SIDEBAR],
    })
  }
  return narrow
    ? { folded: !open, toggle: () => setOpen(!open) }
    : { folded: chosen, toggle }
}

/** Runs what a key does with ⌘ or Ctrl held. */
function useShortcuts(shortcuts: Record<string, () => void>) {
  useEffect(() => {
    const key = (event: KeyboardEvent) => {
      const run =
        event.metaKey || event.ctrlKey
          ? shortcuts[event.key.toLowerCase()]
          : undefined
      if (!run) return
      event.preventDefault()
      run()
    }
    window.addEventListener('keydown', key)
    return () => window.removeEventListener('keydown', key)
  })
}

export function Shell({
  session,
  children,
}: {
  session: Session
  children: ReactNode
}) {
  const phone = useIsPhone()
  const [palette, setPalette] = useState(false)
  const { folded, toggle } = useFold()
  useShortcuts({ k: () => setPalette((open) => !open), '\\': toggle })
  return (
    <div className="shell" data-folded={folded}>
      <a className="skip-link" href="#main">
        Skip to content
      </a>
      {!phone && <Sidebar />}
      <div className="shell__main">
        {!phone && (
          <TopBar
            folded={folded}
            onFold={toggle}
            onSearch={() => setPalette(true)}
          />
        )}
        <main id="main" className="shell__page" tabIndex={-1}>
          {children}
        </main>
      </div>
      <FloatingPreviews session={session} />
      <AgentHoverCard />
      {phone && <MobileBar />}
      <CommandPalette open={palette} onClose={() => setPalette(false)} />
      <ConfirmHost />
    </div>
  )
}
