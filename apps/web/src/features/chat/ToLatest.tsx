import { ArrowDown } from 'lucide-react'

/** Sits last inside a `.transcript`, where it sticks to the bottom edge. */
export function ToLatest({
  away,
  onClick,
}: {
  away: boolean
  onClick: () => void
}) {
  return (
    <div className="transcript__latest" data-away={away}>
      <button
        type="button"
        className="btn btn--icon"
        aria-label="Scroll to latest messages"
        title="Latest messages"
        onClick={onClick}
      >
        <ArrowDown aria-hidden="true" />
      </button>
    </div>
  )
}
