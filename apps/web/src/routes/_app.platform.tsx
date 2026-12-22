import { createFileRoute, Outlet } from '@tanstack/react-router'
import { SettingsFrame } from '../features/shell/SettingsFrame'

export const Route = createFileRoute('/_app/platform')({ component: Platform })

function Platform() {
  return (
    <SettingsFrame>
      <Outlet />
    </SettingsFrame>
  )
}
