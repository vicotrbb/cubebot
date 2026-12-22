import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { api, failure } from '../../api/client'
import { Alert, confirmAction, Empty } from '../../components/primitives'
import { answer, CONNECTIONS_KEY } from './api'
import { Mark } from './Mark'

/** Without the catalog, people still see and can remove the accounts they connected before. */
export function MyConnected() {
  const client = useQueryClient()
  const [error, setError] = useState('')
  const connections = useQuery({
    queryKey: CONNECTIONS_KEY,
    queryFn: () => answer(api.GET('/api/connections')),
  })
  const remove = async (id: string, slug: string) => {
    const yes = await confirmAction({
      title: `Remove ${slug}?`,
      body: 'Your agents lose its tools from their next call. An OAuth sign-in is revoked at the vendor.',
      action: 'Remove',
    })
    if (!yes) return
    setError('')
    try {
      await answer(
        api.DELETE('/api/connections/{id}', { params: { path: { id } } }),
      )
    } catch (failed) {
      setError(failure(failed))
    }
    await client.invalidateQueries({ queryKey: CONNECTIONS_KEY })
  }
  const mine = connections.data?.filter((item) => item.personal) ?? []
  return (
    <>
      <Empty title="Connecting your own accounts is turned off.">
        An administrator turned it off for this installation. Ask them to turn
        it on, or to connect the account for everyone.
        {mine.length > 0 && ' Accounts you connected before keep working.'}
      </Empty>
      <Alert>{connections.error ? failure(connections.error) : error}</Alert>
      {mine.length > 0 && (
        <ul className="entries" aria-label="Your connected accounts">
          {mine.map((connection) => (
            <li className="entry" key={connection.id}>
              <Mark id={connection.connector} />
              <div className="entry__main">
                <span className="entry__name">{connection.slug}</span>
                <span className="entry__detail">{connection.account}</span>
              </div>
              <button
                type="button"
                className="btn btn--ghost btn--sm"
                onClick={() => void remove(connection.id, connection.slug)}
              >
                Remove
              </button>
            </li>
          ))}
        </ul>
      )}
    </>
  )
}
