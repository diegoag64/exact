import {afterAll, beforeAll, expect, test} from 'bun:test';
import {createHash} from 'node:crypto';
import {mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join, resolve} from 'node:path';
import {gzipSync} from 'node:zlib';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {tool} from '../../tools/browser/paths.mjs';

const root = resolve(import.meta.dir, '../..');
const engines = ['chromium', 'firefox', ...(process.platform === 'darwin' ? ['webkit'] : [])];
// What a new connection sends before it waits for the browser.
const flight = 14600;

const buttons = `component App:
  state added = 0
  state total = 0
  state done = false
  state here = true
  state draft = ""
  state saved = "none"
  state at = "none"
  action add:
    added = added + 1
  action once:
    done = true
    total = total + 10
  action leave:
    here = false
    total = total + 100
  action calm:
    total = total + 1000
  action edit(value: string):
    draft = value
  action save:
    saved = "saved " + draft
  action place(e: MouseEvent):
    at = e.offsetX.toString()
  action ask:
    showModal("question")
  view:
    column:
      dialog id="question" aria-label="Question":
        text "Sure?"
      button "Ask" press=ask testId="ask"
      button "Show" press=add testId="show" commandfor="question" command="show-modal"
      button press=add testId="add" commandfor="tip" command="toggle-popover":
        text \`Added \${added}\`
      button press=add aria-label="Outer" testId="outer":
        text "Outer"
        row role=(done ? "link" : "button") press=leave aria-label="Inner" testId="inner" width=40 height=20
      button "Tip" commandfor="tip" command="toggle-popover" testId="command"
      button "Once" press=once disabled=done testId="once"
      row inert=done:
        button "Calm" press=calm testId="calm"
      input value=draft input=edit testId="draft" aria-label="Draft"
      button "Save" press=save testId="save"
      text \`\${added} \${total} \${saved}\` testId="state"
      button press=place padding-left=40:
        text "Place" testId="place"
      text at testId="at"
      column id="tip" popover="manual" testId="tip":
        text "Tip"
      if here:
        button "Leave" press=leave testId="leave"
`;
// A page whose script addresses its nodes by their site, not by a key.
const sites = `component App:
  state draft = "kept"
  state total = 0
  action edit(value: string):
    draft = value
  action clear:
    draft = ""
  action add:
    total = total + 1
  view:
    column:
      input value=draft input=edit aria-label="Draft"
      button "Clear" press=clear testId="clear"
      button "Add" press=add testId="add"
      text draft testId="draft"
      text total testId="total"
`;
// The page is published without a query. With `other`, One and Two stand one place lower.
const asked = `routes nav:
  tab home "/"
  notfound render=build

component App:
  state draft = ""
  state total = 0
  derive other = searchParam(top(nav), "other") == "yes"
  action edit(value: string):
    draft = value
  action clear:
    draft = ""
  action one:
    total = total + 1
  action two:
    total = total + 10
  view:
    column:
      if other:
        button "First" press=one
      button "One" press=one testId="one"
      button "Two" press=two testId="two"
      if !other:
        button "Last" press=one
      input value=draft input=edit aria-label="Draft"
      button "Clear" press=clear
      text total testId="count"
`;
// Each choice adds a line to the log. With `lock` ticked, nothing below it can act.
const choices = `component App:
  state log = ""
  state kind = "a"
  state ready = false
  state size = 3
  state day = "2026-01-02"
  state draft = ""
  state locked = false
  state under = "a"
  state seen = "none"
  state n = 0
  action pick(value: string):
    kind = value
    log = log + "kind " + value + ","
  action tick(value: bool):
    ready = value
    log = log + "ready,"
  action grow(value: number):
    size = value
    log = log + \`size \${value},\`
  action plan(value: string):
    day = value
    log = log + "day " + value + ","
  action edit(value: string):
    draft = value
    log = log + "draft " + value + ","
  action lock(value: bool):
    locked = value
  action hide(value: string):
    under = value
    log = log + "under " + value + ","
  action apply:
    seen = kind
  action add:
    n = n + 1
  view:
    column:
      select value=kind change=pick aria-label="Kind" testId="kind":
        option "Option A" value="a"
        option "Option B" value="b"
        option "Option C" value="c"
      input type="checkbox" checked=ready change=tick aria-label="Ready" testId="ready"
      input type="range" value=size min=0 max=9 step=1 change=grow aria-label="Size" testId="size"
      input type="date" value=day change=plan aria-label="Day" testId="day"
      input value=draft input=edit aria-label="Draft" testId="draft"
      input type="checkbox" checked=locked change=lock aria-label="Lock" testId="lock"
      column inert=locked:
        select value=under change=hide aria-label="Under" testId="under":
          option "Option A" value="a"
          option "Option B" value="b"
      button "Apply" press=apply testId="apply"
      button "Add" press=add testId="more"
      text \`\${seen} \${n}\` testId="state"
      text log testId="log"
`;
// `Both` hears each choice twice, and its first action replaces the value. No action reads `Plain`.
const kinds = `component App:
  state log = ""
  state n = 0
  state both = "a"
  state plain = "a"
  state size = 3
  state at = "2026-01-02T03:04"
  state on = false
  state draft = ""
  action see(value: string):
    log = log + "input " + value + ","
    both = "c"
  action done(value: string):
    log = log + "change " + value + ","
    both = value
  action grow(value: number):
    size = value
    log = log + \`size \${value},\`
  action plan(value: string):
    at = value
    log = log + "at " + value + ","
  action flip(value: bool):
    on = value
    log = log + "flip,"
  action edit(value: string):
    draft = value
    log = log + "draft " + value + ","
  action add:
    n = n + 1
  view:
    column:
      select value=both input=see change=done aria-label="Both" testId="both":
        option "Option A" value="a"
        option "Option B" value="b"
        option "Option C" value="c"
      select value=plain aria-label="Plain" testId="plain":
        option "Option A" value="a"
        option "Option B" value="b"
      input type="range" value=size min=0 max=9 step=1 change=grow aria-label="Size" testId="size"
      input type="datetime-local" value=at change=plan aria-label="At" testId="at"
      input type="checkbox" switch checked=on change=flip aria-label="On" testId="on"
      input value=draft input=edit aria-label="Draft" testId="draft"
      button "Add" press=add testId="more"
      text n testId="state"
      text log testId="log"
`;
// The script puts a styled field in the place of this one.
const styled = `atom mention prefix="@"

component App:
  state log = ""
  state kind = "a"
  state draft = ""
  action pick(value: string):
    kind = value
    log = log + "kind " + value + ","
  action edit(value: string):
    draft = value
    log = log + "draft " + value + ","
  view:
    column:
      textarea value=draft input=edit atoms="mention" atomFaces=[AtomFace(source="@ada", label="Ada", icon="", title="", color="", backgroundColor="", direction="", ariaLabel="")] aria-label="Draft" testId="draft"
      select value=kind change=pick aria-label="Kind" testId="kind":
        option "Option A" value="a"
        option "Option B" value="b"
      text log testId="log"
`;
// The page is published without a query. With `other`, the lower select gets the place of the upper.
const moved = `routes nav:
  tab home "/"
  notfound render=build

component App:
  state one = "a"
  state two = "a"
  derive other = searchParam(top(nav), "other") == "yes"
  action first(value: string):
    one = value
  action second(value: string):
    two = value
  view:
    column:
      if other:
        select value=one change=first aria-label="New" testId="new":
          option "Option A" value="a"
          option "Option B" value="b"
      select value=two change=second aria-label="Two" testId="two":
        option "Option A" value="a"
        option "Option B" value="b"
      if !other:
        select value=one change=first aria-label="Last" testId="last":
          option "Option A" value="a"
          option "Option B" value="b"
      text \`\${one} \${two}\` testId="log"
`;
// Text that compression cannot shorten to less than half.
const filler = Array.from({length: 24}, (_, i) => Array.from({length: 32}, (_, j) =>
  createHash('sha256').update(`${i}/${j}`).digest('base64url')).join(' '))
  .map(line => `      text "${line}"\n`).join('');

