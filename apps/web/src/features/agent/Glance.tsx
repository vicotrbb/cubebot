import { Link } from '@tanstack/react-router'
import { useSituation } from '../../app/queries'
import type { AgentSummary } from '../../api/types'
import { Cube, moodOf } from '../../components/Cube'
import { count } from '../home/format'
import { BudgetMeter } from '../home/BudgetMeter'
import { doingOf } from './doing'
import type { AgentTab } from './tabs'
import './glance.css'

/** What stands beside a conversation on a wide screen: who the agent is, what it spends, and a way into each of its pages. */
export function Glance({
  agent,
  tabs,
}: {
  agent: AgentSummary
  tabs: AgentTab[]
}) {
  const row = useSituation(60_000).data?.agents.find(
    (item) => item.id === agent.id,
  )
  const role = agent.instructions?.split('\n').find((line) => line.trim())
  return (
    <aside className="glance" aria-label={`About ${agent.name}`}>
      <div className="glance__who">
        <Cube
          agentId={agent.id}
          avatar={agent.avatar}
          mood={moodOf(agent)}
          size={96}
          follow
        />
        <h2>{agent.name}</h2>
        {agent.title && <p className="glance__title">{agent.title}</p>}
        <p className="glance__doing">
          <span className={`dot dot--${agent.activity}`} aria-hidden="true" />
          {doingOf(agent)}
        </p>
      </div>
      {role && <p className="glance__role">{role}</p>}
      {row && (
        <dl className="glance__facts">
          <div>
            <dt>This month</dt>
            <dd>
              <BudgetMeter
                spent={row.cost_month_usd}
                budget={row.monthly_budget_usd}
              />
            </dd>
          </div>
          <div>
            <dt>7 days</dt>
            <dd>
              <strong>{count(row.tokens_week)}</strong>
              <small>tokens</small>
            </dd>
          </div>
          <div>
            <dt>Open work</dt>
            <dd>
              <strong>{row.open_turns}</strong>
              <small>{row.open_turns === 1 ? 'turn' : 'turns'}</small>
            </dd>
          </div>
        </dl>
      )}
      <nav className="glance__tabs" aria-label="Agent details">
        {tabs.map(({ to, label, icon: Icon }) => (
          <Link key={to} to={to} params={{ agentId: agent.id }}>
            <Icon aria-hidden="true" />
            {label}
          </Link>
        ))}
      </nav>
    </aside>
  )
}
