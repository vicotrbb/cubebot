// @ts-expect-error bun provides this at test time
import { expect, test } from 'bun:test'
import { crumbs, pageTitle } from './title'

const named = [
  { id: 'a1', name: 'Ayla' },
  { id: 'r1', name: 'Launch' },
  { id: 't1', name: 'Operations' },
]

test('names the page, an agent by name, and falls back to the product', () => {
  expect(pageTitle('/tasks/x', named)).toBe('Tasks · Cubebot')
  expect(pageTitle('/agents/a1/status', named)).toBe('Ayla · Cubebot')
  expect(pageTitle('/agents/new', named)).toBe('New agent · Cubebot')
  expect(pageTitle('/agents/gone', named)).toBe('Cubebot')
  expect(pageTitle('/')).toBe('Home · Cubebot')
  expect(pageTitle('/platform/audit')).toBe('Audit log · Cubebot')
  expect(pageTitle('/rooms/new')).toBe('New room · Cubebot')
  expect(pageTitle('/rooms/r1', named)).toBe('Launch · Cubebot')
  expect(pageTitle('/teams/t1', named)).toBe('Operations · Cubebot')
})

test('the trail links back only to pages that exist', () => {
  expect(crumbs('/agents/a1/usage', named)).toEqual([
    { label: 'Agents' },
    { label: 'Ayla', to: '/agents/a1' },
    { label: 'Usage', to: '/agents/a1/usage' },
  ])
  expect(crumbs('/platform/people')).toEqual([
    { label: 'Settings', to: '/platform' },
    { label: 'People', to: '/platform/people' },
  ])
  expect(crumbs('/you')).toEqual([
    { label: 'Settings', to: '/platform' },
    { label: 'Profile', to: '/you' },
  ])
  expect(crumbs('/meetings/unnamed')).toEqual([
    { label: 'Meetings', to: '/meetings' },
  ])
})
