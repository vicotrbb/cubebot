import {
  Activity,
  AudioLines,
  BookOpen,
  Brain,
  ChartColumn,
  Folder,
  KeyRound,
  LayoutGrid,
  Moon,
  Plug,
  Repeat,
  Sunrise,
  UserRoundCog,
  UsersRound,
  type LucideIcon,
} from 'lucide-react'
import {
  can,
  type AgentSummary,
  type Capability,
  type Session,
} from '../../api/types'

export type AgentTab = {
  to: string
  label: string
  needs: Capability
  icon: LucideIcon
}

/** What an administrator sees of an agent nobody shared with them. */
const OPERATED = ['Usage', 'Connections', 'Access', 'Status']

const at = (
  part: string,
  label: string,
  needs: Capability,
  icon: LucideIcon,
): AgentTab => ({ to: `/agents/$agentId/${part}`, label, needs, icon })

const TABS = [
  at('about', 'About', 'agent_manage', UserRoundCog),
  at('usage', 'Usage', 'conversation_read', ChartColumn),
  at('memories', 'Memories', 'memory_read', Brain),
  at('dreams', 'Dreams', 'memory_read', Moon),
  at('skills', 'Skills', 'agent_manage', BookOpen),
  at('routines', 'Routines', 'conversation_read', Repeat),
  at('wakes', 'Wakes', 'conversation_read', Sunrise),
  at('apps', 'Apps', 'conversation_send', LayoutGrid),
  at('speech', 'Speech', 'agent_manage', AudioLines),
  at('vault', 'Vault', 'browser_view', KeyRound),
  at('connections', 'Connections', 'agent_manage', Plug),
  at('files', 'Files', 'workspace_read', Folder),
  at('access', 'Access', 'agent_manage', UsersRound),
  at('status', 'Status', 'agent_manage', Activity),
]

/** Sharing has nobody to share with in a solo install; auditors read who has access and what the agent is told, guests never share. */
export function tabsFor(agent: AgentSummary, me: Session, solo: boolean) {
  return TABS.filter((tab) => {
    const open =
      can(agent, tab.needs) || (agent.operates && OPERATED.includes(tab.label))
    if (tab.label === 'About') return open || me.role === 'auditor'
    if (tab.label !== 'Access') return open
    if (solo || me.role === 'guest') return false
    return me.role === 'auditor' || open
  })
}
