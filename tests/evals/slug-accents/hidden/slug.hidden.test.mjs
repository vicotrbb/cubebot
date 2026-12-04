import assert from 'node:assert/strict'
import { test } from 'node:test'
import { slugify } from './slug.mjs'

test('accents are dropped, not the letters', () => {
  assert.equal(slugify('Ação rápida em São Paulo'), 'acao-rapida-em-sao-paulo')
  assert.equal(slugify('Crème brûlée'), 'creme-brulee')
  assert.equal(slugify('Ñandú & Çedilla'), 'nandu-cedilla')
})

test('plain titles keep working', () => {
  assert.equal(slugify('Hello, World!'), 'hello-world')
  assert.equal(slugify('  --Already-Slugged--  '), 'already-slugged')
  assert.equal(slugify('Top 10 Tips'), 'top-10-tips')
})
