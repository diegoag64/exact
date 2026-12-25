// A site that declares `host.web.offline` (LLP 1172.011 E13): what its worker stores and what a
// browser without a connection and without its own HTTP cache can open.
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync} from 'node:fs';
import {createServer} from 'node:http';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {chromium, chromiumSandboxArgs} from '../../tools/browser/launch.mjs';
import {serveStatic, staticPublication, webContentType} from '../serve/serve.mjs';
import {webPublisher} from './support/browser.mjs';
import {prose} from './support/published-pages.mjs';

const root = resolve(import.meta.dir, '../..'), WORKER = 'exact-offline.js';
const engines = ['chromium', 'firefox', ...(process.platform === 'darwin' ? ['webkit'] : [])];
const httpCaches = ['Default/Cache', 'Default/Code Cache', 'cache2', 'NetworkCache', 'MediaCache'];
let dir, playwright;

const pages = (title, redirect) => `routes nav:
  home "/" render=build
  map "/map" render=build
  entry "/entries/:id" render=request
${redirect ? '  redirect "/old" -> map\n' : ''}
component App:
  state count = 0
  state shown = false
  action next:
    count = count + 1
  action show:
    shown = true
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      text "${title}" testId="version"
      if top(nav).name == "home":
        h1 "Home"
        image "assets/mark.svg" alt="Mark" testId="mark"
        link "Map" href="/map"
        button "Next" press=next
        text \`\${count}\` testId="count"
${prose}
      if top(nav).name == "map":
        h1 "Map"
        button "Show" press=show
        if shown:
          demo-map city="sf" testId="map"
${prose}
      if top(nav).name == "entry":
        h1 \`Entry \${top(nav).params.id}\`
        button "Next" press=next
        text \`\${count}\` testId="count"
${prose}
`;
const view = `export const abi = 1;
export const roster = {'demo-map': {}};
export function create(tag, el, props) {
  el.textContent = 'Map of ' + JSON.parse(props).city;
  return el;
}
export function setProps() {}
export function destroy() {}
`;

function publish(name, {title = 'One', offline = true, flags = [], source = pages(title, name === 'requests')} = {}) {
  const app = join(dir, name + '-app'), out = join(dir, name);
  mkdirSync(join(app, 'modules/web'), {recursive: true});
  mkdirSync(join(app, 'assets'), {recursive: true});
  const host = offline === null ? {} : {host: {web: {offline}}};
  writeFileSync(join(app, 'app.json'), JSON.stringify({app: {id: 'dev.exact.field', name: 'Field'}, modules: ['demo-map'], ...host}));
  writeFileSync(join(app, 'app.contract'), source);
  writeFileSync(join(app, 'modules/web/index.js'), view);
  writeFileSync(join(app, 'assets/mark.svg'), '<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8"/></svg>');
  const built = Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER), '--static-web', 'build', app, '--out', out, '--json', ...flags], {cwd: root});
  expect(built.exitCode, built.stdout.toString() + built.stderr).toBe(0);
  writeFileSync(out + '.json', built.stdout);
  return out;
}
const written = site => readdirSync(site, {recursive: true, withFileTypes: true})
  .filter(entry => entry.isFile()).map(entry => join(entry.parentPath, entry.name).slice(site.length + 1)).sort();
const known = site => JSON.parse(/const files=(\{.*?\})[,;]/.exec(readFileSync(join(site, WORKER), 'utf8'))[1]);

/** A host that knows files and directories, adds a slash to a directory and reads no route table. */
function plain(dist, req, res) {
  const path = new URL(req.url, 'http://host').pathname, file = join(dist, path);
  const send = (status, file) => res.writeHead(status, {'content-type': webContentType(file)}).end(readFileSync(file));
  if (existsSync(file) && statSync(file).isFile()) return send(200, file);
  if (!existsSync(join(file, 'index.html'))) return send(404, join(dist, '404.html'));
  if (!path.endsWith('/')) return res.writeHead(301, {location: path + '/'}).end();
  return send(200, join(file, 'index.html'));
}

/** One origin whose publication can change, fail and go away. */
async function origin(host = null) {
  let publication, dist, port = 0, server;
  const site = {
    requests: [],
    broken: () => false,
    publish(next) { dist = next; publication = staticPublication(next); },
    get url() { return `http://127.0.0.1:${port}`; },
    async start() {
      server = createServer((req, res) => {
        site.requests.push(req.url);
        if (site.broken(req.url)) return res.writeHead(503).end();
        if (req.url === '/api') return res.writeHead(200, {'content-type': 'application/json'}).end(JSON.stringify({at: site.requests.length}));
        return host ? host(dist, req, res) : serveStatic(dist, req, res, null, null, publication);
      });
      await new Promise(done => server.listen(port, '127.0.0.1', done));
      ({port} = server.address());
    },
    async stop() {
      const closed = new Promise(done => server.close(done));
      server.closeAllConnections();
      await closed;
    },
  };
  await site.start();
  return site;
}

