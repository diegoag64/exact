import {expect, test} from 'bun:test';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {prose, publishedPages} from './support/published-pages.mjs';

const {publish, published} = publishedPages();

// Each page is built once for its path, and its address chooses another arm of an `if`.
const arms = declared => `routes nav:
  home "/"
  notfound render=build
component App:
${declared}
  derive section = searchParam(top(nav), "page")
  action next:
    nav = go(nav, "/?page=second")
  view:
    column testId="page":
      if section == "third":
        text "Third"
      elif section == "second":
        row:
          text "Second"
          button "Two" press=next
        text "Sample"
        button "Second action" press=next
      else:
        column:
          row:
            text word
          text "More"
        row:
          button "One" press=next
        text "Footer"
`;
const second = 'Second Two Sample Second action';
const first = 'First More One Footer';
for (const [what, slug, source] of [
  ['the time', 'address-time', arms('  resource time = exactTime()\n  derive word = time.utcOffset < 9999 ? "First" : ""')],
  ['the window', 'address-window', `type Window = {width: number}\n` + arms('  resource window = exactViewport() as shape Window\n  derive word = window.width >= 0 ? "First" : ""')],
]) published(`a page with ${what} opens, reloads and returns as its address says`, slug, source, '/', async page => {
  const shows = text => page.waitForFunction(text => {
    const words = [], walk = document.createTreeWalker(document.querySelector('[data-testid=page]'), NodeFilter.SHOW_TEXT);
    while (walk.nextNode()) words.push(walk.currentNode.data);
    return words.join(' ') === text;
  }, text, {timeout: 5000}).catch(async () => {
    expect(await page.getByTestId('page').innerText()).toBe(text);
  });
  await shows(first);
  await page.goto(new URL('/?page=second', page.url()).href);
  await shows(second);
  await page.reload();
  await shows(second);
  await page.goto(new URL('/?page=third', page.url()).href);
  await shows('Third');
  await page.goBack();
  await shows(second);
  await page.goBack();
  await shows(first);
  await page.goForward();
  await shows(second);
  await page.getByRole('button', {name: 'Second action'}).click();
  expect(new URL(page.url()).search).toBe('?page=second');
});

published('a reloaded page shows the arm that its earlier visits choose', 'address-depth', `routes nav:
  home "/" render=build
  item "/item" render=build
component App:
  resource time = exactTime()
  derive word = time.utcOffset < 9999 ? "Item" : ""
  action open:
    nav = push(nav, "/item?from=home")
  view:
    column testId="page":
      if top(nav).name == "home":
        button "Open" press=open
      elif depth(nav) > 1 && searchParam(top(nav), "from") == "home":
        text "Under home"
        button "More" press=open
      else:
        button "Open" press=open
        text word
`, '/', async page => {
  await page.getByRole('button', {name: 'Open'}).click();
  await page.waitForURL('**/item?from=home');
  await page.getByText('Under home', {exact: true}).waitFor();
  await page.reload();
  await page.getByText('Under home', {exact: true}).waitFor();
  expect(await page.getByTestId('page').innerText()).toBe('Under home\nMore');
});

published("a component's own action opens a route", 'address-relay', `routes nav:
  home "/"
  second "/second"
component App:
  action show:
    nav = go(nav, "/second")
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        link "Second" href="/second"
        Opener(go=show)
${prose}
      if top(nav).name == "second":
        h1 "Second"
        Opener(go=show)
${prose}
component Opener(go: action()):
  action open:
    go()
  view:
    button "Open" press=open
`, '/', async page => {
  await page.getByRole('button', {name: 'Open'}).click();
  await page.getByRole('heading', {name: 'Second'}).waitFor();
  expect(new URL(page.url()).pathname).toBe('/second');
});

// An app without state gets a smaller script than one with state, and both must treat an address alike.
const embeds = [['without state', '', '', ''],
  ['with state', '-state', '  state count = 0\n  action add:\n    count = count + 1\n', '      button "Add" press=add\n']];
