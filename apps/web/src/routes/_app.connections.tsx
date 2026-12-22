import { createFileRoute } from '@tanstack/react-router'
import {
  type Tab,
  YourConnections,
} from '../features/connections/YourConnections'
import { SettingsFrame } from '../features/shell/SettingsFrame'
import '../features/platform/platform.css'

type Search = { tab?: Tab; connected?: string; sign_in_error?: string }

export const Route = createFileRoute('/_app/connections')({
  head: () => ({ meta: [{ title: 'Your connections · Cubebot' }] }),
  // A vendor sends the browser back with the last two; the tab's own page reads them.
  validateSearch: (search: Record<string, unknown>): Search => ({
    ...(search.tab === 'mcp' || search.tab === 'vault'
      ? { tab: search.tab }
      : {}),
    ...(search.connected ? { connected: String(search.connected) } : {}),
    ...(search.sign_in_error
      ? { sign_in_error: String(search.sign_in_error) }
      : {}),
  }),
  component: Page,
})

function Page() {
  const { tab = 'accounts' } = Route.useSearch()
  return (
    <SettingsFrame>
      <YourConnections tab={tab} />
    </SettingsFrame>
  )
}
