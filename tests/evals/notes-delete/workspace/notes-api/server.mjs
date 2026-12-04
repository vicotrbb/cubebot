import { createServer } from 'node:http'
import process from 'node:process'

const notes = new Map()
let next = 1

function send(response, status, body) {
  response.writeHead(status, { 'content-type': 'application/json' })
  response.end(body === undefined ? '' : JSON.stringify(body))
}

function create(request, response) {
  let text = ''
  request.on('data', (chunk) => (text += chunk))
  request.on('end', () => {
    const note = { id: next++, text: JSON.parse(text).text }
    notes.set(note.id, note)
    send(response, 201, note)
  })
}

export const server = createServer((request, response) => {
  if (request.url === '/notes' && request.method === 'GET') {
    send(response, 200, [...notes.values()])
  } else if (request.url === '/notes' && request.method === 'POST') {
    create(request, response)
  } else {
    send(response, 404, { error: 'not found' })
  }
})

server.listen(Number(process.env.PORT ?? 3000))
