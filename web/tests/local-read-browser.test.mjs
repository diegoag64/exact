import {expect, test} from 'bun:test';
import {cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname, join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const fixture = join(import.meta.dir, 'fixtures/local-read');

function serveSite(out) {
  const serve = staticPublication(out);
  return Bun.serve({hostname: '127.0.0.1', port: 0, fetch: async request => {
    const {pathname} = new URL(request.url);
    const {found} = await serve(pathname);
    const type = /\.m?js$/.test(pathname) ? 'text/javascript' : 'text/html; charset=utf-8';
    return new Response(found.body, {headers: {'Content-Type': type}});
  }});
}

for (const dev of [false, true]) test('a routed local read keeps its guard and latest answer, dev=' + dev, async () => {
  const root = mkdtempSync(join(tmpdir(), 'exact-local-read-'));
  const out = join(root, 'site');
  let browser, server;
  try {
    const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build',
      fixture, ...dev ? ['--dev'] : [], '--out', out, '--json']);
    expect(built.exitCode, built.stdout.toString().slice(0, 1300)).toBe(0);
    writeFileSync(out + '.json', built.stdout);
    server = serveSite(out);
    browser = await suiteBrowser();
    const page = await browser.newPage(), errors = [];
    page.setDefaultTimeout(5000);
    page.on('pageerror', error => errors.push(error.message));
    const shows = (id, text) => page.getByTestId(id).and(page.getByText(text, {exact: true})).waitFor();
    const asks = names => page.waitForFunction(
      names => JSON.stringify(window.replies?.map(([name]) => name)) === names, JSON.stringify(names));
    const answer = (index, value) => page.evaluate(async ([index, value]) => {
      window.replies[index][1](value);
      await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    }, [index, value]);

    await page.goto(new URL('/cards', server.url).href);
    await asks(['signedIn', 'red']);
    await shows('screen', 'Waiting');
    await answer(0, true);
    await shows('screen', 'Cards');

    await page.getByText('Blue', {exact: true}).click();
    await page.getByText('Green', {exact: true}).click();
    await asks(['signedIn', 'red', 'blue', 'green']);
    await answer(3, 'green card');
    await shows('page', 'green card');
    await answer(2, 'blue card');
    await answer(1, 'red card');
    await shows('page', 'green card');

    await page.getByText('Refresh', {exact: true}).click();
    await asks(['signedIn', 'red', 'blue', 'green', 'green']);
    await answer(4, 'new green card');
    await shows('page', 'new green card');
    await shows('screen', 'Cards');
    expect(errors).toEqual([]);
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(root, {recursive: true, force: true});
  }
}, 30000);

// The worker answers with the text of the file beside it.
const viewer = {
  'app.json': '{"app":{"id":"test.viewer","name":"Viewer"},"packages":["local/viewer"]}',
  'app.contract': `use viewer-view from "local/viewer"
component App:
  view:
    viewer-view height=60
`,
  'modules/viewer/module.contract': 'module:\n  view viewer-view:\n    prop label: string = ""\n',
  'modules/viewer/web/index.mjs': `import { moduleURL } from "exact:modules";
export const roster = {"viewer-view": {view: class {
  constructor({element}) {
    const button = element.appendChild(document.createElement("button"));
    button.textContent = "Load";
    button.onclick = () => {
      const worker = new Worker(moduleURL("worker.mjs"), {type: "module"});
      worker.onmessage = ({data}) => { button.textContent = data; worker.terminate(); };
      worker.onerror = () => { button.textContent = "failed"; };
    };
  }
}}};
`,
  'modules/web/worker.mjs': `const reply = await fetch(new URL("./model.bin", import.meta.url));
postMessage(reply.ok ? await reply.text() : "missing");
`,
  'modules/web/model.bin': 'first model',
};

function writeApp(root, files) {
  const app = join(root, 'app');
  for (const [name, text] of Object.entries(files)) {
    mkdirSync(dirname(join(app, name)), {recursive: true});
    writeFileSync(join(app, name), text);
  }
  return app;
}

async function loads(page, text) {
  await page.getByRole('button', {name: 'Load'}).click();
  await page.getByRole('button', {name: text, exact: true}).waitFor();
}

