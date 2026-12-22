import { useEffect, useRef, useState } from 'react'
import {
  api,
  merge,
  ok,
  turnChanging,
  type Turn,
  type TurnEvent,
} from '../../api/client'
import { recall, remember } from '../../app/opened'
import { markRead } from '../../app/queries'
import { followHistory } from '../../app/stream'

/** Follows a conversation; without `readable`, the server would refuse it, so nothing is asked. */
export function useConversation(id: string, readable: boolean) {
  const [turns, setTurns] = useState<Turn[]>(() => recall(id) ?? [])
  const [streaming, setStreaming] = useState<Record<string, string>>({})
  const [loaded, setLoaded] = useState(() => recall(id) !== undefined)
  const [readError, setReadError] = useState('')
  const known = useRef(turns)
  useEffect(() => {
    known.current = turns
    if (loaded) remember(id, turns)
  }, [id, loaded, turns])
  useEffect(() => {
    if (!readable) return
    return followHistory({
      url: () => `/api/conversations/${id}/events`,
      page: (after, signal) =>
        ok(
          api.GET('/api/conversations/{conversation}/messages', {
            signal,
            params: { path: { conversation: id }, query: { after } },
          }),
        ),
      known,
      changing: turnChanging,
      onLoaded: (loaded) => {
        setTurns((current) => merge(current, loaded))
        setLoaded(true)
      },
      onError: setReadError,
      listen: (source) => {
        // A new source replays a running turn from its first event.
        setStreaming({})
        source.addEventListener('turn', (event) => {
          const turn: Turn = JSON.parse(event.data)
          setTurns((current) => merge(current, [turn]))
          if (turn.status !== 'running')
            setStreaming((current) =>
              Object.fromEntries(
                Object.entries(current).filter(([key]) => key !== turn.id),
              ),
            )
        })
        source.addEventListener('turn_event', (event) => {
          const { turn_id, payload }: TurnEvent = JSON.parse(event.data)
          if (payload.kind === 'text_delta')
            setStreaming((current) => ({
              ...current,
              [turn_id]: (current[turn_id] ?? '') + payload.text,
            }))
        })
      },
    })
  }, [id, readable])
  // A call's own sequence is older than the turns it holds, which are what unread counts.
  const final = turns.at(-1)
  const held = final?.call?.turns ?? final?.meeting?.turns
  const last = held?.at(-1)?.sequence ?? final?.sequence ?? 0
  useEffect(() => {
    if (loaded && last > 0) void markRead('conversations', id, last)
  }, [id, loaded, last])
  const add = (turn: Turn) =>
    setTurns((current) =>
      current.some((known) => known.id === turn.id)
        ? current
        : merge(current, [turn]),
    )
  const edit = (turn: string, part: 'message' | 'response') =>
    setTurns((current) => current.map((known) => erased(known, turn, part)))
  return { turns, streaming, loaded, readError, add, edit }
}

function erased(known: Turn, id: string, part: 'message' | 'response'): Turn {
  if (known.id === id)
    return part === 'message'
      ? {
          ...known,
          message: '',
          message_deleted: true,
          message_attachments: [],
        }
      : {
          ...known,
          response: '',
          response_deleted: true,
          attachments: [],
          terminal: [],
        }
  const held = known.call ?? known.meeting
  if (!held?.turns.some((turn) => turn.id === id)) return known
  const turns = held.turns.map((turn) => erased(turn, id, part))
  if (known.call) return { ...known, call: { ...known.call, turns } }
  if (known.meeting) return { ...known, meeting: { ...known.meeting, turns } }
  return known
}

const OPEN = ['queued', 'running', 'delegated'] as const
const UNSETTLED = ['queued', 'running', 'waiting', 'delegated'] as const
export const isOpen = (turn: Turn) =>
  (OPEN as readonly string[]).includes(turn.status)
export const isUnsettled = (turn: Turn) =>
  (UNSETTLED as readonly string[]).includes(turn.status)
