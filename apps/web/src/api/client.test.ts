import test from 'node:test'
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import createClient from 'openapi-fetch'
import {
  ApiError,
  agents,
  history,
  merge,
  messageProblem,
  rejectedInput,
  resumeAfter,
} from './client'
import type { paths } from './schema'
import { keys, markRead, queryClient } from '../app/queries'

test('message validation uses the server UTF-8 byte bound and keeps definite rejections editable', () => {
  assert.equal(messageProblem('a'.repeat(16384)), null)
  assert.match(messageProblem('界'.repeat(6000)) ?? '', /16 KiB/)
  assert.match(messageProblem('null\0byte') ?? '', /null/)
  assert.equal(rejectedInput(new ApiError(400)), true)
  assert.equal(rejectedInput(new ApiError(413)), true)
  assert.equal(rejectedInput(new ApiError(503)), false)
  assert.equal(rejectedInput(new Error('connection lost')), false)
})

test('agent loading follows every authorization-filtered page', async () => {
  const items = Array.from({ length: 101 }, (_, index) => ({
    id: String(index).padStart(3, '0'),
    name: 'Agent',
    instructions: '',
    revision: 1,
    idle_policy: 'sleep',
  }))
  const requests: string[] = []
  const server = createServer((request, response) => {
    const url = new URL(request.url ?? '/', 'http://localhost')
    const after = url.searchParams.get('after') ?? ''
    requests.push(after)
    response.setHeader('content-type', 'application/json')
    response.end(
      JSON.stringify(items.filter((item) => item.id > after).slice(0, 100)),
    )
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const address = server.address()
  if (!address || typeof address === 'string')
    throw new Error('missing test listener')
  const client = createClient<paths>({
    baseUrl: `http://127.0.0.1:${address.port}`,
  })
  try {
    assert.equal((await agents(client)).length, 101)
    assert.deepEqual(requests, ['', '099'])
  } finally {
    await new Promise<void>((resolve, reject) =>
      server.close((error) => (error ? reject(error) : resolve())),
    )
  }
})

test('turn snapshots keep sequence order and never undo a finished turn', () => {
  const turn = (id: string, sequence: number, status: string) => ({
    id,
    sequence,
    status,
    sender: 'ada',
    message: 'run',
    response: null,
    error: null,
    terminal: [],
    children: [],
    steering: [],
    attachments: [],
    message_attachments: [],
    message_deleted: false,
    response_deleted: false,
  })
  const finished = merge(
    [turn('b', 2, 'queued')],
    [turn('a', 1, 'complete'), turn('b', 2, 'running')],
  )
  assert.deepEqual(
    finished.map((item) => [item.id, item.status]),
    [
      ['a', 'complete'],
      ['b', 'running'],
    ],
  )
  const stale = merge(finished, [turn('a', 1, 'running')])
  assert.equal(stale[0]?.status, 'complete')
  const late = merge(stale, [{ ...turn('a', 1, 'cancelled') }])
  assert.equal(late[0]?.status, 'cancelled')
  const failed = merge([turn('c', 3, 'failed')], [turn('c', 3, 'running')])
  assert.equal(failed[0]?.status, 'failed')
})

test('marking a room read clears its unread mark and never moves the cursor back', async () => {
  const requests: string[] = []
  let status = 200
  const client = createClient<paths>({
    baseUrl: 'http://cubebot.test',
    fetch: async (request) => {
      requests.push(`${request.method} ${new URL(request.url).pathname}`)
      return new Response('{"sequence":0}', {
        status,
        headers: { 'content-type': 'application/json' },
      })
    },
  })
  const room = { last_sequence: 5, read_sequence: 2 }
  queryClient.setQueryData(keys.rooms, [
    { ...room, id: 'one' },
    { ...room, id: 'two' },
  ])
  const cursors = () =>
    queryClient
      .getQueryData<{ id: string; read_sequence: number }[]>(keys.rooms)
      ?.map((item) => item.read_sequence)
  await markRead('rooms', 'one', 5, client)
  await markRead('rooms', 'one', 3, client)
  status = 503
  await markRead('rooms', 'two', 5, client)
  assert.deepEqual(cursors(), [5, 2])
  assert.deepEqual(requests, [
    'PUT /api/rooms/one/read',
    'PUT /api/rooms/one/read',
    'PUT /api/rooms/two/read',
  ])
})

test('history starts where it is told and pages on from there', async () => {
  const asked: number[] = []
  const full = Array.from({ length: 100 }, (_, index) => ({
    sequence: 41 + index,
  }))
  const items = await history(async (after) => {
    asked.push(after)
    return after === 40 ? full : []
  }, 40)
  assert.deepEqual(asked, [40, 140])
  assert.equal(items.length, 100)
})

test('a reconnect resumes at the oldest item that can change, else after the newest', () => {
  const items = [{ sequence: 3 }, { sequence: 7 }, { sequence: 9 }]
  const open =
    (...sequences: number[]) =>
    (item: { sequence: number }) =>
      sequences.includes(item.sequence)
  assert.equal(resumeAfter(items, open(7, 9)), 6)
  assert.equal(resumeAfter(items, open()), 9)
  assert.equal(resumeAfter([], open()), 0)
})
