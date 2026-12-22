import { useQuery } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
import {
  BookOpen,
  CircleCheck,
  CircleX,
  LayoutGrid,
  List,
  Moon,
  Network,
  PanelLeft,
  type LucideIcon,
} from 'lucide-react'
import { useState } from 'react'
import { admin } from '../../api/admin'
import type { components } from '../../api/schema'
import type { AgentSummary } from '../../api/types'
import {
  notRetired,
  useAgents,
  useInstallation,
  useSituation,
  useTeams,
} from '../../app/queries'
import { Cube, moodOf } from '../../components/Cube'
import { Alert, Empty, Skeleton, when } from '../../components/primitives'
import { doingOf } from '../agent/doing'
import { fileSize } from '../files/viewer'
import { sandboxLabel } from '../platform/sandbox'
import { UpdateHint } from '../shell/UpdateHint'
import { useIsPhone } from '../shell/viewport'
import { OrgChart } from '../teams/OrgChart'
import { BudgetMeter } from './BudgetMeter'
import { DayBars } from './DayBars'
import { count, headline, modelCost, money, pace } from './format'
import './home.css'

type Data = components['schemas']['Situation']
type Row = components['schemas']['SituationAgent']
type Recent = components['schemas']['RecentEvent']
type Open = components['schemas']['OpenWork']

export type View = 'cards' | 'list' | 'org'

/** The console's landing page: every agent at a glance, with spend and work kept to the side. */
export function Home({
  view,
  onView,
}: {
  view: View
  onView: (view: View) => void
}) {
  const situation = useSituation()
  const agents = useAgents()
  const phone = useIsPhone()
  const named = new Map(
    notRetired(agents.data).map((agent) => [agent.id, agent]),
  )
  const stuck = waitingWork(situation.data?.work)
  const rows = busyFirst(
    situation.data?.agents.filter((row) => named.has(row.id)) ?? [],
    named,
    stuck,
  )
  const line =
    situation.data && rows.length > 0
      ? brief(situation.data, rows, named)
      : null
  return (
    <div className="page home">
      <HomeHead line={line} phone={phone} />
      <div className="page__body home__body">
        {phone && <UpdateHint />}
        {situation.isError && (
          <Alert>Home could not be loaded. Retrying shortly.</Alert>
        )}
        {(situation.isPending || agents.isPending) && (
          <Skeleton lines={6} width="60%" />
        )}
        {situation.data && !agents.isPending && (
          <Board
            data={situation.data}
            rows={rows}
            named={named}
            stuck={stuck}
            view={view}
            onView={onView}
          />
        )}
      </div>
    </div>
  )
}

const RANK: Partial<Record<ReturnType<typeof moodOf>, number>> = {
  waiting: 0,
  working: 1,
  desktop: 1,
}

type Stuck = Map<string, Open>

/** The first turn of each agent that stopped for a person. */
function waitingWork(work: Open[] = []): Stuck {
  const stuck: Stuck = new Map()
  for (const item of work)
    if (item.status === 'waiting' && !stuck.has(item.agent))
      stuck.set(item.agent, item)
  return stuck
}

/** An agent's mood and words on Home, where a turn that waits for a person outranks what else it does. */
function standingOf(agent: AgentSummary, stuck: Stuck) {
  const mood = moodOf(agent)
  const item = stuck.get(agent.id)
  if (!item || mood === 'waiting') return { mood, doing: doingOf(agent) }
  return { mood: 'waiting' as const, doing: stateOf(item) }
}

/** Who waits for a person, then who works, then the rest in the order they came. */
function busyFirst(
  rows: Row[],
  named: Map<string, AgentSummary>,
  stuck: Stuck,
) {
  const rank = (row: Row) => {
    const agent = named.get(row.id)
    return agent ? (RANK[standingOf(agent, stuck).mood] ?? 2) : 2
  }
  return [...rows].sort((a, b) => rank(a) - rank(b))
}

function HomeHead({
  line,
  phone,
}: {
  line: ReturnType<typeof brief> | null
  phone: boolean
}) {
  return (
    <header className="page__head home__head">
      <div className="brief">
        <h1>
          {line && !line.calm ? (
            <Link to="/activity">{line.text}</Link>
          ) : (
            (line?.text ?? 'Home')
          )}
        </h1>
        {line && <p>{line.state}</p>}
      </div>
      {phone && (
        <Link
          to="/menu"
          className="btn btn--sm home__menu"
          aria-label="Browse agents, teams and rooms"
        >
          <PanelLeft />
          <span>Browse</span>
        </Link>
      )}
    </header>
  )
}

