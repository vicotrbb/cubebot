const LIMIT = 20
const kept = new Map<string, unknown[]>()

/** Transcripts opened in this tab, kept in memory so reopening one shows it at once while the stream and a fresh read catch up. */
export const recall = <T>(key: string) => kept.get(key) as T[] | undefined

export function remember(key: string, items: unknown[]) {
  kept.delete(key)
  kept.set(key, items)
  if (kept.size > LIMIT) kept.delete(kept.keys().next().value as string)
}

export const forgetOpened = () => kept.clear()
