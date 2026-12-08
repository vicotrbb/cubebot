import { failure, history, resumeAfter } from '../api/client'

const RETRY = 5000

/** Browsers keep six HTTP/1.1 connections per origin, so background-tab streams would queue every request; they also give up on a source after a failing status such as a 502, so a closed one is replaced after a wait. */
export function followWhileVisible(
  url: string | (() => string),
  setup: (source: EventSource) => void,
): () => void {
  let source: EventSource | undefined
  let retry: ReturnType<typeof setTimeout> | undefined
  const sync = () => {
    if (document.hidden) {
      source?.close()
      source = undefined
    } else if (!source) {
      const opened = new EventSource(typeof url === 'string' ? url : url())
      source = opened
      opened.addEventListener('error', () => {
        if (opened.readyState !== EventSource.CLOSED) return
        source = undefined
        clearTimeout(retry)
        retry = setTimeout(sync, RETRY)
      })
      setup(opened)
    }
  }
  sync()
  document.addEventListener('visibilitychange', sync)
  return () => {
    document.removeEventListener('visibilitychange', sync)
    clearTimeout(retry)
    source?.close()
  }
}

/** History loads once the stream is following, so nothing falls between the two. */
export function followHistory<T extends { sequence: number }>({
  url,
  page,
  known,
  changing,
  listen,
  onLoaded,
  onError,
}: {
  url: (after: number) => string
  page: (after: number, signal: AbortSignal) => Promise<T[]>
  known: { current: T[] }
  changing: (item: T) => boolean
  listen: (source: EventSource) => void
  onLoaded: (items: T[]) => void
  onError: (message: string) => void
}): () => void {
  let loading: AbortController | undefined
  // What the stream delivers first is no whole history, so only a finished load can resume.
  let whole = false
  const start = () => (whole ? resumeAfter(known.current, changing) : 0)
  const stop = followWhileVisible(
    () => url(start()),
    (source) => {
      listen(source)
      source.onopen = () => {
        onError('')
        loading?.abort()
        const { signal } = (loading = new AbortController())
        history((after) => page(after, signal), start()).then(
          (loaded) => {
            if (signal.aborted) return
            whole = true
            onLoaded(loaded)
          },
          (error) => {
            if (!signal.aborted) onError(failure(error))
          },
        )
      }
      source.onerror = () => onError('Reconnecting to live updates…')
    },
  )
  return () => {
    stop()
    loading?.abort()
  }
}