/** The page's first line: what needs a person right now, or that nothing does. */
function brief(data: Data, rows: Row[], named: Map<string, AgentSummary>) {
  return headline({
    agents: rows.flatMap((row) => named.get(row.id) ?? []),
    work: data.work,
    failedToday: rows.reduce((sum, row) => sum + row.failed_today, 0),
    overBudget: rows.filter(
      (row) => pace(row.cost_month_usd, row.monthly_budget_usd) === 'over',
    ).length,
  })
}

function Board({
  data,
  rows,
  named,
  stuck,
  view,
  onView,
}: {
  data: Data
  rows: Row[]
  named: Map<string, AgentSummary>
  stuck: Stuck
  view: View
  onView: (view: View) => void
}) {
  const [pane, setPane] = useState<(typeof PANES)[number][0]>('agents')
  if (rows.length === 0)
    return (
      <Empty title="No agents to watch yet.">
        Agents you can read appear here with what they are doing and spending.
      </Empty>
    )
  return (
    <div className="home__grid" data-pane={pane}>
      <div className="tabs home__panes" role="group" aria-label="Show">
        {PANES.map(([id, label]) => (
          <button
            key={id}
            type="button"
            aria-pressed={pane === id}
            onClick={() => setPane(id)}
          >
            {label}
          </button>
        ))}
      </div>
      <AgentsBoard
        rows={rows}
        named={named}
        stuck={stuck}
        view={view}
        onView={onView}
      />
      <NowList work={data.work} named={named} />
      <RecentList recent={data.recent} named={named} />
      <aside className="home__rail" aria-label="Spend and platform">
        <Spend data={data} />
        <Platform data={data} />
      </aside>
    </div>
  )
}

const PANES = [
  ['agents', 'Agents'],
  ['now', 'Work'],
  ['spend', 'Spend'],
] as const

const VIEWS: [View, string, LucideIcon][] = [
  ['cards', 'Cards', LayoutGrid],
  ['list', 'List', List],
  ['org', 'Org chart', Network],
]

function AgentsBoard({
  rows,
  named,
  stuck,
  view,
  onView,
}: {
  rows: Row[]
  named: Map<string, AgentSummary>
  stuck: Stuck
  view: View
  onView: (view: View) => void
}) {
  const teams = useTeams()
  return (
    <section
      className="board-section board-section--agents"
      aria-labelledby="agents"
    >
      <div className="board-section__head">
        <h2 id="agents">Agents</h2>
        <div className="tabs" role="group" aria-label="Show agents as">
          {VIEWS.map(([id, label, Icon]) => (
            <button
              key={id}
              type="button"
              aria-pressed={view === id}
              onClick={() => onView(id)}
            >
              <Icon aria-hidden="true" />
              {label}
            </button>
          ))}
        </div>
      </div>
      {view === 'cards' ? (
        <Cards rows={rows} named={named} stuck={stuck} />
      ) : view === 'list' ? (
        <AgentsLedger rows={rows} named={named} stuck={stuck} />
      ) : teams.isPending ? (
        <Skeleton lines={4} width="50%" />
      ) : (
        <div
          className="board-section__scroll"
          tabIndex={0}
          aria-label="Org chart"
        >
          <OrgChart teams={teams.data ?? []} agents={[...named.values()]} />
        </div>
      )}
    </section>
  )
}

