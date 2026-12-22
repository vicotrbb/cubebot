import { money, pace } from './format'
import './meter.css'

export function BudgetMeter({
  spent,
  budget,
  period = 'monthly',
}: {
  spent: number
  budget: number | null | undefined
  period?: 'daily' | 'monthly'
}) {
  const state = pace(spent, budget)
  if (state === 'none' || !budget)
    return (
      <div className="meter">
        <strong>{money(spent)}</strong>
        <small>No limit</small>
      </div>
    )
  const WORDS = { fine: 'of', near: 'nearly at', over: 'over' }
  return (
    <div className="meter" data-state={state}>
      <strong>{money(spent)}</strong>
      <small>
        {WORDS[state]} {money(budget)}
      </small>
      <span
        className="meter__track"
        role="meter"
        aria-label={`Share of ${period} budget spent`}
        aria-valuemin={0}
        aria-valuemax={budget}
        aria-valuenow={Math.min(spent, budget)}
      >
        <span style={{ transform: `scaleX(${Math.min(1, spent / budget)})` }} />
      </span>
    </div>
  )
}