for (const dev of [false, true]) test('a local view starts a worker of modules/web under a base path and from an older deployment, dev=' + dev, async () => {
  const root = mkdtempSync(join(tmpdir(), 'exact-module-url-'));
  const app = writeApp(root, viewer), site = join(root, 'site');
  let browser, server;
  try {
    // A deployment adds its files to those of the one before.
    const deploy = name => {
      const out = join(root, name);
      const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', app,
        ...dev ? ['--dev'] : [], '--out', out, '--json']);
      expect(built.exitCode, built.stdout.toString().slice(0, 1300)).toBe(0);
      cpSync(out, site, {recursive: true});
    };
    deploy('first');
    server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: async ({url}) => {
      const path = new URL(url).pathname;
      const file = Bun.file(join(site, path.replace(/^\/docs\/viewer\//, '') || 'index.html'));
      return path.startsWith('/docs/viewer/') && await file.exists() ? new Response(file) : new Response(null, {status: 404});
    }});
    browser = await suiteBrowser();
    const url = new URL('/docs/viewer/', server.url).href;
    const [older, newer] = [await browser.newPage(), await browser.newPage()];
    for (const page of [older, newer]) page.setDefaultTimeout(10000);
    await older.goto(url);
    await older.getByRole('button', {name: 'Load'}).waitFor();

    writeFileSync(join(app, 'modules/web/model.bin'), 'second model');
    deploy('second');
    await newer.goto(url);
    await loads(newer, 'second model');
    await loads(older, 'first model');
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(root, {recursive: true, force: true});
  }
}, 60000);

const pages = Array.from({length: 8}, (_, index) => `page${index}`);
const routedViewer = `use viewer-view from "local/viewer"
routes nav:
  home "/" Home
${pages.map((page, index) => `  ${page} "/${page}" Page${index}`).join('\n')}
  notfound Missing
component App:
  view:
    main navigationKey=\`\${top(nav).id}\`:
      outlet
component Home:
  state count = 0
  action add:
    count = count + 1
  view:
    column:
      button \`Pressed \${count}\` press=add
      viewer-view height=60
${pages.map((page, index) => `component Page${index}:\n  view:\n    text "${page}"`).join('\n')}
component Missing:
  view:
    text "Missing"
`;

for (const [kind, manifest, contract] of [
  ['regions', {}, routedViewer],
  ['head_policies', {host: {web: {head: [{meta: {name: 'author', content: 'Viewer'}}], csp: {'img-src': ['https://images.example']}}}},
    viewer['app.contract']],
  ['reader_policies', {web_live_markdown: true}, `use viewer-view from "local/viewer"
component App:
  state note = "*one*"
  action change:
    note = "*two*"
  view:
    column:
      text note markup="markdown"
      button "Change" press=change
      viewer-view height=60
`],
]) test('the recorded policy lets a local view start its worker: ' + kind, async () => {
  const root = mkdtempSync(join(tmpdir(), 'exact-module-policy-'));
  const app = writeApp(root, viewer), out = join(root, 'site');
  let browser, server;
  try {
    writeFileSync(join(app, 'app.json'), JSON.stringify({...JSON.parse(viewer['app.json']), ...manifest}));
    writeFileSync(join(app, 'app.contract'), contract);
    const provider = viewer['modules/viewer/web/index.mjs'];
    writeFileSync(join(app, 'modules/viewer/web/index.mjs'), provider + 'globalThis.moduleURL = moduleURL;\n');
    const build = to => {
      const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', app, '--out', to, '--json']);
      expect(built.exitCode, built.stdout.toString().slice(0, 1300)).toBe(0);
      writeFileSync(to + '.json', built.stdout);
      return JSON.parse(built.stdout).result;
    };
    expect(build(out)[kind]).toBeDefined();
    const serve = staticPublication(out);
    server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: async request => {
      const {pathname} = new URL(request.url), {found} = await serve(pathname);
      if (!found) return new Response(null, {status: 404});
      const headers = {'Content-Type': /\.m?js$/.test(pathname) ? 'text/javascript' : 'text/html; charset=utf-8'};
      if (found.policy) headers['Content-Security-Policy'] = found.policy;
      return new Response(found.body, {headers});
    }});
    browser = await suiteBrowser();
    const page = await browser.newPage();
    page.setDefaultTimeout(10000);
    const response = await page.goto(server.url.href);
    await loads(page, 'first model');
    expect(response.headers()['content-security-policy']).toContain("; worker-src 'self';");

    const results = await page.evaluate(names => names.map(name => {
      try { return globalThis.moduleURL(name); } catch (error) { return error.message; }
    }), ['data/50%.bin', '../../index.html', '..\\index.html', '/index.html', 'https://other.example/worker.mjs']);
    expect(results.shift()).toMatch(/\/exact-app-modules\/[0-9a-f]{12}\/data\/50%25\.bin$/);
    for (const refusal of results) expect(refusal).toContain('is outside modules/web');

    // Without the import, the policy keeps workers out.
    writeFileSync(join(app, 'modules/viewer/web/index.mjs'), 'export const roster = {"viewer-view": {view: class {}}};\n');
    build(out + '-plain');
    const {found} = await staticPublication(out + '-plain')('/');
    expect(found.policy).toContain("; worker-src 'none';");
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(root, {recursive: true, force: true});
  }
}, 60000);