/** A browser that keeps what a site stored when it closes, and starts with an empty HTTP cache. */
async function browser(name, engine = 'chromium') {
  const profile = join(dir, name + '-profile');
  for (const cache of httpCaches) rmSync(join(profile, cache), {recursive: true, force: true});
  const context = await playwright[engine].launchPersistentContext(profile, engine === 'chromium'
    ? {executablePath: chromium().executable, chromiumSandbox: !chromiumSandboxArgs().length} : {});
  context.setDefaultTimeout(15000);
  return context;
}
async function open(context, url) {
  const page = await context.newPage(), errors = [];
  page.on('console', message => message.type() === 'error' && errors.push(message.text()));
  page.on('pageerror', error => errors.push(error.message));
  await page.goto(url);
  return Object.assign(page, {errors});
}
const heading = (page, name) => page.getByRole('heading', {name, exact: true}).waitFor();
const version = page => page.getByTestId('version').textContent();
/** Polls a condition of the browser that tells nobody when it changes. */
async function until(what, holds) {
  for (const end = Date.now() + 20000; !await holds();) {
    if (Date.now() > end) throw Error('Never: ' + what);
    await Bun.sleep(50);
  }
}
/** Waits for the state that the newest worker of the site reaches, `active` or `waiting`. */
const worker = (page, state) => until(`a worker is ${state}`, () => page.evaluate(async state => {
  const site = await navigator.serviceWorker.getRegistration();
  return !!site && !site.installing && (state === 'active' ? site.active?.state === 'activated' : !!site.waiting);
}, state));
/** Chromium writes a registration to the profile some time after it reports the state. The others do so when they
 * close. */
const registrations = name => {
  const database = join(dir, name + '-profile/Default/Service Worker/Database');
  if (!existsSync(database)) return 0;
  return readdirSync(database).filter(file => file.endsWith('.log'))
    .reduce((n, file) => n + readFileSync(join(database, file), 'latin1').split('REG:').length - 1, 0);
};
const saved = (name, engine, before = 1) => until('the profile holds the registration',
  () => engine !== 'chromium' || registrations(name) > before);

beforeAll(async () => {
  dir = mkdtempSync(join(tmpdir(), 'exact-opens-offline-'));
  playwright = await import('playwright-core');
});
afterAll(() => rmSync(dir, {recursive: true, force: true}));

for (const engine of engines) test(`${engine} after one visit a reopened browser opens every route without a connection`, async () => {
  const name = `${engine}-first`;
  const site = await origin();
  site.publish(publish(engine + '-first'));
  let context = await browser(name, engine);
  try {
    const page = await open(context, site.url + '/');
    await worker(page, 'active');
    expect(page.errors).toEqual([]);
    await saved(name, engine);
    await context.close();
    await site.stop();
    context = await browser(name, engine);

    const second = await open(context, site.url + '/map');
    await heading(second, 'Map');
    await second.getByRole('button', {name: 'Show'}).click();
    await second.getByText('Map of sf').waitFor();
    await second.reload();
    await heading(second, 'Map');
    for (const [path, name] of [['/', 'Home'], ['/entries/one?from=map', 'Entry one']]) {
      const other = await open(context, site.url + path);
      await heading(other, name);
      await other.getByRole('button', {name: 'Next'}).click();
      await other.getByTestId('count').filter({hasText: '1'}).waitFor();
      if (name === 'Home') expect(await other.getByRole('img').evaluate(image => image.naturalWidth)).toBe(8);
      await other.reload();
      await heading(other, name);
    }
    expect(second.errors).toEqual([]);

    // Going to another route in the open page needs that route's own script.
    const home = await open(context, site.url + '/');
    await home.evaluate(() => { globalThis.sameDocument = true; });
    await home.getByRole('link', {name: 'Map'}).click();
    await heading(home, 'Map');
    await home.getByRole('button', {name: 'Show'}).click();
    await home.getByText('Map of sf').waitFor();
    expect(await home.evaluate(() => globalThis.sameDocument)).toBe(true);
    expect(home.errors).toEqual([]);
  } finally {
    await context.close();
  }
}, 120000);