// The question stands in an inert part, which its dialog escapes while it is open.
const question = '      dialog id="question" aria-label="Question":\n        text "Sure?"\n';
const escaped = buttons.replace(question, `      row inert=true:
        dialog id="question" aria-label="Question":
          button "Sure" press=add testId="sure"
          row inert=true:
            button "Unsure" press=calm testId="unsure"
`) + filler;

// The script of this page stays in the document and waits for the first input.
const rows = '      for row in range(60) key=row:\n        button `Row ${row}` press=add testId="row"\n' + filler;
const deferred = buttons + rows;

let work;
const pages = {}, browsers = {};
beforeAll(async () => {
  const exact = tool(root, 'exact', ['-p', 'exact-cli', '--bin', 'exact']);
  work = mkdtempSync(join(tmpdir(), 'large-presses-'));
  const publish = (name, app) => {
    const built = Bun.spawnSync([exact, '--static-web', 'build', app, '--out', join(work, name)]);
    if (built.exitCode) throw Error(`${name}: ${built.stdout}${built.stderr}`);
    pages[name] = readFileSync(join(work, name, 'index.html'), 'utf8');
  };
  for (const [name, source] of Object.entries({
    small: buttons, large: buttons + filler, sites: sites + filler, asked: asked + filler,
    deferred, escaped, choices: choices + filler, chosen: choices + rows, moved: moved + filler,
    kinds: kinds + filler, asleep: kinds + rows, styled: styled + filler,
  })) {
    const app = join(work, 'app-' + name);
    mkdirSync(app);
    writeFileSync(join(app, 'app.json'), '{"name":"Presses","app":{"name":"Presses","id":"dev.exact.presses"}}');
    writeFileSync(join(app, 'app.contract'), source);
    publish(name, app);
  }
  publish('turn', join(root, 'apps/web-fixture/turn'));
  for (const engine of engines) browsers[engine] = await suiteBrowser(engine);
}, 300000);
afterAll(async () => {
  for (const browser of Object.values(browsers)) await browser.close();
  if (work) rmSync(work, {recursive: true});
});

