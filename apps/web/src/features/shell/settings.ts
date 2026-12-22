import type { Schemas } from '../../api/types'

/** Settings in the order people look for them: their own, who may do what, what agents run on, the installation. */
export const SETTINGS = [
  {
    title: 'You',
    pages: [
      ['/you', 'Profile'],
      ['/connections', 'Your connections'],
    ],
  },
  {
    title: 'Access',
    pages: [
      ['/platform/people', 'People'],
      ['/platform/groups', 'Groups and access'],
      ['/platform/ownership', 'Ownership'],
      ['/platform/sign-in', 'Sign-in'],
      ['/platform/audit', 'Audit log'],
    ],
  },
  {
    title: 'Agents',
    pages: [
      ['/platform/providers', 'AI providers'],
      ['/platform/connections', 'Connections'],
      ['/platform/mcp', 'MCP servers'],
      ['/platform/vault', 'Vault'],
      ['/platform/speech', 'Speech'],
      ['/platform/meetings', 'Meetings'],
      ['/platform/tasks', 'Tasks'],
    ],
  },
  {
    title: 'System',
    pages: [
      ['/platform/general', 'General'],
      ['/platform/backup', 'Backup'],
      ['/platform/health', 'Health'],
    ],
  },
] as const

/** The pages an auditor can read beside their own. */
const AUDITED: readonly string[] = [
  '/platform/people',
  '/platform/groups',
  '/platform/ownership',
  '/platform/audit',
  '/platform/health',
]

/** The groups a role opens: everyone has their own, the rest is for those who run or audit the installation. */
export function settingsFor(role: Schemas['Role'] | undefined) {
  return SETTINGS.map(({ title, pages }) => ({
    title,
    pages: pages.filter(([to]) =>
      title === 'You'
        ? // Administrators connect accounts for everyone, under Agents.
          role !== 'administrator' || to !== '/connections'
        : role === 'administrator' ||
          (role === 'auditor' && AUDITED.includes(to)),
    ),
  })).filter(({ pages }) => pages.length > 0)
}

export const settingsPages = SETTINGS.flatMap(
  ({ pages }): readonly (readonly [string, string])[] => pages,
)
