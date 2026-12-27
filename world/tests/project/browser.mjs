// Plays the browser of the test: loads the page and its two files, listens on
// the socket that Vite opens for a page, and prints what it is told.
import fs from 'node:fs'

const base = 'http://localhost:5173'
let page
for (let i = 0; !page && i < 300; i++) {
  page = await fetch(base + '/', { headers: { accept: 'text/html' } }).catch(() => new Promise((r) => setTimeout(r, 100)))
}
console.log('page', page.status, (await page.text()).includes('/@vite/client'))
const client = await (await fetch(base + '/@vite/client')).text()
for (const path of ['/src/main.tsx', '/src/App.tsx']) {
  const answer = await fetch(base + path)
  console.log(path, answer.status, answer.headers.get('content-type'), (await answer.text()).includes('jsxDEV'))
}
const token = client.match(/const wsToken = "([^"]*)"/)[1]
const socket = new WebSocket(`ws://localhost:5173/?token=${token}`, 'vite-hmr')
socket.onerror = () => console.log('the socket failed')
socket.onmessage = async (event) => {
  const said = JSON.parse(event.data)
  console.log('told:', said.type, ...(said.updates ?? []).map((u) => `${u.type} ${u.path}`))
  if (said.type === 'connected') fs.writeFileSync('/tmp/listening', '')
  for (const { path, timestamp } of said.updates ?? []) {
    const text = await (await fetch(`${base}${path}?t=${timestamp}`)).text()
    console.log('the new file says:', text.match(/children: \[\s*"([^"]*)"/)[1])
  }
}