// Opens a page on a connection that stalls after its first flight and presses `early` in that
// time. Then the rest arrives and `late` is pressed. With `before`, an earlier visit presses
// those, and this one is its reload, or with `back` the return to it.
async function visit(engine, html, early, late, read, {refused = [], before, chosen, back, stops, query = ''} = {}) {
  const rest = Promise.withResolvers(), bytes = gzipSync(html);
  let stalls = !before;
  const server = Bun.serve({hostname: '127.0.0.1', port: 0, idleTimeout: 60, fetch(request) {
    if (new URL(request.url).pathname !== '/') return new Response('Elsewhere', {status: 404});
    return new Response(new ReadableStream({async start(body) {
      body.enqueue(bytes.subarray(0, flight));
      if (stalls) await rest.promise;
      body.enqueue(bytes.subarray(flight));
      body.close();
    }}), {headers: {'content-type': 'text/html', 'content-encoding': 'gzip',
      // A return makes the document again.
      ...back && {'cache-control': 'no-store'}}});
  }});
  const page = await browsers[engine].newPage();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  try {
    if (before) {
      await page.goto(server.url.href);
      for (const id of before) await page.getByTestId(id).click();
      if (chosen) await page.getByTestId(chosen).selectOption({index: 2});
      stalls = true;
      if (back) {
        await page.goto(server.url.href + 'elsewhere');
        await page.goBack({waitUntil: 'commit'});
      } else await page.reload({waitUntil: 'commit'});
    } else await page.goto(server.url.href + query, {waitUntil: 'commit'});
    for (const id of early) {
      if (typeof id === 'function') await id(page);
      else if (id === 'type') await page.getByTestId('draft').pressSequentially('words');
      else if (id.keys) {
        await page.getByTestId(id.on).focus();
        for (const key of id.keys) await page.keyboard.press(key);
      }
      else if (id.press) for (const name of id.press) {
        const box = await page.getByTestId(name).boundingBox();
        await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
      }
      else await page.getByTestId(id).first().click();
    }
    expect(await page.evaluate(() => document.readyState), 'the script is still missing').toBe('loading');
    if (stops) await page.evaluate(() => stop());
    rest.resolve();
    // A visit that is stopped gets no load event.
    if (!stops) await page.waitForLoadState('load');
    const settled = async () => (await page.waitForFunction(read)).jsonValue();
    const states = [await settled()];
    for (const id of late) await (typeof id === 'function' ? id(page) : page.getByTestId(id).click());
    states.push(await settled());
    expect(errors).toEqual(refused);
    return states;
  } finally {
    rest.resolve();
    await page.close();
    server.stop(true);
  }
}

