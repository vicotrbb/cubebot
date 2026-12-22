import type { components } from './schema'

export type Schemas = components['schemas']
export type AgentSummary = Schemas['Agent']
export type RoomSummary = Schemas['Room']
export type Preferences = Required<Schemas['Preferences']>
export type Installation = Schemas['InstallationSummary']
export type Session = Schemas['Account']

export const CAPABILITIES = [
  'agent_manage',
  'conversation_read',
  'conversation_send',
  'memory_read',
  'memory_edit',
  'workspace_read',
  'workspace_write',
  'browser_view',
  'browser_control',
  'room_manage',
] as const
export type Capability = (typeof CAPABILITIES)[number]

/** What the viewer may do with an agent; being an administrator adds only `agent.operates`. */
export function can(agent: AgentSummary, capability: Capability) {
  return agent.capabilities.includes(capability)
}