test('the host requires the policy of a client shell whose only script is a file', async () => {
  const app = mkdtempSync(join(tmpdir(), 'exact-shell-policy-')), out = join(app, 'site');
  try {
    writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'dev.exact.shell', name: 'Shell'}, name: 'Shell',
      web_live_markdown: true, web_routes: {client_shell: true}}));
    // This much markup keeps a page without an editor from recording early presses inline.
    writeFileSync(join(app, 'app.contract'), `routes nav:
  home "/"

type Reply = { text: string }
source answer() -> Reply:
  url "https://feed.example/answer"

component App:
  state n = 0
  state asked = false
  resource reply = answer() when asked as shape Reply else empty()
  action ask:
    asked = true
  action add:
    n = n + 1
  view:
    column:
      button \`Add \${n}\` press=add
      button "Ask" press=ask
      text reply.text markup="markdown"
${Array.from({length: 600}, (_, line) => `      text "Line ${line}"`).join('\n')}
`);
    const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', app, '--out', out, '--json']);
    expect(built.exitCode, built.stdout.toString().slice(0, 1300)).toBe(0);
    writeFileSync(out + '.json', built.stdout);
    const record = JSON.parse(built.stdout);
    const policy = record.result.reader_policies['index.html'];
    expect(policy).toStartWith("script-src 'self' 'wasm-unsafe-eval';");
    expect((await staticPublication(out)('/')).found.policy).toBe(policy);
    delete record.result.reader_policies['index.html'];
    writeFileSync(out + '.json', JSON.stringify(record));
    expect(() => staticPublication(out)).toThrow('Missing recorded policy for index.html');
  } finally {
    rmSync(app, {recursive: true, force: true});
  }
}, 30000);

// Each observation waits for the test, so an answer or an error can come after its search is gone.
const search = {
  'app.json': '{"app":{"id":"test.search","name":"Search"},"packages":["local/deck"]}',
  'app.contract': `use DeckPage, observeDeck from "local/deck"
component App:
  state query = ""
  state open = true
  resource page = observeDeck(deck="birds", search=query) when open as shape DeckPage else empty()
  action find(value: string):
    query = value
  action close:
    open = false
  view:
    column:
      text \`\${page.count}: \${page.rows.join(",")}\${failed(page) ? " failed" : ""}\` testId="page"
      button "All" press=find("")
      button "Jays" press=find("jay")
      button "Close" press=close
`,
  'modules/deck/module.contract': `type DeckPage = { rows: string[], count: int }
module:
  stream observeDeck(deck: string, search: string): DeckPage latest-value
`,
  'modules/deck/web/index.mjs': `const observed = window.observed = [];
export function observeDeck({deck, search}, {signal}) {
  const waiting = [], one = {deck, search, stopped: false};
  signal.addEventListener("abort", () => { one.stopped = true; });
  one.answer = (rows, error) => {
    const {resolve, reject} = waiting.shift();
    error ? reject(Error(error)) : resolve({done: false, value: {rows, count: rows.length}});
  };
  observed.push(one);
  return {[Symbol.asyncIterator]() { return this; }, next: () => new Promise((resolve, reject) => waiting.push({resolve, reject}))};
}
`,
};