// The length that the list of the turn page shows, and its counter. A list with entries gets its
// rail first and its rows in a later frame.
const shown = () => {
  const rows = document.querySelector('[data-testid=rows]');
  const card = rows.querySelector('[aria-posinset]')?.firstElementChild;
  return (card || !rows.firstElementChild?.offsetHeight) &&
    [card?.children[1].textContent, document.querySelector('[data-testid=count]').textContent];
};
const presses = ['load-64', 'more', 'increment', 'increment'];
const kept = [['65', '2'], ['66', '2']];
const count = () => document.readyState === 'complete' && document.querySelector('[data-testid=count]').textContent;
const ended = () => document.readyState === 'complete' && [
  document.querySelector('[data-testid=state]').textContent,
  document.body._log ?? null, (document.body.onclick ?? document.body.oninput) && 'a recorder'];
const values = () => ['draft', 'total'].map(id =>
  document.querySelector(`[data-testid=${id}]`).textContent);
const state = () => [document.querySelector('[data-testid=state]').textContent,
  document.querySelector('[data-testid=tip]').matches(':popover-open')];

function once(html, from, to) {
  if (html.split(from).length !== 2) throw Error('The seed needs one place: ' + from);
  return html.replace(from, found => to.replace('$&', () => found));
}
const seeds = {
  'no queue': html => once(html, "closest('[inert]'))q.push(", "closest('[inert]')&&0)q.push("),
  'only the last press': html => once(html, "closest('[inert]'))q.push(", "closest('[inert]'))q.splice(0,9,"),
  'reversed order': html => once(html, 'of log){', 'of log.reverse()){'),
  'delivered twice': html => once(html, 'n.onclick(e);', '{n.onclick(e);n.onclick(e);}'),
};

