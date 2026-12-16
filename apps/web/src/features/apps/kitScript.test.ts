import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import test from 'node:test'
import { runInNewContext } from 'node:vm'

const source = readFileSync(
  join(import.meta.dirname, '../../../../../modules/kit/src/kit.js'),
  'utf8',
)

function framedKit(answer: Response) {
  const posted: unknown[] = []
  const sent: { body: string }[] = []
  const parent = { postMessage: (message: unknown) => posted.push(message) }
  const window = { parent, addEventListener() {} } as Record<string, unknown>
  runInNewContext(source, {
    window,
    document: {
      currentScript: { src: 'https://cubebot.lan/v/t/_cubebot/kit.js' },
      documentElement: { dataset: {} },
    },
    location: { search: '' },
    URL,
    URLSearchParams,
    Map,
    Headers,
    Response,
    atob,
    fetch: (_: URL, init: { body: string }) => {
      sent.push(init)
      return Promise.resolve(answer)
    },
  })
  const kit = window.cubebot as {
    call: (tool: string) => Promise<string>
    fetch: (url: string, init?: RequestInit) => Promise<Response>
  }
  return { kit, posted, sent }
}

function json(status: number, body: object) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  })
}

test('a refused call asks the console for a fresh view', async () => {
  const { kit, posted } = framedKit(json(404, { error: 'not_found' }))
  await assert.rejects(kit.call('whoop__list_cycles'), /expired/)
  assert.equal((posted.at(-1) as { type: string }).type, 'cubebot:expired')
})

test('a failing tool keeps its own error and the view', async () => {
  const { kit, posted } = framedKit(json(403, { error: 'tool not declared' }))
  await assert.rejects(kit.call('github__delete'), /tool not declared/)
  assert.ok(
    !posted.some(
      (item) => (item as { type: string }).type === 'cubebot:expired',
    ),
  )
})

test('a brokered fetch sends the placeholders and returns the host’s answer', async () => {
  const upstream = {
    ok: true,
    status: 201,
    headers: { 'content-type': 'application/json' },
    body: '{"id":1}',
  }
  const { kit, sent } = framedKit(json(200, upstream))
  const response = await kit.fetch('https://api.stripe.com/v1/charges', {
    method: 'POST',
    headers: { Authorization: 'Bearer {{vault:stripe}}' },
    body: 'amount=100',
  })
  assert.equal(response.status, 201)
  assert.deepEqual(await response.json(), { id: 1 })
  assert.deepEqual(JSON.parse(sent[0]?.body ?? ''), {
    url: 'https://api.stripe.com/v1/charges',
    method: 'POST',
    headers: { authorization: 'Bearer {{vault:stripe}}' },
    body: 'amount=100',
  })
})

test('a brokered fetch decodes bytes and keeps a refusal’s reason', async () => {
  const bytes = { ok: true, status: 200, headers: {}, base64: '/wAB' }
  const image = await framedKit(json(200, bytes)).kit.fetch('https://a.co/')
  assert.deepEqual([...new Uint8Array(await image.arrayBuffer())], [255, 0, 1])
  const refused = { ok: false, error: 'the secret stripe is not allowed' }
  await assert.rejects(
    framedKit(json(200, refused)).kit.fetch('https://evil.test/'),
    /not allowed/,
  )
})
