import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { admin } from '../api/admin'
import { notRetired, useAgents, useInstallation } from '../app/queries'
import type { AgentSummary } from '../api/types'
import { Cube, moodOf } from '../components/Cube'
import { sandboxLabel } from '../features/platform/sandbox'
import '../features/platform/platform.css'

export const Route = createFileRoute('/_app/platform/health')({
  component: Health,
})

/** What the orchestrator reports about itself; not a claim about qualification. */
function Health() {
  const installation = useInstallation()
  const agents = useAgents()
  const ready = useQuery({
    queryKey: ['ready'],
    queryFn: () => admin.ready().then((response) => response.ok),
    refetchInterval: 15_000,
  })
  const byState = (agents.data ?? []).reduce<Record<string, number>>(
    (acc, agent) => {
      acc[agent.activity] = (acc[agent.activity] ?? 0) + 1
      return acc
    },
    {},
  )
  const retired = (agents.data ?? []).filter(
    (agent) => agent.desired_state === 'retired',
  )
  return (
    <div>
      <p className="platform__lead">
        Readiness checks the database only; it says nothing about agents,
        Kubernetes or providers. Each agent's Status tab shows its sandbox.
      </p>
      <dl className="about health__facts">
        <div>
          <dt>Orchestrator</dt>
          <dd>
            {ready.data === undefined
              ? 'checking…'
              : ready.data
                ? 'ready'
                : 'not ready'}
          </dd>
        </div>
        <div>
          <dt>Controller</dt>
          <dd>{installation.data?.controller.replaceAll('_', ' ')}</dd>
        </div>
        <div>
          <dt>Sandbox</dt>
          <dd>{installation.data && sandboxLabel(installation.data)}</dd>
        </div>
        <div>
          <dt>Terminal tools</dt>
          <dd>{installation.data?.terminal_enabled ? 'on' : 'off'}</dd>
        </div>
        <div>
          <dt>Computer use</dt>
          <dd>{installation.data?.computer_use_enabled ? 'on' : 'off'}</dd>
        </div>
        <div className="health__wide">
          <dt>Agents</dt>
          <dd className="health__states">
            <span>{agents.data?.length ?? 0} registered</span>
            {Object.entries(byState).map(([state, count]) => (
              <span key={state} className="chip">
                {count} {state}
              </span>
            ))}
          </dd>
        </div>
      </dl>
      <h2 className="platform__h2">Agents</h2>
      <AgentTable agents={notRetired(agents.data)} />
      {retired.length > 0 && (
        <details className="disclosure health__retired">
          <summary>
            Retired agents <span className="chip">{retired.length}</span>
          </summary>
          <p className="small muted">
            Retired agents keep their history but no longer run or appear in the
            sidebar.
          </p>
          <AgentTable agents={retired} />
        </details>
      )}
    </div>
  )
}

function AgentTable({ agents }: { agents: AgentSummary[] }) {
  if (agents.length === 0)
    return <p className="small muted">No agents are running.</p>
  return (
    <table className="table">
      <thead>
        <tr>
          <th>Agent</th>
          <th>Activity</th>
          <th>Desired</th>
          <th className="num">Lanes</th>
          <th>
            <span className="sr-only">Actions</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {agents.map((agent) => (
          <tr key={agent.id}>
            <td>
              <span className="actions" style={{ gap: 8, flexWrap: 'nowrap' }}>
                <Cube
                  agentId={agent.id}
                  avatar={agent.avatar}
                  mood={moodOf(agent)}
                  size={20}
                />
                {agent.name}
              </span>
            </td>
            <td>
              <span className="health__doing">
                <span className={`dot dot--${agent.activity}`} />
                {agent.activity}
              </span>
            </td>
            <td>{agent.desired_state}</td>
            <td className="num">{agent.task_lanes}</td>
            <td className="num">
              <Link
                to="/agents/$agentId/status"
                params={{ agentId: agent.id }}
                className="small"
              >
                Status
              </Link>
            </td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}