function Spend({ data }: { data: Data }) {
  const [measure, setMeasure] = useState<'cost_usd' | 'tokens'>('cost_usd')
  const unpriced = data.month.unpriced
  return (
    <section
      className="board-section board-section--spend"
      aria-labelledby="spend"
    >
      <div className="board-section__head">
        <h2 id="spend">Spend</h2>
        <div className="tabs" role="group" aria-label="Measure">
          <button
            type="button"
            aria-pressed={measure === 'cost_usd'}
            onClick={() => setMeasure('cost_usd')}
          >
            Cost
          </button>
          <button
            type="button"
            aria-pressed={measure === 'tokens'}
            onClick={() => setMeasure('tokens')}
          >
            Tokens
          </button>
        </div>
      </div>
      <dl className="figures">
        <Figure name="Today" spend={data.today} />
        <Figure name="7 days" spend={data.week} />
        <Figure name="This month" spend={data.month} />
      </dl>
      <DayBars
        days={data.days}
        measure={measure}
        format={measure === 'cost_usd' ? money : count}
        label={measure === 'cost_usd' ? 'Estimated cost' : 'Tokens'}
      />
      {data.models.length > 0 && (
        <details className="disclosure spend__models">
          <summary>Models, last 30 days</summary>
          <table className="table models">
            <thead>
              <tr>
                <th scope="col">Model</th>
                <th scope="col" className="num">
                  Tokens
                </th>
                <th scope="col" className="num">
                  Cost
                </th>
              </tr>
            </thead>
            <tbody>
              {data.models.map((model) => (
                <tr key={`${model.provider}/${model.model}`}>
                  <td className="models__name">{model.model}</td>
                  <td className="num">{count(model.tokens)}</td>
                  <td className="num">{modelCost(model)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </details>
      )}
      <p className="board-section__note">
        Estimates from each model&rsquo;s listed price, in UTC
        {data.prices_at ? '' : '; no price list has loaded yet'}.
        {unpriced > 0 &&
          ` ${count(unpriced)} ${unpriced === 1 ? 'response' : 'responses'} this month had no price and count only as tokens.`}
      </p>
    </section>
  )
}

function Figure({
  name,
  spend,
}: {
  name: string
  spend: components['schemas']['Spend']
}) {
  return (
    <div>
      <dt>{name}</dt>
      <dd>
        <strong>{money(spend.cost_usd)}</strong>
        <span>{count(spend.input_tokens + spend.output_tokens)} tokens</span>
      </dd>
    </div>
  )
}

/** Every agent as its cube, live: who works, who waits, and what each has spent. */
function Cards({
  rows,
  named,
  stuck,
}: {
  rows: Row[]
  named: Map<string, AgentSummary>
  stuck: Stuck
}) {
  return (
    <ul className="crew">
      {rows.map((row) => {
        const agent = named.get(row.id)
        return agent ? (
          <CrewCard
            key={row.id}
            row={row}
            agent={agent}
            {...standingOf(agent, stuck)}
          />
        ) : null
      })}
    </ul>
  )
}

type Standing = ReturnType<typeof standingOf>

function CrewCard({
  row,
  agent,
  mood,
  doing,
}: { row: Row; agent: AgentSummary } & Standing) {
  return (
    <li>
      <Link
        to="/agents/$agentId"
        params={{ agentId: agent.id }}
        className="crew-card"
        data-mood={mood}
      >
        <Cube avatar={agent.avatar} mood={mood} size={48} />
        <span className="crew-card__who">
          <strong>{agent.name}</strong>
          <span className="crew-card__doing">{doing}</span>
        </span>
        {row.failed_today > 0 && (
          <span className="crew-card__failed">
            {row.failed_today} failed today
          </span>
        )}
        <span className="crew-card__facts">
          <BudgetMeter
            spent={row.cost_month_usd}
            budget={row.monthly_budget_usd}
          />
          <span className="crew-card__open">
            <strong>{row.open_turns}</strong>
            <small>open</small>
          </span>
        </span>
      </Link>
    </li>
  )
}

function AgentsLedger({
  rows,
  named,
  stuck,
}: {
  rows: Row[]
  named: Map<string, AgentSummary>
  stuck: Stuck
}) {
  return (
    <div className="board-section__scroll" tabIndex={0} aria-label="Agents">
      <table className="table ledger">
        <thead>
          <tr>
            <th scope="col">Agent</th>
            <th scope="col" className="ledger__wide">
              Doing
            </th>
            <th scope="col" className="num ledger__wide">
              Open
            </th>
            <th scope="col" className="num ledger__wide">
              7 days
            </th>
            <th scope="col" className="ledger__money">
              This month
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => {
            const agent = named.get(row.id)
            return agent ? (
              <AgentRow
                key={row.id}
                row={row}
                agent={agent}
                {...standingOf(agent, stuck)}
              />
            ) : null
          })}
        </tbody>
      </table>
    </div>
  )
}

function AgentRow({
  row,
  agent,
  mood,
  doing,
}: { row: Row; agent: AgentSummary } & Standing) {
  return (
    <tr>
      <td>
        <Link
          to="/agents/$agentId/usage"
          params={{ agentId: agent.id }}
          className="ledger__agent"
        >
          <Cube
            agentId={agent.id}
            avatar={agent.avatar}
            mood={mood}
            size={28}
          />
          <span>
            <strong>{agent.name}</strong>
            <small className="ledger__narrow">
              {doing}
              {row.failed_today > 0 && <em>{row.failed_today} failed today</em>}
            </small>
          </span>
        </Link>
      </td>
      <td className="ledger__wide ledger__doing">
        <span
          className={`dot dot--${mood === 'waiting' ? mood : agent.activity}`}
          aria-hidden="true"
        />
        {doing}
        {row.failed_today > 0 && <em>{row.failed_today} failed today</em>}
      </td>
      <td className="num ledger__wide">{row.open_turns}</td>
      <td className="num ledger__wide">
        {count(row.tokens_week)}
        <small>{money(row.cost_week_usd)}</small>
      </td>
      <td className="ledger__money">
        <BudgetMeter
          spent={row.cost_month_usd}
          budget={row.monthly_budget_usd}
        />
      </td>
    </tr>
  )
}

const OPEN: Record<string, string> = {
  queued: 'Queued',
  running: 'Working',
  delegated: 'Waiting on delegates',
  waiting: 'Waiting for you',
}

function stateOf(item: Open) {
  if (item.error === 'budget_exhausted') return 'Paused by its budget'
  if (item.error === 'provider_usage_limit') return 'Waiting for plan usage'
  return OPEN[item.status] ?? item.status
}

const URGENCY = ['waiting', 'running', 'delegated', 'queued']

/** What waits for a person, then what runs, then what is queued. */
function byUrgency(work: Open[]) {
  return [...work].sort(
    (a, b) => URGENCY.indexOf(a.status) - URGENCY.indexOf(b.status),
  )
}

function workLink(item: { room?: string | null; agent: string }) {
  return item.room ? `/rooms/${item.room}` : `/agents/${item.agent}`
}

function NowList({
  work,
  named,
}: {
  work: Open[]
  named: Map<string, AgentSummary>
}) {
  return (
    <section className="board-section board-section--now" aria-labelledby="now">
      <div className="board-section__head">
        <h2 id="now">Now</h2>
        {work.length > 0 && (
          <span className="board-section__count">{work.length}</span>
        )}
      </div>
      {work.length === 0 && (
        <p className="board-section__note">Nothing is running.</p>
      )}
      <ul className="feed" tabIndex={0} aria-label="Open work">
        {byUrgency(work).map((item) => (
          <li key={item.turn} data-status={item.status}>
            <Link to={workLink(item)}>
              <span className="feed__line">
                <strong>{named.get(item.agent)?.name ?? 'An agent'}</strong>{' '}
                <span className="feed__state">{stateOf(item)}</span>
              </span>
              <span className="feed__text">{preview(item.message)}</span>
            </Link>
            <time dateTime={item.since}>{when(item.since)}</time>
          </li>
        ))}
      </ul>
    </section>
  )
}

function preview(text: string) {
  return text
    .replace(/[*_`#>~]+/g, '')
    .replace(/\s+/g, ' ')
    .trim()
}

const RECENT: Record<string, [LucideIcon, string]> = {
  turn_complete: [CircleCheck, 'finished'],
  turn_failed: [CircleX, 'failed'],
  turn_cancelled: [CircleX, 'was stopped'],
  dream: [Moon, 'dreamed'],
  skill: [BookOpen, 'wrote a skill'],
}

function RecentList({
  recent,
  named,
}: {
  recent: Recent[]
  named: Map<string, AgentSummary>
}) {
  return (
    <section
      className="board-section board-section--latest"
      aria-labelledby="latest"
    >
      <div className="board-section__head">
        <h2 id="latest">Latest</h2>
      </div>
      {recent.length === 0 && (
        <p className="board-section__note">Nothing has happened yet.</p>
      )}
      <ul className="feed" tabIndex={0} aria-label="Latest events">
        {recent.map((item, index) => {
          const [Icon, verb] = RECENT[item.kind] ?? [CircleCheck, item.kind]
          return (
            <li key={`${item.kind}:${item.at}:${index}`} data-kind={item.kind}>
              <Link to={item.kind === 'skill' ? '/skills' : workLink(item)}>
                <span className="feed__line">
                  <Icon aria-hidden="true" />
                  <strong>
                    {named.get(item.agent)?.name ?? 'An agent'}
                  </strong>{' '}
                  {verb}
                </span>
                {item.text && (
                  <span className="feed__text">{preview(item.text)}</span>
                )}
              </Link>
              <time dateTime={item.at}>{when(item.at)}</time>
            </li>
          )
        })}
      </ul>
    </section>
  )
}

/** What the orchestrator says about itself; readiness covers the database, nothing more. */
function Platform({ data }: { data: Data }) {
  const installation = useInstallation()
  const ready = useQuery({
    queryKey: ['ready'],
    queryFn: () => admin.ready().then((response) => response.ok),
    refetchInterval: 15_000,
  })
  return (
    <section className="platform-strip" aria-label="Installation">
      <dl className="facts">
        <div>
          <dt>Database</dt>
          <dd data-bad={ready.data === false}>
            {ready.data === undefined
              ? 'Checking…'
              : ready.data
                ? 'Ready'
                : 'Not ready'}
          </dd>
        </div>
        <div>
          <dt>Sandbox</dt>
          <dd>{installation.data ? sandboxLabel(installation.data) : '…'}</dd>
        </div>
        {data.model && (
          <div>
            <dt>Model</dt>
            <dd className="facts__wrap">{data.model}</dd>
          </div>
        )}
        {data.people > 0 && (
          <>
            <div>
              <dt>People</dt>
              <dd>{data.people}</dd>
            </div>
            <div>
              <dt>Rooms</dt>
              <dd>{data.rooms}</dd>
            </div>
            <div>
              <dt>Files stored</dt>
              <dd>{fileSize(data.stored_bytes)}</dd>
            </div>
          </>
        )}
      </dl>
    </section>
  )
}
