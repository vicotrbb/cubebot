import {
  QueryClient,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import type { components } from '../api/schema'
import type { Client } from 'openapi-fetch'
import { agents as listAgents, api, ApiError, ok } from '../api/client'
import { forgetOpened } from './opened'
import { forgetPush } from './push'
import type { paths } from '../api/schema'
import type {
  AgentSummary,
  Preferences,
  RoomSummary,
  Session,
} from '../api/types'

export const queryClient = new QueryClient({
  defaultOptions: {
    queries: { retry: false, staleTime: 10_000, refetchOnWindowFocus: false },
  },
})

export const keys = {
  session: ['session'] as const,
  installation: ['installation'] as const,
  preferences: ['preferences'] as const,
  agents: ['agents'] as const,
  rooms: ['rooms'] as const,
  activity: ['activity'] as const,
  avatars: ['avatars'] as const,
  broadcasts: ['broadcasts'] as const,
  tasks: ['tasks'] as const,
  teams: ['teams'] as const,
  meetings: ['meetings'] as const,
  apps: ['apps'] as const,
  standing: ['standing'] as const,
}

export function useSession() {
  return useQuery({
    queryKey: keys.session,
    queryFn: async (): Promise<Session | null> => {
      try {
        return await ok(api.GET('/api/identity/me'))
      } catch (error) {
        if (error instanceof ApiError && error.status === 401) return null
        throw error
      }
    },
    staleTime: 60_000,
  })
}

/** The signed-in person's role, ownership and what they may create right now. */
export function useStanding() {
  return useQuery({
    queryKey: keys.standing,
    queryFn: () => ok(api.GET('/api/identity/me/standing')),
    staleTime: 30_000,
  })
}

export function useInstallation() {
  return useQuery({
    queryKey: keys.installation,
    queryFn: () => ok(api.GET('/api/installation')),
    staleTime: Infinity,
  })
}

const DEFAULT_PREFERENCES: Preferences = {
  favorites: [],
  theme: 'system',
  collapsed: [],
}
export function usePreferences() {
  return useQuery({
    queryKey: keys.preferences,
    queryFn: () =>
      ok(api.GET('/api/identity/me/preferences')).then(
        (loaded): Preferences => ({ ...DEFAULT_PREFERENCES, ...loaded }),
      ),
    staleTime: Infinity,
  })
}
export function useSavePreferences() {
  const client = useQueryClient()
  return useMutation({
    mutationFn: (next: Preferences) =>
      ok(api.PUT('/api/identity/me/preferences', { body: next })).then(
        () => next,
      ),
    onMutate: (next) => client.setQueryData(keys.preferences, next),
  })
}

export function useAgents() {
  return useQuery({
    queryKey: keys.agents,
    queryFn: (): Promise<AgentSummary[]> => listAgents(),
  })
}
/** Retired agents stay listed only on Settings › Health. */
export function notRetired(agents: AgentSummary[] = []) {
  return agents.filter((agent) => agent.desired_state !== 'retired')
}
/** Agents the viewer uses or reads. An administrator also lists everyone else's, by status and cost only. */
export function reachable(agents: AgentSummary[] = []) {
  return notRetired(agents).filter((agent) => agent.capabilities.length > 0)
}
export function useAgent(id: string) {
  const list = useAgents()
  return { ...list, agent: list.data?.find((agent) => agent.id === id) }
}

export function useRooms() {
  return useQuery({
    queryKey: keys.rooms,
    queryFn: async (): Promise<RoomSummary[]> => ok(api.GET('/api/rooms')),
  })
}

export function useTeams() {
  return useQuery({
    queryKey: keys.teams,
    queryFn: () => ok(api.GET('/api/teams')),
  })
}

/** Polled rather than streamed: this is on every page, and an open stream per tab starves plain HTTP. */
export function useTasks() {
  return useQuery({
    queryKey: keys.tasks,
    queryFn: () => ok(api.GET('/api/tasks')),
    refetchInterval: 4_000,
  })
}

export function useTask(id: string) {
  return useQuery({
    queryKey: ['task', id],
    queryFn: () =>
      ok(api.GET('/api/tasks/{task}', { params: { path: { task: id } } })),
    refetchInterval: 2_000,
  })
}

export function useActivity() {
  return useQuery({
    queryKey: keys.activity,
    queryFn: () => ok(api.GET('/api/activity')),
    refetchInterval: 30_000,
  })
}

export function useUnreadReplies() {
  return useQuery({
    queryKey: ['activity-replies'],
    queryFn: () => ok(api.GET('/api/activity/replies')),
    refetchInterval: 30_000,
    staleTime: 0,
  })
}

export function useUnreadActivity() {
  const activity = useActivity()
  return activity.data?.filter((item) => item.unread).length ?? 0
}

export async function markActivityRead() {
  queryClient.setQueryData<components['schemas']['ActivityItem'][]>(
    keys.activity,
    (current) => current?.map((item) => ({ ...item, unread: false })),
  )
  await api.PUT('/api/activity/read').catch(() => undefined)
}

export function useSituation(every = 10_000) {
  return useQuery({
    queryKey: ['situation'],
    queryFn: () => ok(api.GET('/api/situation')),
    refetchInterval: every,
  })
}

export function useAvatars() {
  return useQuery({
    queryKey: keys.avatars,
    queryFn: () => ok(api.GET('/api/identity/avatars')),
    staleTime: 5 * 60_000,
  })
}

export function useBroadcasts(enabled: boolean, live = false) {
  return useQuery({
    queryKey: keys.broadcasts,
    queryFn: () =>
      ok(api.GET('/api/broadcasts', { params: { query: { after: 0 } } })),
    enabled,
    // Deliveries change as agents answer; the stream only says a new broadcast arrived.
    refetchInterval: live ? 3000 : false,
  })
}

export async function markRead(
  scope: 'conversations' | 'rooms',
  id: string,
  sequence: number,
  client: Client<paths> = api,
) {
  const request =
    scope === 'rooms'
      ? client.PUT('/api/rooms/{room}/read', {
          params: { path: { room: id } },
          body: { sequence },
        })
      : client.PUT('/api/conversations/{conversation}/read', {
          params: { path: { conversation: id } },
          body: { sequence },
        })
  const { response } = await request.catch(() => ({ response: null }))
  if (!response?.ok) return
  queryClient.setQueryData<{ id: string; read_sequence: number }[]>(
    scope === 'rooms' ? keys.rooms : keys.agents,
    (current) =>
      current?.map((item) =>
        item.id === id
          ? { ...item, read_sequence: Math.max(item.read_sequence, sequence) }
          : item,
      ),
  )
}

export async function signOut() {
  await forgetPush()
  try {
    const { response } = await api.POST('/api/identity/logout')
    // 401: the session had already ended, which is what signing out wants.
    if (!response.ok && response.status !== 401)
      throw new ApiError(response.status)
  } finally {
    queryClient.setQueryData(keys.session, null)
    queryClient.clear()
    forgetOpened()
  }
}

export function unread(item: { last_sequence: number; read_sequence: number }) {
  return item.last_sequence > item.read_sequence
}