for (const engine of engines) {
  // WebKit does not paint the few words of this page before the rest arrives.
  if (engine !== 'webkit') test(`${engine}: a stalled page runs its early presses in order`, async () => {
    expect(await visit(engine, pages.turn, presses, ['more'], shown)).toEqual(kept);
    for (const [name, seed] of Object.entries(seeds)) {
      expect(await visit(engine, seed(pages.turn), presses, ['more'], shown), name).not.toEqual(kept);
    }
    // The start restores the visit from history.
    const before = ['search', 'home'];
    expect(await visit(engine, pages.turn, ['increment'], ['increment'], count, {before})).toEqual(['0', '1']);
    const fresh = once(pages.turn, '?.router)r.oninput()', '?.router)0');
    expect(await visit(engine, fresh, ['increment'], ['increment'], count, {before}), 'a restored visit')
      .toEqual(['1', '2']);
  }, 120000);

  test(`${engine}: an early press runs only what its button can still do`, async () => {
    // Once closes itself. Leave stands in a condition, so it counts only as the first press. The
    // browser opens the popover when Add is pressed.
    const early = ['leave', 'leave', 'once', 'once', 'save', 'add'];
    expect(await visit(engine, pages.large, early, ['save'], state))
      .toEqual([['1 110 saved ', true], ['1 110 saved ', true]]);
    // A script that ends before it delivers the presses drops them and leaves no recorder.
    const stopped = once(pages.large, 'function drain(refused){', 'throw Error("no start");$&');
    const none = ['0 0 none', null, null];
    expect((await visit(engine, stopped, ['add'], [], ended, {refused: ['no start']}))[0]).toEqual(none);
    const left = once(stopped, "addEventListener('readystatechange'", "addEventListener('never'");
    expect((await visit(engine, left, ['add'], [], ended, {refused: ['no start']}))[0], 'a recorder that stays').not.toEqual(none);
    // A visit that is stopped never gets the script. WebKit reports no end of such a document.
    if (engine !== 'webkit') {
      expect((await visit(engine, pages.large, ['add'], [], ended, {stops: true}))[0]).toEqual(none);
      const parsed = once(pages.large, "addEventListener('readystatechange'", "addEventListener('never'");
      expect((await visit(engine, parsed, ['add'], [], ended, {stops: true}))[0], 'a recorder after a stop').not.toEqual(none);
    }
    // Ask runs a command, so it waits and opens no dialog. The browser opens Show's dialog, and
    // the presses before it still count.
    expect((await visit(engine, pages.large, ['ask', 'add', 'show'], [], state))[0][0]).toBe('2 0 none');
    // Once makes the row around Calm inert.
    expect((await visit(engine, pages.large, ['calm', 'once', 'calm'], [], state))[0][0]).toBe('0 1010 none');
    const awake = once(pages.large, ':not([inert],[inert] *)', '');
    expect((await visit(engine, awake, ['calm', 'once', 'calm'], [], state))[0][0], 'an inert button').toBe('0 2010 none');
    // The press goes to the page, because Playwright waits for a control below `inert`.
    const inDialog = {press: ['sure', 'unsure']};
    expect((await visit(engine, pages.escaped, ['show', inDialog], [], state))[0][0], 'a dialog in an inert part').toBe('2 0 none');
    const ancestors = pages.escaped.replaceAll("'[inert],dialog:modal'", "'[inert]'");
    expect((await visit(engine, ancestors, ['show', inDialog], [], state))[0][0], 'the inert part around the dialog').toBe('1 0 none');
    // A press on a control inside a button is not the button's.
    expect((await visit(engine, pages.large, ['inner', 'outer'], [], state))[0][0]).toBe('1 0 none');
    // An edit ends the queue, whether the press comes before it or after it.
    const edited = [['0 0 none', false], ['0 0 saved words', false]];
    expect(await visit(engine, pages.large, ['add', 'type', 'add'], ['save'], state)).toEqual(edited);
    const endless = once(pages.large, '()=>{q.off=1;r.onclick=r.oninput=null;}', '()=>{}');
    expect(await visit(engine, endless, ['add', 'type', 'add'], ['save'], state), 'a queue beside edits')
      .not.toEqual(edited);
    expect(pages.deferred).toContain('function _boot(');
    expect(await visit(engine, pages.deferred, early, ['add'], state))
      .toEqual([['1 110 saved ', true], ['2 110 saved ', false]]);
    expect(await visit(engine, pages.deferred, [], ['add', 'add'], state))
      .toEqual([['0 0 none', false], ['2 0 none', false]]);
    expect((await visit(engine, pages.deferred, [], [], ended))[0]).toEqual(none);
    // With this query Two stands one place lower. It keeps its element, so its press counts.
    const query = '?other=yes';
    for (const search of ['', query]) {
      expect((await visit(engine, pages.asked, ['two'], [], count, {query: search}))[0]).toBe('10');
    }
    // A start that gives the element of Two to One drops the press.
    const moved = once(pages.asked, 'adoptSite(node.dataset.k)!==adoptSite(row.key)', 'false');
    expect((await visit(engine, moved, ['two'], [], count, {query}))[0], 'a moved element').toBe('0');
    const reused = once(moved, '&&at===site(k)', '');
    expect((await visit(engine, reused, ['two'], [], count, {query}))[0], 'another button').toBe('1');
    // Tip has no action, so the press on the row is the first that runs. After it, a row can
    // stand for another item.
    expect((await visit(engine, pages.deferred, ['command', 'row'], [], state))[0][0]).toBe('1 0 none');
    expect((await visit(engine, pages.deferred, ['row', 'row', 'add'], [], state))[0][0]).toBe('2 0 none');
    expect((await visit(engine, once(pages.deferred, 'ran=1;', ''), ['row', 'row', 'add'], [], state))[0][0], 'a row after a press')
      .toBe('3 0 none');
    // Clear changes the text that a field shows.
    expect(await visit(engine, pages.sites, ['clear', 'add', 'add'], ['clear'], values))
      .toEqual([['', '2'], ['', '2']]);
    // An action reads where its button was pressed, although the text in the button took the press.
    const at = () => document.querySelector('[data-testid=at]').textContent;
    const [, place] = await visit(engine, pages.large, [], ['place'], at);
    expect((await visit(engine, pages.large, ['place'], [], at))[0]).toBe(place);
    expect((await visit(engine, once(pages.large, 'r.onclick=e=>{if(e.detail)', 'r.onclick=e=>{if(false)'), ['place'], [], at))[0], 'a late position')
      .not.toBe(place);
    const again = html => once(html, 'n.onclick(e);', 'n.click();');
    expect((await visit(engine, again(pages.large), ['add'], [], state))[0], 'a second click')
      .not.toEqual(['1 0 none', true]);
  }, 60000);
}

