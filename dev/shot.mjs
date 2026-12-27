// Drives the running app over its debugging port and takes pictures of it.
// node shot.mjs <port> <out folder> <steps.json>   steps: {"js": "..."} {"wait": ms} {"until": "expr"} {"shot": "name"} {"key": "Escape"} {"size": [w, h]} {"drag": ["from sel", "to sel"]} {"click": "sel"}
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs'
const [port, out, file] = process.argv.slice(2)
mkdirSync(out, { recursive: true })
let page
for (let i = 0; i < 60 && !page; i++) { try { page = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page') } catch {} if (!page) await new Promise((r) => setTimeout(r, 300)) }
if (!page) throw new Error('no page')
const ws = new WebSocket(page.webSocketDebuggerUrl)
await new Promise((r) => (ws.onopen = r))
let n = 0
const wait = new Map()
ws.onmessage = (e) => {
  const m = JSON.parse(e.data)
  if (m.id) { wait.get(m.id)?.(m); wait.delete(m.id) }
  else if (m.method === 'Runtime.exceptionThrown') console.log('EXCEPTION', m.params.exceptionDetails.exception?.description?.slice(0, 600) ?? m.params.exceptionDetails.text)
  else if (m.method === 'Runtime.consoleAPICalled' && ['error', 'warning'].includes(m.params.type)) console.log('CONSOLE', m.params.type, m.params.args.map((a) => a.value ?? a.description).join(' ').slice(0, 500))
  else if (m.method === 'Log.entryAdded' && m.params.entry.level === 'error') console.log('LOG', m.params.entry.text.slice(0, 200), m.params.entry.url ?? '')
}
const send = (method, params = {}) => new Promise((r) => { const id = ++n; wait.set(id, r); ws.send(JSON.stringify({ id, method, params })) })
const js = async (x) => { const r = await send('Runtime.evaluate', { expression: x, awaitPromise: true, returnByValue: true }); if (r.result?.exceptionDetails) console.log('JS', x.slice(0, 80), r.result.exceptionDetails.exception?.description?.slice(0, 300)); return r.result?.result?.value }
const sleep = (t) => new Promise((r) => setTimeout(r, t))
await send('Runtime.enable'); await send('Log.enable'); await send('Page.enable')
const mid = (s) => js(`(() => { const e = document.querySelector(${JSON.stringify(s)}); if (!e) return null; e.scrollIntoView({block:'nearest'}); const b = e.getBoundingClientRect(); return [b.x + b.width / 2, b.y + b.height / 2] })()`)
const mouse = (type, [x, y], more = {}) => send('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, ...more })
for (const s of JSON.parse(readFileSync(file, 'utf8'))) {
  if (s.size) await send('Emulation.setDeviceMetricsOverride', { width: s.size[0], height: s.size[1], deviceScaleFactor: 1, mobile: false })
  if (s.wait) await sleep(s.wait)
  if (s.until) { const t = Date.now(); while (!(await js(s.until))) { if (Date.now() - t > (s.max ?? 15000)) { console.log('TIMED OUT', s.until); break } await sleep(100) } }
  if (s.js) { const v = await js(s.js); if (v !== undefined && v !== null) console.log('=>', typeof v === 'string' ? v : JSON.stringify(v)) }
  if (s.click) { const p = await mid(s.click); if (!p) { console.log('NO', s.click); continue } await mouse('mouseMoved', p, { buttons: 0 }); await mouse('mousePressed', p); await mouse('mouseReleased', p) }
  if (s.drag) { const [a, b] = [await mid(s.drag[0]), await mid(s.drag[1])]; if (!a || !b) { console.log('NO', s.drag); continue } await mouse('mouseMoved', a, { buttons: 0 }); await mouse('mousePressed', a); for (let i = 1; i <= 8; i++) { await mouse('mouseMoved', [a[0] + (b[0] - a[0]) * i / 8, a[1] + (b[1] - a[1]) * i / 8]); await sleep(16) } if (s.hold) { const r = await send('Page.captureScreenshot', { format: 'png' }); writeFileSync(`${out}/${s.hold}.png`, Buffer.from(r.result.data, 'base64')) } await mouse('mouseReleased', b) }
  if (s.key) for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key: s.key, code: s.code ?? s.key, modifiers: s.mod ?? 0, windowsVirtualKeyCode: s.vk ?? 0 })
  if (s.shot) { const r = await send('Page.captureScreenshot', { format: 'png' }); if (r.result?.data) writeFileSync(`${out}/${s.shot}.png`, Buffer.from(r.result.data, 'base64')); else console.log('no picture', JSON.stringify(r).slice(0, 200)) }
}
ws.close()
