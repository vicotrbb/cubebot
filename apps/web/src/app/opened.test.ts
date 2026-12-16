// @ts-expect-error bun provides this at test time
import { expect, test } from 'bun:test'
import { forgetOpened, recall, remember } from './opened'

test('keeps the most recently opened transcripts and forgets on sign-out', () => {
  for (let i = 0; i < 21; i++) remember(`c${i}`, [i])
  expect(recall('c0')).toBeUndefined()
  expect(recall<number>('c1')).toEqual([1])
  remember('c1', [1, 2])
  remember('c21', [21])
  expect(recall('c2')).toBeUndefined()
  expect(recall<number>('c1')).toEqual([1, 2])
  forgetOpened()
  expect(recall('c1')).toBeUndefined()
})
