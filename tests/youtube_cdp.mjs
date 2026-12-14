import { readFile } from 'node:fs/promises';
import { setTimeout as delay } from 'node:timers/promises';

const port = Number(process.argv[2]);
const probe = await readFile(new URL('./youtube_probe.js', import.meta.url), 'utf8');
const deadline = Date.now() + 35_000;
let target;
while (!target && Date.now() < deadline) {
    const pages = await fetch(`http://127.0.0.1:${port}/json/list`, {
        signal: AbortSignal.timeout(1500),
    }).then(res => res.json()).catch(() => []);
    target = pages.find(page => page.type === 'page' && /^https:\/\/(www|m)\.youtube\.com\/watch\?/.test(page.url));
    if (!target) await delay(200);
}
if (!target) throw new Error('YouTube watch page not found in the test WebView');

const url = new URL(target.webSocketDebuggerUrl);
url.hostname = '127.0.0.1';
url.port = String(port);
const ws = new WebSocket(url);
try {
    await new Promise((resolve, reject) => {
        ws.addEventListener('open', resolve, { once: true });
        ws.addEventListener('error', reject, { once: true });
    });
    const expression = `new Promise(resolve => {
        ${probe}
        let last = null;
        observeYoutube(state => { last = state; if (state.passed || state.blocked) resolve(state); });
        setTimeout(() => resolve(last), ${Math.max(0, deadline - Date.now())});
    })`;
    const state = await new Promise((resolve, reject) => {
        ws.addEventListener('error', reject, { once: true });
        ws.addEventListener('close', () => reject(new Error('Test WebView disconnected')), { once: true });
        ws.addEventListener('message', ({ data }) => {
            const msg = JSON.parse(data);
            if (msg.id !== 1) return;
            if (msg.error || msg.result.exceptionDetails) {
                reject(new Error(JSON.stringify(msg.error ?? msg.result.exceptionDetails)));
            } else {
                resolve(msg.result.result.value);
            }
        });
        ws.send(JSON.stringify({ id: 1, method: 'Runtime.evaluate',
            params: { expression, awaitPromise: true, returnByValue: true } }));
    });
    if (state?.blocked) throw new Error('YouTube requires sign-in to confirm this client is not a bot');
    if (!state?.passed) throw new Error(`YouTube frames did not advance: ${JSON.stringify(state)}`);
    console.log(`YouTube watch page: ${JSON.stringify(state)}`);
} finally {
    ws.close();
}
