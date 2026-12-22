import { LogIn } from 'lucide-react'
import { useState } from 'react'
import { api, failure } from '../../api/client'
import type { Schemas } from '../../api/types'
import { Alert } from '../../components/primitives'
import { answer } from '../connections/api'
import { ConsentLink, lands, Paste } from '../connections/Setup'
import type { McpServer } from './McpServers'

type Started = Extract<Schemas['SignInStarted'], { kind: 'redirect' }>

/** Signs in to a remote server with OAuth; Cubebot keeps the tokens and renews them. */
export function McpSignIn({
  server,
  added,
  onDone,
}: {
  server: McpServer
  added: boolean
  onDone: (signedIn: boolean) => void
}) {
  const [started, setStarted] = useState<Started | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  async function start() {
    setBusy(true)
    setError('')
    try {
      const params = { path: { server: server.id } }
      const begun = await answer(
        api.POST('/api/mcp-servers/{server}/sign-in', { params }),
      )
      if (begun?.kind === 'redirect') setStarted(begun)
    } catch (caught) {
      setError(failure(caught))
    } finally {
      setBusy(false)
    }
  }
  if (started) {
    const callback = lands(started.redirect_uri)
    const paste = async (url: string) => {
      const params = { path: { sign_in: started.sign_in } }
      const body = { url }
      await answer(
        api.POST('/api/mcp-servers/sign-ins/{sign_in}', { params, body }),
      )
      onDone(true)
    }
    return (
      <div className="finish">
        <ol className="finish__steps">
          <li>
            <ConsentLink url={started.url} callback={callback} />
            <span className="small faint">
              {server.name} signs people in at{' '}
              <strong>{new URL(started.url).host}</strong>. Continue only if you
              know that address.
            </span>
          </li>
          {!callback && (
            <li>
              <Paste redirect={started.redirect_uri} onPaste={paste} />
            </li>
          )}
        </ol>
        <button
          type="button"
          className="link-btn small"
          onClick={() => setStarted(null)}
        >
          Start over
        </button>
      </div>
    )
  }
  return (
    <div className="form">
      <p>
        {added
          ? `${server.name} is added. If it needs an account, sign in now; if it does not, you are done.`
          : `Cubebot asks ${host(server)} how to sign in, then opens its page.`}{' '}
        Agents receive a short-lived token, never your password.
      </p>
      <Alert>{error}</Alert>
      <div className="actions">
        <button
          type="button"
          className="btn btn--primary"
          disabled={busy}
          onClick={() => void start()}
        >
          <LogIn /> {busy ? 'Asking the server…' : 'Sign in'}
        </button>
        <button
          type="button"
          className="btn btn--ghost"
          onClick={() => onDone(false)}
        >
          {added ? 'It needs no sign-in' : 'Cancel'}
        </button>
      </div>
    </div>
  )
}

function host(server: McpServer) {
  try {
    return new URL(server.url ?? '').host
  } catch {
    return server.name
  }
}