// What a person does with the keyboard, and what the page shows of it.
const keys = (on, ...keys) => ({on, keys});
// The options share their first letter, which moves to the next one. On a Mac an arrow opens the menu.
const down = on => keys(on, 'o'), space = on => keys(on, 'Space');
const right = on => keys(on, 'ArrowRight');
const left = () => document.readyState === 'complete' && [
  document.querySelector('[data-testid=log]').textContent,
  document.querySelector('[data-testid=state]')?.textContent,
  ...[...document.querySelectorAll('select,input')].map(n => n.type === 'checkbox' ? n.checked : n.value)];
const rest = [false, '3', '2026-01-02', '', false, 'a'];
const choiceSeeds = {
  'no record': html => once(html, 'if(!e.isTrusted)return;', 'return;'),
  'the order of the first choice': html => once(html, 'picks.delete(n);', ''),
  'delivered twice': html => once(html, "['input','change'])if(p[type]", "['input','change','change'])if(p[type]"),
};

for (const engine of engines) test(`${engine}: a stalled page delivers each early choice once, in order`, async () => {
  expect(pages.chosen).toContain('function _boot(');
  expect(pages.choices).not.toContain('function _boot(');
  const early = [down('kind'), space('ready'), 'type', right('size'), down('kind')];
  const kept = ['ready,draft words,size 4,kind c,', 'none 0', 'c', true, '4', '2026-01-02', 'words', false, 'a'];
  for (const name of ['choices', 'chosen']) {
    const html = pages[name];
    // The choices arrive before the next press, whose action reads them.
    expect(await visit(engine, html, early, ['apply'], left), name).toEqual([kept, kept.with(1, 'c 0')]);
    for (const [seed, change] of Object.entries(choiceSeeds)) {
      expect((await visit(engine, change(html), early, [], left))[0], `${name}, ${seed}`).not.toEqual(kept);
    }
    // The browser reports no change for a date until its new value is whole, and WebKit not before
    // the field loses the focus.
    const [day] = await visit(engine, html, [keys('day', 'ArrowUp'), keys('draft')], [], left);
    expect(day[0]).toBe(`day ${day[5]},`);
    expect(day[5]).not.toBe('2026-01-02');
    // An edit ends the queue of presses.
    expect((await visit(engine, html, ['more', down('kind'), 'more'], [], left))[0])
      .toEqual(['kind b,', 'none 0', 'b', ...rest]);
    // The first choice closes the select of the second.
    expect((await visit(engine, html, [down('under'), space('lock')], [], left))[0][0]).toBe('under b,');
    expect((await visit(engine, html, [space('lock'), down('under')], [], left))[0])
      .toEqual(['', 'none 0', 'a', ...rest.with(4, true)]);
    // The field still has the focus.
    expect((await visit(engine, html, [down('kind'), 'type'], [], left))[0][0]).toBe('kind b,draft words,');
    // The browser can restore the choice of the visit before, which nobody made on this one.
    for (const back of name === 'chosen' ? [false, true] : [false]) {
      const [shown, after] = await visit(engine, html, [], ['apply'], left, {before: ['apply'], chosen: 'kind', back});
      expect([shown[0], after[0], after[1]], `back ${back}`).toEqual(['', '', 'a 0']);
      // Chromium restores it on a return and Firefox on a reload, and the page still sleeps.
      if (name === 'chosen' && engine === (back ? 'chromium' : 'firefox')) expect(shown[2]).toBe('b');
    }
  }
  const asleep = once(pages.chosen, 'if(r._picks?.wake)wake();', '');
  expect((await visit(engine, asleep, [down('kind')], [], left))[0][0], 'a page that sleeps').toBe('');
  // With the query, the start gives the place of a select to another one.
  const text = () => document.readyState === 'complete' && document.querySelector('[data-testid=log]').textContent;
  expect((await visit(engine, pages.moved, [down('two')], [], text))[0]).toBe('a b');
  const other = {query: '?other=yes'};
  expect((await visit(engine, pages.moved, [down('two')], [], text, other))[0]).toBe('a b');
  const given = once(pages.moved, 'adoptSite(node.dataset.k)!==adoptSite(row.key)', 'false');
  expect((await visit(engine, given, [down('two')], [], text, other))[0], 'a moved element').toBe('a a');
  const reused = once(given, '&&p.at===picks.site(n._k??n.dataset.k??n.dataset.x)', '');
  expect((await visit(engine, reused, [down('two')], [], text, other))[0], 'another select').toBe('b a');
}, 120000);

