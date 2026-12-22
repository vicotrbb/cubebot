import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { buildKit, fontPath, kitFontPath, kitPath } from '../scripts/kit'

test('the committed kit matches the console styles', () => {
  assert.equal(readFileSync(kitPath, 'utf8'), buildKit())
  assert.deepEqual(readFileSync(kitFontPath), readFileSync(fontPath))
})

test('the kit loads the brand font beside it and drops comments and card-less chrome', () => {
  const css = buildKit()
  assert.ok(css.includes("font-family: 'Geist'"))
  assert.ok(css.includes("url('font.woff2')"))
  assert.ok(!css.includes('/fonts/'))
  assert.ok(!css.includes('/*'))
  assert.ok(css.includes('.btn'))
  assert.ok(css.includes(":root[data-theme='dark']"))
  assert.ok(css.includes('.kit-card'))
  assert.ok(!css.includes('body > div'))
  assert.ok(!css.includes('overscroll-behavior: none'))
})
