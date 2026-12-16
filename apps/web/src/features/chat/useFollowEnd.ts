import { useCallback, useEffect, useRef, useState } from 'react'

/** Further than this from the end, the transcript offers a way back. */
const AWAY = 400

/** Diagrams, images and code arrive after the first paint; a pinned transcript stays on the latest message. */
export function useFollowEnd() {
  const scroller = useRef<HTMLDivElement>(null)
  const pinned = useRef(true)
  const [away, setAway] = useState(false)
  const follow = useCallback(() => {
    const element = scroller.current
    if (element && pinned.current) element.scrollTop = element.scrollHeight
  }, [])
  useEffect(() => {
    const element = scroller.current
    if (!element) return
    const sizes = new ResizeObserver(follow)
    const watch = () => {
      sizes.disconnect()
      sizes.observe(element)
      for (const child of element.children) sizes.observe(child)
    }
    const added = new MutationObserver(watch)
    added.observe(element, { childList: true })
    watch()
    return () => {
      added.disconnect()
      sizes.disconnect()
    }
  }, [follow])
  const onScroll = () => {
    const element = scroller.current
    if (!element) return
    const below =
      element.scrollHeight - element.scrollTop - element.clientHeight
    pinned.current = below < 80
    setAway(below > AWAY)
  }
  const toEnd = () => {
    pinned.current = true
    follow()
    // The button hides once at the end, so focus moves to the transcript it acted on.
    scroller.current?.focus()
  }
  /** Reading earlier messages: new content no longer pulls the view down. */
  const unpin = () => {
    pinned.current = false
  }
  return { scroller, away, onScroll, toEnd, follow, unpin }
}
