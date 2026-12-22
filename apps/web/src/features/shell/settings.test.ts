// @ts-expect-error bun provides this at test time
import { expect, test } from 'bun:test'
import { settingsFor, settingsPages } from './settings'

const pages = (role: Parameters<typeof settingsFor>[0]) =>
  settingsFor(role).flatMap((group) => group.pages.map(([to]) => to))

test('each role sees only the settings it may open', () => {
  expect(pages('member')).toEqual(['/you', '/connections'])
  expect(pages(undefined)).toEqual(pages('member'))
  expect(pages('administrator')).toEqual(settingsPages.map(([to]) => to))
  expect(pages('administrator').slice(0, 2)).toEqual(pages('member'))
  expect(pages('auditor')).toContain('/platform/audit')
  expect(pages('auditor')).not.toContain('/platform/providers')
  expect(settingsFor('auditor').map((group) => group.title)).toEqual([
    'You',
    'Access',
    'System',
  ])
})