test('the worker knows every file of the publication, with its digest', async () => {
  for (const [name, options] of [['whole', {}], ['whole-dev', {flags: ['--dev']}]]) {
    const site = publish(name, options), files = known(site);
    // The worker carries the route table itself.
    expect(Object.keys(files).sort()).toEqual(written(site).filter(file => ![WORKER, 'routes.json'].includes(file)));
    for (const [file, digest] of Object.entries(files)) {
      expect(new Bun.CryptoHasher('sha256').update(readFileSync(join(site, file))).digest('hex'), file).toBe(digest);
    }
    if (name === 'whole') expect(Object.keys(files).filter(file => file.startsWith('regions/')).length).toBeGreaterThan(1);
  }
}, 120000);

test('a site without the declaration has not one byte of it', () => {
  const plain = publish('plain', {offline: null}), refused = publish('refused', {offline: false});
  expect(written(plain)).toEqual(written(refused));
  for (const file of written(plain)) {
    const text = readFileSync(join(plain, file), 'latin1');
    expect(text === readFileSync(join(refused, file), 'latin1'), file).toBe(true);
    expect(/serviceWorker|exact-offline/.test(text), file).toBe(false);
  }
}, 120000);

test('a failed download is retried, then said, and the next visit fetches only what is missing', async () => {
  const site = await origin(), failing = '/assets/mark.', fails = 2;
  site.publish(publish('failing'));
  let left = fails;
  // The page itself asks for the picture once.
  site.broken = url => url.startsWith(failing) && left-- > 0;
  const retried = await browser('retried');
  try {
    const page = await open(retried, site.url + '/map');
    await worker(page, 'active');
    expect(left).toBeLessThan(0);
    expect(page.errors.filter(text => /offline/.test(text))).toEqual([]);
  } finally {
    await retried.close();
  }

  site.broken = url => url.startsWith(failing);
  const context = await browser('failing'), said = [];
  context.on('serviceworker', worker => worker.on('console', message => said.push(message.text())));
  try {
    const page = await open(context, site.url + '/map');
    await page.waitForEvent('console', {predicate: message => /not stored for use offline/.test(message.text())});
    expect(said.filter(text => text.includes(failing))).toHaveLength(1);
    await page.getByRole('button', {name: 'Show'}).click();
    await page.getByText('Map of sf').waitFor();
    expect(await page.evaluate(async () => !!(await navigator.serviceWorker.getRegistration())?.active)).toBe(false);

    site.broken = () => false;
    site.requests.length = 0;
    const again = await open(context, site.url + '/map');
    await worker(again, 'active');
    const files = known(join(dir, 'failing'));
    const asked = site.requests.filter(url => Object.keys(files).some(file => url === '/' + file));
    expect(asked.filter(url => url.startsWith(failing)).length).toBe(1);
    expect(asked.filter(url => url === '/404.html')).toEqual([]);

    // An update that fails keeps what it stored, also while the version before it runs.
    site.publish(publish('failing-two', {title: 'Two'}));
    site.broken = url => url.startsWith('/map');
    const third = await open(context, site.url + '/');
    await third.waitForEvent('console', {predicate: message => /not stored for use offline/.test(message.text())});
    site.broken = () => false;
    site.requests.length = 0;
    await worker(await open(context, site.url + '/'), 'waiting');
    expect(site.requests).toContain('/map');
    expect(site.requests.filter(url => url !== '/map' && url !== '/' + WORKER)).toEqual([]);
  } finally {
    await context.close();
    await site.stop();
  }
}, 120000);

for (const engine of engines) test(`${engine} a new version waits until no page uses the one before, and brings only what changed`, async () => {
  const name = `${engine}-update`;
  const site = await origin(), one = publish(engine + '-update-one'), two = publish(engine + '-update-two', {title: 'Two'});
  site.publish(one);
  let context = await browser(name, engine);
  try {
    const first = await open(context, site.url + '/');
    await worker(first, 'active');
    await first.getByRole('button', {name: 'Next'}).click();

    await saved(name, engine);

    const held = registrations(name);
    site.publish(two);
    site.requests.length = 0;
    const second = await open(context, site.url + '/map');
    await worker(second, 'waiting');
    const asked = new Set(site.requests), before = known(one), after = known(two);
    const same = Object.keys(after).filter(file => after[file] === before[file]);
    expect(same.length).toBeGreaterThan(3);
    expect(same.filter(file => asked.has('/' + file))).toEqual([]);

    // Both pages, their reloads and their later scripts stay with the first version.
    expect(await first.getByTestId('count').textContent()).toBe('1');
    await second.reload();
    expect(await version(second)).toBe('One');
    await second.getByRole('button', {name: 'Show'}).click();
    await second.getByText('Map of sf').waitFor();
    expect(second.errors).toEqual([]);

    await saved(name, engine, held);
    await context.close();
    await site.stop();
    context = await browser(name, engine);
    for (const path of ['/map', '/', '/entries/one']) {
      const page = await open(context, site.url + path);
      expect(await version(page), path).toBe('Two');
    }
    // The first visit with a connection deletes the files of the first version.
    await site.start();
    const page = await open(context, site.url + '/map');
    await until('only the new version is stored', () => page.evaluate(async count =>
      (await (await caches.open('exact-offline')).keys()).length === count, Object.keys(after).length));
    await page.reload();
    expect(await version(page)).toBe('Two');
  } finally {
    await context.close();
    await site.stop();
  }
}, 120000);

