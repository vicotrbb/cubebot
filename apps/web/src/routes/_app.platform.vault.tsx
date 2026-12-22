import { createFileRoute } from '@tanstack/react-router'
import { VaultItems } from '../features/vault/VaultItems'
import '../features/platform/platform.css'

export const Route = createFileRoute('/_app/platform/vault')({
  component: () => <VaultItems />,
})
