import { createFileRoute, redirect } from '@tanstack/react-router'

/** Settings opens on what everyone has: their own profile. */
export const Route = createFileRoute('/_app/platform/')({
  beforeLoad: () => {
    throw redirect({ to: '/you', replace: true })
  },
})