const embedded = (engine, check) => async () => {
  const browser = await suiteBrowser(engine);
  const page = await browser.newPage();
  let site;
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, fetch: request =>
    new URL(request.url).pathname === '/index.js' ? new Response(Bun.file(join(site, 'index.js')))
      : new Response('<!doctype html><div id="host"></div>', {headers: {'content-type': 'text/html'}})});
  const mount = initialUrl => page.evaluate(async initialUrl => {
    const {mount} = await import('/index.js'), host = document.querySelector('#host');
    globalThis.view = mount(host, {initialUrl});
    return view.url;
  }, initialUrl);
  const shows = text => page.waitForFunction(text => {
    const seen = document.querySelector('#host').shadowRoot;
    return (seen.querySelector('[data-testid=at]') ?? seen.querySelector('div')).textContent.includes(text);
  }, text, {timeout: 5000}).catch(async () => {
    expect(await page.locator('#host').innerText()).toBe(text);
  });
  try {
    await check({page, mount, shows,
      open: async (name, source, history, around) => {
        ({site} = publish(name, source, '--embed', '--history', history));
        await page.goto(new URL(around, server.url).href);
      },
      navigate: url => page.evaluate(url => view.navigate(url), url),
      end: () => page.evaluate(() => view.destroy()),
      address: () => page.evaluate(() => location.pathname + location.search + location.hash)});
  } finally {
    await page.close();
    server.stop(true);
  }
};
for (const engine of ['chromium', 'firefox']) for (const [kind, suffix, state, button] of embeds) {
  test(`${engine}: an embedded app ${kind} opens and follows its own address`, embedded(engine, async ({page, open, mount, shows, navigate, end, address}) => {
    const source = `routes nav:
  ${state ? 'tab ' : ''}home "/":
    wide "/wide"
      ?q: string = ""
    item "/item/:id"
component App:
${state}  view:
    column:
      text [top(nav).name, top(nav).url, searchParam(top(nav), "q"), top(nav).name == "item" ? top(nav).params.id : "", fragment(top(nav)), depth(nav) > 1 ? "deep" : "flat"].join("|") testId="at"
${button}`;
    const home = 'home|/||||flat', wide = 'wide|/wide?q=2|2||own|deep';
    for (const [history, around, initialUrl, first, next] of [
      ['memory', '/around?q=1#part', undefined, home, '/around?q=1#part'],
      ['memory', '/', '/wide?q=2#own', wide, '/'],
      ['memory', '/around', '/item/8', 'item|/item/8||8||deep', '/around'],
      ['hash', '/around?q=1#part', '/wide?q=2#own', wide, '/around?q=1#/item/9'],
      ['hash', '/around#/wide?q=2#own', '/', wide, '/around#/item/9'],
      ['document', '/wide?q=2#own', '/', wide, '/item/9'],
    ]) {
      await open(`embed-address${suffix}`, source, history, around);
      expect(await mount(initialUrl)).toBe(first.split('|')[1]);
      await shows(first);
      expect(await address()).toBe(around);
      await navigate('/item/9');
      await shows('item|/item/9||9||deep');
      expect(await address()).toBe(next);
      const entries = await page.evaluate(() => history.length);
      await navigate('/item/9');
      expect(await page.evaluate(() => history.length)).toBe(entries);
      if (history === 'hash') {
        const type = hash => page.evaluate(hash => new Promise(done => {
          addEventListener('hashchange', () => done(), {once: true});
          location.hash = hash;
        }), hash);
        await type('#/missing');
        await shows('item|/item/9||9||deep');
        await type('#/wide?q=2#own');
        await shows(wide);
      }
      // The router of an app with state decides itself which visits add to the history.
      if (history === 'document' && !state) {
        await page.goBack();
        await shows(first);
        expect(await address()).toBe(around);
      }
      // A view that has ended leaves the address to the page.
      const left = await address();
      await end();
      await navigate('/item/7');
      expect(await address()).toBe(left);
    }
  }), 120000);

  test(`${engine}: an embedded app ${kind} that reads only the name of its route opens every route`, embedded(engine, async ({open, mount, shows, navigate, end, address}) => {
    const source = `routes nav:
  home "/"
  wide "/wide"
component App:
${state}  view:
    column:
      text top(nav).name testId="at"
${button}`;
    for (const history of ['memory', 'hash', 'document']) {
      await open(`embed-names${suffix}`, source, history, '/wide');
      expect(await mount('/wide')).toBe('/wide');
      await shows('wide');
      await navigate('/');
      await shows('home');
      expect(await address()).toBe({memory: '/wide', hash: '/wide#/', document: '/'}[history]);
    }
    // The hash belongs to one view at a time, also when that view has refused its address.
    await open(`embed-names${suffix}`, source, 'hash', '/');
    expect(await mount('/missing')).toBe('/missing');
    await shows('UnknownRoute');
    await expect(mount('/wide')).rejects.toThrow('Only one active');
    await end();
    expect(await mount('/wide')).toBe('/wide');
    await shows('wide');
  }), 120000);
}

test('an embedded app keeps what the page stored with its history entry', embedded('chromium', async ({page, open, mount}) => {
  await open('embed-address-entry', `routes nav:
  home "/"
  wide "/wide"
component App:
  view:
    text top(nav).url testId="at"
`, 'document', '/wide?from=mail');
  await page.evaluate(() => history.replaceState({kept: 1}, ''));
  expect(await mount('/')).toBe('/wide');
  expect(await page.evaluate(() => [location.search, history.state])).toEqual(['', {kept: 1}]);
}), 120000);

// An element that is drawn again loses what a person scrolled or selected before the script ran.
published('a page opened as it was built keeps every element', 'address-kept', `routes nav:
  home "/"
  other "/other" render=request
  notfound render=build
component App:
  state total = 0
  action count:
    total = total + 1
  action follow(url: string):
    nav = go(nav, url)
  task timer when true:
    after(300, count)
  view:
    column testId="page" navigationKey=\`\${top(nav).id}\` navigate=follow:
      if top(nav).name == "home":
        link "Other" href="/other"
        Card()
        text fragment(top(nav))
${prose}
      if top(nav).name == "other":
        Card()
        text \`Count \${total} \${searchParam(top(nav), "q")}\`
${prose}
component Card:
  view:
    column height=40 overflow-y="auto":
      text "Card" height=80
`, '/', async page => {
  await page.addInitScript(() => {
    const parsed = new MutationObserver(records => {
      const nodes = records.flatMap(({addedNodes}) => [...addedNodes]);
      for (const node of nodes) node.built = true;
      // The parser has reached the script after the view, which has not run yet.
      if (nodes.some(node => node.localName === 'script' && node.previousElementSibling?.matches('[data-testid=page]'))) parsed.disconnect();
    });
    parsed.observe(document, {childList: true, subtree: true});
  });
  await page.reload();
  await page.getByText('Card', {exact: true}).waitFor();
  expect(await page.getByTestId('page').evaluate(view =>
    [...view.querySelectorAll('*')].filter(node => !node.built).map(node => node.textContent))).toEqual([]);
});
