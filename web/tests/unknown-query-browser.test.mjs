import {afterAll, beforeAll, describe, test, expect} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {inBrowser, publishLiteral} from './route-loading/literal-browser.mjs';
import {webPublisher} from './support/browser.mjs';
import {prose} from './support/published-pages.mjs';

// A linker, two ads and a mail add these. One has an escape that does not decode, one no value, and
// two only look like a name of the router.
const outside = ['_gl=1*abc', 'fbclid=x&utm_source=%ZZ&_ga&_contextual=1&utm_medium=_context&_outlet=1'];
const app = (route, reads, page = prose, home = 'home "/"') => `routes nav:
  ${home}
  ${route}
  notfound render=build
component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      h1 \`Page \${top(nav).name}\`
      text \`Reads \${${reads}}\` testId="reads"
      link "Home" href="/"
${['home', 'a'].map(name => `      if top(nav).name == "${name}":\n${page}\n`).join('')}`;
const small = '        text "Small"';
const declared = 'a "/a" ?q: string = ""';
// A page whose script is this large starts it with the first link or press.
const large = app(declared, 'top(nav).name', Array.from({length: 40}, (_, i) =>
  `        button \`Add ${i} to \${n}\` press=add`).join('\n'))
  .replace('  view:', '  state n = 0\n  action add():\n    n = n + 1\n  view:');
const query = 'searchParam(top(nav), "q")';
const tabs = 'tab home "/"\n  tab away "/away"';

const pages = [
  ['a split page', {source: app('a "/a"', 'top(nav).url'), split: true, reads: '/a'}],
  // The router of these pages arrives with the first link.
  ['a page before its router', {source: app('a "/a"', 'top(nav).name'), split: true, deferred: true, reads: 'a'}],
  ...['_context=%2Faway', '%5Fcontext=%2Faway', '_context=/away'].map(kept => [`a page over a tab, ${kept}`, {
    source: app('a "/a"', 'top(nav).name', prose, tabs), split: true, deferred: true, kept, reads: 'a'}]),
  ['a sleeping page', {source: large, split: true, sleeps: true, kept: 'q=hi', reads: 'a'}],
  ['a sleeping page before its router', {source: large.replace(declared, 'a "/a"'), split: true, deferred: true,
    reads: 'a'}],
  ['a declared parameter', {source: app(declared, query), split: true, kept: 'q=hi', reads: 'hi'}],
  ['a declared parameter without a split', {source: app(declared, query, small), kept: 'q=hi', reads: 'hi'}],
  ['a page without a split', {source: app('a "/a"', 'top(nav).url', small), reads: '/a'}],
  // Its release document has no router, so the browser owns the address.
  ['a prerendered page', {source: app('a "/:slug" render=build pages=["a", "b"]', 'top(nav).name'), split: true,
    static: true, reads: 'a', document: path => path.startsWith('/a') ? 'a/index.html' : undefined}],
];

describe('An address with parameters that the app does not declare opens its page', () => {
  let dir;
  const sites = [];
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'exact-unknown-query-'));
    const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
    for (const [i, [title, page]] of pages.entries()) for (const dev of [false, true]) {
      const site = publishLiteral(dir, `site-${i}-${dev}`, page.source, cli, dev);
      expect(site.ok, JSON.stringify(site.findings)).toBe(true);
      expect(!!site.regions, title).toBe(!dev && !!page.split);
      if (page.deferred && !dev) {
        const {document} = site.routes.find(row => row.pattern === '/a');
        expect(readFileSync(join(site.out, document), 'utf8'), title).not.toContain('routeURL');
      }
      const search = [outside[0], page.kept, outside[1]].filter(Boolean).join('&');
      const at = query => `/a${query ? '?' + query : ''}#part`;
      // The router writes one spelling. Before it starts, a page shows the link's.
      const address = at(!dev && page.static ? search : page.kept?.replace('%5F', '_').replace('=/', '=%2F'));
      const opened = dev ? address : page.sleeps ? at(search) : page.deferred ? at(page.kept) : address;
      sites.push({title: `${title}, ${dev ? 'development' : 'release'}`, site, ...page,
        opens: at(search), opened, address});
    }
  }, 120000);
  afterAll(() => { if (dir) rmSync(dir, {recursive: true, force: true}); });

  for (const engine of ['chromium', 'firefox', 'webkit']) test(engine, async () => {
    const browser = await suiteBrowser(engine);
    try {
      const results = await Promise.allSettled(sites.map(({title, site, opens, opened, address, reads, document}) =>
        inBrowser(browser, site, 'precommit', async ({page, open, errors}) => {
          page.setDefaultTimeout(10000);
          const shows = (name, value) => page.waitForFunction(([name, value]) =>
            document.querySelector('h1')?.textContent === `Page ${name}` &&
            document.querySelector('[data-testid=reads]').textContent === `Reads ${value}`, [name, value])
            .catch(async () => { throw Error(`${title}: Page ${name} with ${value}, not ${await page.locator('body').innerText()}`); });
          const showsA = async (address) => {
            await shows('a', reads);
            await page.waitForFunction(want => location.pathname + location.search + location.hash === want, address)
              .catch(async () => { throw Error(`${title}: ${page.url()}, not ${address}`); });
          };
          const visits = () => page.evaluate(() =>
            (self.navigation ? navigation.currentEntry.getState() : history.state)?.router?.stack);
          for (const reload of [false, true]) {
            await open(opens);
            await showsA(opened);
            if (reload) { await page.reload(); await showsA(opened); }
            await page.getByRole('link', {name: 'Home'}).click();
            await page.getByRole('heading', {name: 'Page home'}).waitFor();
            if (reload) { await page.reload(); await page.getByRole('heading', {name: 'Page home'}).waitFor(); }
            await page.goBack();
            await showsA(address);
            const before = await visits();
            await page.reload();
            await showsA(address);
            expect(await visits(), `${title}, visits after a reload`).toEqual(before);
          }
          expect(errors, title).toEqual([]);
        }, {document})));
      expect(results.filter(row => row.reason).map(row => row.reason.message)).toEqual([]);
    } finally {
      await browser.close();
    }
  }, 60000);
});