for (const engine of engines) test(`${engine} a site that drops the declaration takes over and leaves nothing stored`, async () => {
  const name = `${engine}-dropped`;
  const site = await origin();
  site.publish(publish(engine + '-declared'));
  const context = await browser(name, engine);
  try {
    const page = await open(context, site.url + '/');
    await worker(page, 'active');
    site.publish(publish(engine + '-dropped', {title: 'Two', offline: null}));
    const last = await open(context, site.url + '/map');
    expect(await version(last)).toBe('One');
    await until('the worker noticed', () => last.evaluate(async () =>
      (await (await caches.open('exact-offline')).keys()).some(({url}) => url.endsWith('/exact-offline.js'))));
    await last.reload();
    expect(await version(last)).toBe('Two');
    await heading(last, 'Map');
    expect(await last.evaluate(async () => [(await navigator.serviceWorker.getRegistrations()).length, await caches.keys()])).toEqual([0, []]);
    expect(await version(await open(context, site.url + '/'))).toBe('Two');
  } finally {
    await context.close();
    await site.stop();
  }
}, 120000);

test('the worker leaves the app\'s own requests alone', async () => {
  const site = await origin(), api = await origin();
  site.publish(publish('requests'));
  const context = await browser('requests');
  try {
    await worker(await open(context, site.url + '/'), 'active');
    const page = await open(context, site.url + '/map');
    const ask = url => page.evaluate(async url => (await fetch(url)).json(), url);
    const [one, two] = [await ask('/api'), await ask('/api')];
    expect(two.at).toBeGreaterThan(one.at);
    api.requests.length = 0;
    await page.evaluate(url => fetch(url, {mode: 'no-cors'}), api.url + '/api');
    expect(api.requests).toEqual(['/api']);
    const stored = await page.evaluate(async () => (await (await caches.open('exact-offline')).keys()).map(({url}) => new URL(url).pathname));
    expect(stored).not.toContain('/api');

    // A part of a file and a request for a fresh answer ask the server while there is one.
    const file = '/' + Object.keys(known(join(dir, 'requests'))).find(name => name.endsWith('.svg'));
    const whole = readFileSync(join(dir, 'requests', file), 'utf8');
    const given = options => page.evaluate(async ([url, options]) => (await fetch(url, options)).text(), [file, options]);
    for (const options of [{headers: {range: 'bytes=0-3'}, cache: 'reload'}, {cache: 'no-store'}]) {
      site.requests.length = 0;
      await given(options);
      expect(site.requests).toContain(file);
      await site.stop();
      const text = await given(options);
      expect(text.length).toBeGreaterThan(0);
      expect(whole.startsWith(text)).toBe(true);
      await site.start();
    }
    await page.goto(site.url + '/old');
    await heading(page, 'Map');
    expect(new URL(page.url()).pathname).toBe('/map');
  } finally {
    await context.close();
    await Promise.all([site.stop(), api.stop()]);
  }
}, 120000);

test('a site on a plain file host opens its documents, with a slash or without', async () => {
  const site = await origin(plain), name = 'plain-host';
  const literal = `routes nav:
  home "/" render=build
  about "/about" render=build
component App:
  view:
    column:
      if top(nav).name == "home":
        h1 "Home"
      if top(nav).name == "about":
        h1 "About"
`;
  // One site has no route table. The other needs the shell of its pattern, which this host only has as a file.
  for (const [source, paths] of [[literal, {'/': 'Home', '/about': 'About', '/about/': 'About', '/about?from=home': 'About'}],
    [undefined, {'/': 'Home', '/entries/one': 'Entry one'}]]) {
    site.publish(publish(name, {source}));
    const context = await browser(name + Object.keys(paths).length);
    try {
      await worker(await open(context, site.url + '/'), 'active');
      await site.stop();
      for (const [path, title] of Object.entries(paths)) await heading(await open(context, site.url + path), title);
    } finally {
      await context.close();
    }
    await site.start();
  }
  await site.stop();
}, 120000);