for (const dev of [false, true]) test('a search that returns to its first text ignores the first observation, dev=' + dev, async () => {
  const root = mkdtempSync(join(tmpdir(), 'exact-local-search-'));
  const out = join(root, 'site');
  let browser, server;
  try {
    const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build',
      writeApp(root, search), ...dev ? ['--dev'] : [], '--out', out, '--json']);
    expect(built.exitCode, built.stdout.toString().slice(0, 1300)).toBe(0);
    writeFileSync(out + '.json', built.stdout);
    server = serveSite(out);
    browser = await suiteBrowser();
    const page = await browser.newPage(), errors = [];
    page.setDefaultTimeout(5000);
    page.on('pageerror', error => errors.push(error.message));
    const press = name => page.getByRole('button', {name, exact: true}).click();
    const shows = text => page.getByTestId('page').and(page.getByText(text, {exact: true})).waitFor();
    // What each observation was asked, and whether the page still wants it.
    const observes = calls => page.waitForFunction(calls => JSON.stringify(window.observed?.map(
      ({deck, search, stopped}) => [deck, search, stopped])) === calls, JSON.stringify(calls));
    const answer = (index, rows, error) => page.evaluate(async ([index, rows, error]) => {
      window.observed[index].answer(rows, error);
      await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    }, [index, rows, error]);

    await page.goto(server.url.href);
    await observes([['birds', '', false]]);
    await press('Jays');
    await observes([['birds', '', true], ['birds', 'jay', false]]);
    await press('All');
    await observes([['birds', '', true], ['birds', 'jay', true], ['birds', '', false]]);
    await answer(0, ['old']);
    await shows('0: ');
    await answer(2, ['robin', 'jay']);
    await shows('2: robin,jay');
    await answer(1, [], 'late');
    await shows('2: robin,jay');
    await answer(2, ['robin', 'jay', 'wren']);
    await shows('3: robin,jay,wren');
    await press('Close');
    await observes([['birds', '', true], ['birds', 'jay', true], ['birds', '', true]]);
    expect(errors).toEqual([]);
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(root, {recursive: true, force: true});
  }
}, 30000);

test('a view command reaches the view of the visit that ran it', async () => {
  const root = mkdtempSync(join(tmpdir(), 'exact-view-command-'));
  const app = writeApp(root, viewer), out = join(root, 'site');
  let browser, server;
  try {
    writeFileSync(join(app, 'app.contract'), `use viewer-view from "local/viewer"
routes nav:
  home "/" Home:
    dial "/dial/:id" Dial
  notfound Missing
component App:
  action open(id: string):
    nav = push(nav, path("dial", id))
  action back:
    nav = back(nav)
  view:
    column:
      button "Open 1" press=open("1")
      button "Open 2" press=open("2")
      button "Back" press=back
      main navigationKey=\`\${top(nav).id}\`:
        outlet
component Home:
  view:
    text "Home"
component Dial(id: string):
  action turn:
    viewer-view.turn(target="dial")
  view:
    column:
      viewer-view id="dial" label=id height=60
      button \`Turn \${id}\` press=turn
component Missing:
  view:
    text "Missing"
`);
    writeFileSync(join(app, 'modules/viewer/module.contract'),
      'module:\n  view viewer-view:\n    prop label: string = ""\n    command turn() once\n');
    writeFileSync(join(app, 'modules/viewer/web/index.mjs'), `globalThis.turned = [];
export const roster = {"viewer-view": {view: class {
  constructor({element, props}) { element.textContent = "Dial " + (this.label = props.label); }
  command(name) { globalThis.turned.push(name + " " + this.label); }
}}};
`);
    const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', app, '--out', out, '--json']);
    expect(built.exitCode, built.stdout.toString().slice(0, 1300)).toBe(0);
    writeFileSync(out + '.json', built.stdout);
    const serve = staticPublication(out);
    server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: async request => {
      const {pathname} = new URL(request.url), {found} = await serve(pathname);
      return new Response(found.body, {headers: {'Content-Type': /\.m?js$/.test(pathname) ? 'text/javascript' : 'text/html; charset=utf-8'}});
    }});
    browser = await suiteBrowser();
    const page = await browser.newPage();
    page.setDefaultTimeout(10000);
    const press = name => page.getByRole('button', {name, exact: true}).click();
    const turned = count => page.waitForFunction(count => window.turned.length === count && window.turned, count)
      .then(value => value.jsonValue());
    await page.goto(server.url.href);
    await press('Open 1');
    await page.getByText('Dial 1', {exact: true}).waitFor();
    await press('Open 2');
    await page.getByText('Dial 2', {exact: true}).waitFor();
    // The first visit stays mounted below the second.
    expect(await page.getByText('Dial 1', {exact: true}).count()).toBe(1);
    await press('Turn 2');
    expect(await turned(1)).toEqual(['turn 2']);
    await press('Back');
    await press('Turn 1');
    expect(await turned(2)).toEqual(['turn 2', 'turn 1']);
  } finally {
    await browser?.close();
    server?.stop(true);
    rmSync(root, {recursive: true, force: true});
  }
}, 60000);