describe('An address with an invalid reserved value opens no page', () => {
  const values = ['_context=/a', '_context=/nowhere', '_context', '_outlet.side=/', '_gl=1&_outlet.9=/'];
  // Each release page gets its router with the first link, and the second starts its script then too.
  const kinds = [
    ['a tab', app('a "/a"', 'top(nav).name', prose, tabs)],
    ['a sleeping page', large.replace(declared, 'a "/a"')],
  ];
  let dir;
  const sites = [];
  beforeAll(() => {
    dir = mkdtempSync(join(tmpdir(), 'exact-reserved-query-'));
    const cli = webPublisher(process.env.EXACT_WEB_PUBLISHER);
    for (const [i, [title, source]] of kinds.entries()) for (const dev of [false, true]) {
      const site = publishLiteral(dir, `site-${i}-${dev}`, source, cli, dev);
      expect(site.ok, JSON.stringify(site.findings)).toBe(true);
      sites.push({title: `${title}, ${dev ? 'development' : 'release'}`, site, dev});
    }
  }, 120000);
  afterAll(() => { if (dir) rmSync(dir, {recursive: true, force: true}); });

  const refusal = (page, title) => page.waitForFunction(() => {
    try { return !!JSON.parse(document.body.innerText).reason; } catch { return false; }
  }).catch(async () => { throw Error(`${title}: ${await page.locator('body').innerText()}`); });

  for (const engine of ['chromium', 'firefox', 'webkit']) test(engine, async () => {
    const browser = await suiteBrowser(engine);
    try {
      const results = await Promise.allSettled(sites.flatMap(({title, site}) => values.map(value =>
        inBrowser(browser, site, 'precommit', async ({page, open}) => {
          page.setDefaultTimeout(10000);
          // A release page drops the other parameters before its router reads the address.
          const kept = `${value.split('&').at(-1)}#part`;
          const refused = () => refusal(page, `${title} ${value}`);
          await open(`/a?${value}#part`);
          await refused();
          await page.reload();
          await refused();
          // Back from the home page reads the address again.
          await page.evaluate(() => { location.href = '/'; });
          await page.getByRole('heading', {name: 'Page home'}).waitFor();
          await page.goBack();
          await refused();
          expect(page.url().slice(-kept.length), title).toBe(kept);
        }))));
      // A link can leave the page before its router arrives. Back refuses the address then.
      results.push(...await Promise.allSettled(sites.filter(row => !row.dev).map(({title, site}) => {
        const {promise: followed, resolve: arrive} = Promise.withResolvers();
        const transfer = path => followed.then(() => new Response(Bun.file(join(site.out, path)),
          {headers: {'content-type': 'text/javascript'}}));
        return inBrowser(browser, site, 'precommit', async ({page, open}) => {
          page.setDefaultTimeout(10000);
          await open('/a?_context=/a#part', {waitDoor: false});
          await page.evaluate(() => { document.querySelector('a[href="/"]').click(); });
          arrive();
          await page.getByRole('heading', {name: 'Page home'}).waitFor();
          await page.goBack();
          await refusal(page, `${title}, a link before the router`);
        }, {transfer});
      })));
      expect(results.filter(row => row.reason).map(row => row.reason.message)).toEqual([]);
    } finally {
      await browser.close();
    }
  }, 60000);
});