// Drags the thumb of the range to a third value, and lets it go.
const drag = async page => {
  const box = await page.getByTestId('size').boundingBox();
  await page.mouse.move(box.x + box.width * 0.4, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width * 0.7, box.y + box.height / 2, {steps: 3});
};
const drop = page => page.mouse.up();
const recorder = () => document.readyState === 'complete' && [document.body._picks ?? null];

for (const engine of engines) test(`${engine}: an early choice runs what its control hears`, async () => {
  const see = async (html, early, late = [], options) => visit(engine, html, early, late, left, options);
  for (const name of ['kinds', 'asleep']) {
    const html = pages[name], asleep = name === 'asleep';
    expect(html.includes('function _boot(')).toBe(asleep);
    // The first action replaces the value, and the second still gets the choice.
    const both = async html => (await see(html, [down('both')]))[0].slice(0, 3);
    expect(await both(html), name).toEqual(['input b,change b,', '0', 'b']);
    expect(await both(once(html, "['input','change'])if(p[type]", "['change','input'])if(p[type]")), 'the other order')
      .not.toEqual(['input b,change b,', '0', 'b']);
    // The first turn sets a control that no action reads back to its state.
    const plain = async html => (await see(html, [down('plain')], ['more'])).map(shown => shown[3]);
    expect(await plain(html), name).toEqual([asleep ? 'b' : 'a', 'a']);
    const every = once(once(html, 'picks.site(n.dataset.k??n.dataset.x)', "'0'"), "&&n['on'+type]", '');
    expect(await plain(every), 'a control without an action').toEqual(['b', 'b']);
    // The browser still reports the end of a drag that began before the script.
    const dragged = ['size 6,', '0', 'a', 'a', '6'], held = dragged.with(0, '');
    const range = async (html, early) => (await see(html, early, [drop])).map(shown => shown.slice(0, 5));
    expect(await range(html, [drag]), name).toEqual([held, dragged]);
    expect((await range(html, [drag, drop, drag]))[0], name).toEqual(dragged);
    expect(await range(once(html, "['input','change'])if(p[type]", "['change'])if(p[type]"), [drag]), 'a drag that is dropped')
      .not.toEqual([held, dragged]);
    const [other] = await see(html, [space('on'), keys('at', 'ArrowUp'), keys('draft')]);
    expect(other[5]).not.toBe('2026-01-02T03:04');
    expect(other).toEqual([`flip,at ${other[5]},`, '0', 'a', 'a', '3', other[5], true, '']);
    // The listeners go away with the load, if the script never comes or stops before it delivers.
    expect((await visit(engine, html, [], [], recorder))[0], name).toEqual([null]);
    const never = html => once(html, "addEventListener('readystatechange',picks.end", "addEventListener('never',picks.end");
    // WebKit reports no end of a stopped document.
    if (engine !== 'webkit') {
      expect((await visit(engine, html, [down('both')], [], recorder, {stops: true}))[0], name).toEqual([null]);
      expect((await visit(engine, never(html), [down('both')], [], recorder, {stops: true}))[0], 'a recorder after a stop')
        .not.toEqual([null]);
    }
    if (asleep) continue;
    // The verdict on the first turn says nothing on what a person entered.
    const verdict = once(html, "const refused=verdict!=='Accepted'", 'const refused=true');
    expect((await see(verdict, [down('both'), 'type']))[0][0]).toBe('input b,change b,draft words,');
    const thrown = once(html, 'function deliverPicks(){', 'throw Error("no start");$&');
    const refused = ['no start'];
    expect((await visit(engine, thrown, [down('both')], [], recorder, {refused}))[0]).toEqual([null]);
    expect((await visit(engine, never(thrown), [down('both')], [], recorder, {refused}))[0], 'a recorder that stays')
      .not.toEqual([null]);
  }
  // Text alone starts no waiting script. The first press delivers it.
  const typed = async html => (await see(html, ['type'], ['more'])).map(shown => shown[0]);
  expect(await typed(pages.asleep)).toEqual(['', 'draft words,']);
  expect(await typed(once(pages.asleep, 'picks.set(n,p);', 'picks.set(n,p);picks.wake=1;')), 'text that starts the script')
    .toEqual(['draft words,', 'draft words,']);
  // The styled field takes the turn of the field that it replaces.
  const styled = async html => (await see(html, [down('kind'), 'type']))[0][0];
  expect(await styled(pages.styled)).toBe('kind b,draft words,');
  expect(await styled(once(pages.styled, 'if(p)r._picks.set(n,p);', '')), 'a field that loses its turn')
    .toBe('draft words,kind b,');
  // The history can restore another route than the document shows.
  const restored = async html => (await visit(engine, html, [down('two')], [],
    () => document.readyState === 'complete' && document.querySelector('[data-testid=log]').textContent, {before: []}))[0];
  expect(await restored(pages.moved)).toBe('a a');
  expect(await restored(once(pages.moved, '?.router)picks.end();', '?.router)0;')), 'a restored visit').toBe('a b');
}, 120000);

test('a page of one flight keeps no presses', () => {
  expect(gzipSync(pages.small).length).toBeLessThan(flight);
  expect(pages.small).not.toContain('_log');
  expect(pages.large).toContain('_log');
  expect(pages.sites).toContain('data-x=');
});
