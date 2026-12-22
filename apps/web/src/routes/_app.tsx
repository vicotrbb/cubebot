import {
  createFileRoute,
  Navigate,
  Outlet,
  useRouterState,
} from '@tanstack/react-router'
import { useEffect } from 'react'
import { useInstallationStream } from '../app/events'
import {
  useAgents,
  usePreferences,
  useRooms,
  useSession,
  useTeams,
} from '../app/queries'
import { applyTheme } from '../app/theme'
import { syncPush } from '../app/push'
import { pageTitle } from '../app/title'
import { Shell } from '../features/shell/Shell'

// The shell lives behind a session cookie, so it renders in the browser; the server sends the pending component.
export const Route = createFileRoute('/_app')({
  ssr: false,
  pendingComponent: Opening,
  component: App,
})

function Opening() {
  return (
    <main className="shell-loading" role="status">
      Opening Cubebot…
    </main>
  )
}

function App() {
  const session = useSession()
  const preferences = usePreferences()
  useInstallationStream(Boolean(session.data))
  const path = useRouterState({ select: (state) => state.location.pathname })
  const agents = useAgents()
  const rooms = useRooms()
  const teams = useTeams()
  useEffect(() => {
    document.title = pageTitle(path, [
      ...(agents.data ?? []),
      ...(rooms.data ?? []),
      ...(teams.data ?? []),
    ])
  }, [path, agents.data, rooms.data, teams.data])
  useEffect(() => {
    if (preferences.data) applyTheme(preferences.data.theme)
  }, [preferences.data])
  const account = session.data?.id
  useEffect(() => {
    if (account) void syncPush().catch(() => undefined)
  }, [account])
  if (session.isPending) return <Opening />
  if (session.isError && session.data === undefined)
    return (
      <main className="shell-loading" role="alert">
        Cubebot is unavailable. Retry shortly.
      </main>
    )
  if (!session.data) return <Navigate to="/sign-in" replace />
  return (
    <Shell session={session.data}>
      <Outlet />
    </Shell>
  )
}
