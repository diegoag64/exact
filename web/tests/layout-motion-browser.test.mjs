import {afterAll, beforeAll, expect, setDefaultTimeout, test} from 'bun:test';
import {mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {resolve} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {fixtureDeadlineMs, webPublisher} from './support/browser.mjs';

setDefaultTimeout(fixtureDeadlineMs);
const root = resolve(import.meta.dir, '../..');
const MOVE = '-exact-layout-transition=(still ? "none" : "400ms linear")';
const app = `component App:
  state open = false
  state wide = false
  state still = false
  state ticks = 0
  state draft = ""
  state order = ["a", "b", "c"]
  action toggle:
    open = !open
  action widen:
    wide = !wide
  action quiet:
    still = !still
  action tick:
    ticks = ticks + 1
  action turn:
    order = order.slice(1).concat(order.slice(0, 1))
  action edit(value: string):
    draft = value
  view:
    column width=600:
      row:
        button "Toggle" testId="toggle" press=toggle
        button "Widen" testId="widen" press=widen
        button "Quiet" testId="quiet" press=quiet
        button "Tick" testId="tick" press=tick
        button "Turn" testId="turn" press=turn
        text \`\${ticks}\`
      row height=60:
        column testId="panel" width=(open ? 300 : 100) box-sizing="border-box" overflow="hidden" background-color="#ccddee" border="2px solid #223344" border-radius=12 box-shadow="0 2px 8px #000000" ${MOVE}:
          text "Words that would wrap in a narrow panel" width=290 testId="words"
        column testId="page" flex-grow=1 ${MOVE}:
          text "Page" testId="inside"
      box testId="spring" width=(wide ? 240 : 40) height=20 background-color="#cc0000" -exact-layout-transition="-exact-spring(560, 45, 1)"
      box testId="turned" margin-left=(open ? 100 : 0) width=40 height=20 rotate="90deg" translate="10px 0px" ${MOVE}
      column overflow="hidden" testId="field" ${MOVE}:
        textarea value=draft input=edit field-sizing="content" aria-label="Message" testId="message"
      text "Below" testId="below" ${MOVE}
      for key in order key=key:
        box testId=key height=(key == "a" ? 30 : 20) background-color="#ddeeff" ${MOVE}:
          text key
      box testId="fluid" width="50vw" height=20 background-color="#00aa00" ${MOVE}
`;
// Rows of three heights, so a slot that takes another row changes its size.
const list = `component App:
  state rows = [${Array.from({length: 300}, (_, i) => i)}]
  view:
    column height=400:
      list flex-grow=1 min-height=0 virtualized=true estimated-item-height=30 testId="list":
        for row in rows key=row:
          column:
            box height=(row % 3 == 0 ? 50 : 20) background-color="#ddeeff" -exact-layout-transition="400ms linear":
              text \`Row \${row}\`
`;
// Boxes with animations of their own, and pictures.
const extras = `keyframes sway:
  from translate="0px 0px"
  to translate="4000px 0px"
keyframes rise:
  from opacity=0.2
  to opacity=1
component App:
  state wide = false
  state picture = "/none.svg"
  action widen:
    wide = !wide
  action load:
    picture = "/late.svg"
  view:
    column width=600 align-items="flex-start":
      button "Widen" testId="widen" press=widen
      button "Load" testId="load" press=load
      image "/now.svg" testId="picture" alt="" width=(wide ? 200 : 100) height=(wide ? 80 : 40) -exact-layout-transition="400ms linear"
      svg testId="drawing" width=(wide ? 200 : 100) height=(wide ? 80 : 40) viewBox="0 0 10 4" -exact-layout-transition="400ms linear":
        rect x=0 y=0 width=10 height=4 fill="#cc0000"
      svg testId="tilted" rotate="90deg" width=(wide ? 200 : 100) height=(wide ? 80 : 40) viewBox="0 0 10 4" -exact-layout-transition="400ms linear":
        rect x=0 y=0 width=10 height=4 fill="#cc0000"
      box testId="swaying" width=(wide ? 200 : 100) height=20 background-color="#00aa00" animation="sway 10s linear infinite" -exact-layout-transition="400ms linear"
      column testId="port" height=60 overflow-y="auto":
        box testId="risen" width=(wide ? 200 : 100) height=20 flex-shrink=0 background-color="#00aa00" animation="rise linear" animation-timeline="view()" -exact-layout-transition="400ms linear"
        box height=300 flex-shrink=0
      image picture testId="late" alt=""
      text "Under" testId="under" -exact-layout-transition="400ms linear"
`;
// The small script of a page that writes only text.
const scalar = `component App:
  state words = "One line"
  action more:
    words = "One\\nand\\nmore"
  view:
    column gap=8:
      button "More" testId="more" press=more
      text words white-space="pre" testId="words" -exact-layout-transition="400ms linear"
      text "Below" testId="below" -exact-layout-transition="400ms linear"
`;
const routed = `routes nav:
  narrow "/"
  wide "/wide"
    when "no" == "no" else redirect narrow
component App:
  view:
    column width=600:
      box testId="routed" width=(top(nav).name == "wide" ? 300 : 100) height=20 background-color="#00aa00" -exact-layout-transition="400ms linear"
      text top(nav).url
`;
// The marked box stands directly below the root of the fragment.
const fragment = `component App:
  state open = false
  action toggle:
    open = !open
  view:
    column testId="top" width=(open ? 300 : 100) background-color="#ddeeff" -exact-layout-transition="400ms linear":
      button "Toggle" testId="toggle" press=toggle
`;
const svg = '<svg xmlns="http://www.w3.org/2000/svg" width="50" height="60"><rect width="50" height="60"/></svg>';

const dir = mkdtempSync(resolve(tmpdir(), 'exact-layout-motion-'));
let server;
beforeAll(() => {
  writeFileSync(resolve(dir, 'app.json'), '{"app":{"id":"dev.exact.test.layout-motion","name":"LayoutMotion"},"host":{"web":{}}}');
  const cli = webPublisher(process.env.EXACT_BIN);
  for (const [site, source, ...flags] of [['app', app], ['embed', app, '--embed'], ['list', list], ['extras', extras],
    ['scalar', scalar], ['routed', routed, '--embed', '--history', 'memory'], ['fragment', fragment, '--fragment', 'host']]) {
    writeFileSync(resolve(dir, 'app.contract'), source);
    const built = Bun.spawnSync([cli, '--static-web', 'build', dir, '--out', resolve(dir, site), ...flags], {cwd: root});
    const output = built.stdout.toString() + built.stderr.toString();
    expect(built.exitCode, output).toBe(0);
    expect(output).not.toContain('web.motion-ignored');
  }
  server = Bun.serve({hostname: '127.0.0.1', port: 0, async fetch(request) {
    const {pathname} = new URL(request.url);
    if (pathname === '/mount') return new Response('<!doctype html><div id="host"></div>', {headers: {'Content-Type': 'text/html'}});
    if (pathname === '/shadow') {
      const inside = await Bun.file(resolve(dir, 'fragment/index.html')).text();
      return new Response(`<!doctype html><div id="host"><template shadowrootmode="open">${inside}</template></div>`, {headers: {'Content-Type': 'text/html'}});
    }
    if (pathname.endsWith('.svg') && pathname !== '/none.svg') return new Response(svg, {headers: {'Content-Type': 'image/svg+xml'}});
    const file = Bun.file(resolve(dir, pathname.slice(1) + (pathname.endsWith('/') ? 'index.html' : '')));
    return await file.exists() ? new Response(file) : new Response(null, {status: 404});
  }});
}, 60000);
afterAll(() => {
  server?.stop(true);
  rmSync(dir, {recursive: true, force: true});
});

const engines = (process.env.EXACT_LAYOUT_MOTION_ENGINES ?? 'chromium,firefox').split(',');

async function open(browser, site = 'app/', options = {}) {
  const page = await browser.newPage(options);
  // Every animation holds its clock, so a test reads the frame it names.
  await page.addInitScript(() => {
    const animate = Element.prototype.animate;
    Element.prototype.animate = function(...args) {
      const animation = animate.apply(this, args);
      if (!window.running) animation.pause();
      return animation;
    };
  });
  page.on('pageerror', error => { throw error; });
  await page.goto(server.url + site);
  // The first boxes are measured before the first change.
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  return page;
}
const at = (page, ms) => page.evaluate(ms => {
  const tree = document.querySelector('#host')?.shadowRoot ?? document;
  for (const animation of tree.getAnimations()) animation.currentTime = ms;
}, ms);
const box = async (page, id) => {
  const {x, y, width, height} = await page.getByTestId(id).boundingBox();
  return [x, y, width, height].map(Math.round);
};
const press = (page, id) => page.getByTestId(id).evaluate(button => button.click());
const count = page => page.evaluate(() => document.getAnimations().length);
// The painted box behind an element that changes size.
const plate = (page, id) => page.getByTestId(id).evaluate(node => {
  const plate = node.previousElementSibling;
  if (!plate?.inert) return null;
  const css = getComputedStyle(plate), {x, width, height} = plate.getBoundingClientRect();
  return {box: [x, width, height].map(Math.round), color: css.backgroundColor, radius: css.borderRadius, border: css.borderRightWidth,
    under: getComputedStyle(node).backgroundColor};
});

for (const engine of engines) {
  test(`${engine}: a panel opens and closes over content that is laid out once`, async () => {
    const page = await open(await suiteBrowser(engine));
    const words = await box(page, 'words'), clip = () => page.getByTestId('panel').evaluate(node => getComputedStyle(node).clipPath);
    await press(page, 'toggle');
    for (const [ms, width] of [[0, 100], [100, 150], [300, 250]]) {
      await at(page, ms);
      expect(await plate(page, 'panel')).toEqual({box: [0, width, 60], color: 'rgb(204, 221, 238)', radius: '12px', border: '2px', under: 'rgba(0, 0, 0, 0)'});
      expect(await box(page, 'panel')).toEqual([0, expect.any(Number), 300, 60]);
      expect(await box(page, 'words')).toEqual(words);
      expect(await clip()).toStartWith(`inset(2px ${302 - width}px 2px 2px round`);
      // The page beside it moves with its content, at its own final width.
      expect((await box(page, 'page')).slice(0, 1).concat((await box(page, 'inside'))[0])).toEqual([width, width]);
    }
    // A change in the middle goes on from what is shown: 250 px at 300 ms.
    await press(page, 'toggle');
    expect((await plate(page, 'panel')).box).toEqual([0, 250, 60]);
    expect((await box(page, 'page'))[0]).toBe(250);
    await at(page, 200);
    expect((await plate(page, 'panel')).box).toEqual([0, 175, 60]);
    // The closing panel still shows what its edge has not reached.
    expect(await page.getByTestId('panel').evaluate(node => getComputedStyle(node).overflowX)).toBe('visible');
    expect(await box(page, 'words')).toEqual(words);
    // Another update keeps the motion and its clock.
    await press(page, 'tick');
    expect((await plate(page, 'panel')).box).toEqual([0, 175, 60]);
    await page.evaluate(() => document.getAnimations().forEach(animation => animation.finish()));
    // The browser reports the end in a later task.
    await page.waitForFunction(() => !document.querySelector('[inert]'));
    expect(await plate(page, 'panel')).toBeNull();
    expect((await box(page, 'panel')).slice(2)).toEqual([100, 60]);
    expect(await page.getByTestId('panel').evaluate(node => [node.style.clipPath, getComputedStyle(node).backgroundColor])).toEqual(['', 'rgb(204, 221, 238)']);
    await page.close();
  });

  test(`${engine}: a field grows with its text, and a rotated box moves in its parent`, async () => {
    const page = await open(await suiteBrowser(engine));
    const below = await box(page, 'below'), before = await box(page, 'message');
    await page.getByTestId('message').focus();
    await page.keyboard.insertText('1\n2\n3\n4\n5');
    const after = await box(page, 'message'), grown = after[3] - before[3];
    expect(grown).toBeGreaterThan(40);
    expect((await box(page, 'below'))[1]).toBe(below[1]);
    await at(page, 200);
    expect((await box(page, 'below'))[1]).toBe(below[1] + grown / 2);
    expect(await box(page, 'message')).toEqual(after);
    const turned = await box(page, 'turned');
    await press(page, 'toggle');
    await at(page, 100);
    expect(await box(page, 'turned')).toEqual([turned[0] + 25, ...turned.slice(1)]);
    await page.close();
  });

  test(`${engine}: an interrupted spring keeps its speed`, async () => {
    const page = await open(await suiteBrowser(engine));
    const width = async ms => {
      await at(page, ms);
      return page.getByTestId('spring').evaluate(node => node.previousElementSibling.getBoundingClientRect().width);
    };
    // The same spring integrated in small steps, with its target moved back after 60 ms.
    let x = 40, speed = 0;
    const run = (target, ms) => {
      for (let i = 0; i < ms * 100; i++) {
        speed += (560 * (target - x) - 45 * speed) / 1e5;
        x += speed / 1e5;
      }
      return x;
    };
    await press(page, 'widen');
    expect(Math.abs(await width(60) - run(240, 60))).toBeLessThan(.5);
    await press(page, 'widen');
    expect(Math.abs(await width(0) - x)).toBeLessThan(.5);
    // Between keyframes 1/120 s apart, this spring's curve leaves the line by less than 1 px.
    let last = 0;
    for (const ms of [10, 25, 50, 100, 200]) {
      expect(Math.abs(await width(ms) - run(40, ms - last))).toBeLessThan(1);
      last = ms;
    }
    expect(speed).toBeLessThan(0);
    await page.close();
  });

  test(`${engine}: rows change places, and a box whose transition is off moves at once`, async () => {
    const page = await open(await suiteBrowser(engine));
    const first = (await box(page, 'a'))[1];
    await press(page, 'turn');
    expect((await box(page, 'a'))[1]).toBe(first);
    expect((await box(page, 'b'))[1]).toBe(first + 30);
    await at(page, 200);
    expect([(await box(page, 'a'))[1], (await box(page, 'b'))[1]]).toEqual([first + 20, first + 15]);
    await press(page, 'quiet');
    expect(await count(page)).toBe(0);
    await press(page, 'turn');
    await press(page, 'toggle');
    expect(await count(page)).toBe(0);
    expect((await box(page, 'panel'))[2]).toBe(300);
    // Turning it on and moving in later updates starts from the place it was given without motion.
    await press(page, 'quiet');
    await press(page, 'toggle');
    expect((await plate(page, 'panel')).box[1]).toBe(300);
    await page.close();
  });

  test(`${engine}: reduced motion and a resized window put every box in its place`, async () => {
    const browser = await suiteBrowser(engine);
    const page = await open(browser, 'app/', {reducedMotion: 'reduce'});
    await press(page, 'toggle');
    expect([await count(page), (await box(page, 'page'))[0]]).toEqual([0, 300]);
    await page.emulateMedia({reducedMotion: 'no-preference'});
    // WebKit gives the page the new preference with its next frame.
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    await press(page, 'toggle');
    expect(await count(page)).toBeGreaterThan(0);
    await page.emulateMedia({reducedMotion: 'reduce'});
    await page.waitForFunction(() => !document.getAnimations().length);
    expect((await box(page, 'page'))[0]).toBe(100);
    await page.emulateMedia({reducedMotion: 'no-preference'});
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    await press(page, 'toggle');
    expect(await count(page)).toBeGreaterThan(0);
    await page.setViewportSize({width: 500, height: 500});
    await page.waitForFunction(() => !document.getAnimations().length);
    expect([(await box(page, 'fluid'))[2], (await box(page, 'page'))[0]]).toEqual([250, 300]);
    await page.close();
  });

  test(`${engine}: a virtualized list scrolls without motion`, async () => {
    const page = await open(await suiteBrowser(engine), 'list/');
    const seen = await page.evaluate(async () => {
      const port = [...document.querySelectorAll('*')].find(node => node.scrollHeight > node.clientHeight + 1000);
      let most = 0;
      for (let y = 0; y < 6000; y += 170) {
        port.scrollTop = y;
        await new Promise(requestAnimationFrame);
        await new Promise(requestAnimationFrame);
        most = Math.max(most, document.getAnimations().length);
      }
      return [port.querySelectorAll('[data-exact-move]').length > 5, most];
    });
    expect(seen).toEqual([true, 0]);
    await page.close();
  });

  test(`${engine}: a box moves on when updates replace animations that have yet to start`, async () => {
    const page = await open(await suiteBrowser(engine));
    const [width, soonest, latest] = await page.evaluate(async () => {
      window.running = true;
      const get = id => document.querySelector(`[data-testid=${id}]`), panel = get('panel');
      // An idle page draws no frames, and its timeline can stand still.
      await new Promise(done => setTimeout(done, 200));
      const start = performance.now();
      get('toggle').click();
      // The script answers in the microtask after the update.
      await Promise.resolve();
      // No frame is drawn meanwhile, so the animations wait for their start.
      const moved = performance.now();
      while (performance.now() < moved + 60);
      const again = performance.now();
      get('tick').click();
      await Promise.resolve();
      const width = panel.previousElementSibling.getBoundingClientRect().width;
      return [width, 100 + (again - moved) / 2, 100 + (performance.now() - start) / 2].map(Math.round);
    });
    expect(width).toBeGreaterThanOrEqual(soonest - 1);
    expect(width).toBeLessThanOrEqual(latest + 1);
    await page.close();
  });

  test(`${engine}: a picture that loads moves nothing, and pictures scale`, async () => {
    const page = await open(await suiteBrowser(engine), 'extras/');
    const under = (await box(page, 'under'))[1], late = (await box(page, 'late'))[3];
    expect(late).toBeLessThan(60);
    await press(page, 'load');
    await page.waitForFunction(() => document.querySelector('[data-testid=late]').naturalHeight === 60);
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect((await box(page, 'under'))[1]).toBe(under + 60 - late);
    await press(page, 'widen');
    for (const [ms, size] of [[0, [100, 40]], [200, [150, 60]]]) {
      for (const id of ['picture', 'drawing']) {
        await page.getByTestId(id).evaluate((node, ms) => node.getAnimations().forEach(animation => animation.currentTime = ms), ms);
        expect((await box(page, id)).slice(2)).toEqual(size);
      }
    }
    await page.close();
  });

  test(`${engine}: a box that resizes keeps its own animations`, async () => {
    const page = await open(await suiteBrowser(engine), 'extras/');
    const seen = await page.evaluate(async () => {
      window.running = true;
      const get = id => document.querySelector(`[data-testid=${id}]`), swaying = get('swaying'), risen = get('risen');
      get('widen').click();
      await new Promise(requestAnimationFrame);
      await new Promise(requestAnimationFrame);
      const plates = [swaying, risen].map(node => node.previousElementSibling);
      return [Math.round(plates[0].getBoundingClientRect().x - swaying.getBoundingClientRect().x),
        plates[1]?.inert, getComputedStyle(plates[1] ?? risen).opacity === getComputedStyle(risen).opacity];
    });
    expect(seen).toEqual([0, true, true]);
    await page.close();
  });

  test(`${engine}: a page that writes only text moves its boxes`, async () => {
    const page = await open(await suiteBrowser(engine), 'scalar/');
    const below = (await box(page, 'below'))[1], height = (await box(page, 'words'))[3];
    await press(page, 'more');
    const grown = (await box(page, 'words'))[3] - height;
    expect(grown).toBeGreaterThan(20);
    await at(page, 200);
    expect((await box(page, 'below'))[1]).toBe(below + grown / 2);
    await page.close();
  });

  test(`${engine}: a box in a scrolled container keeps its paint in place`, async () => {
    const page = await open(await suiteBrowser(engine), 'extras/');
    const scroll = top => page.getByTestId('port').evaluate((port, top) => port.scrollTop = top, top);
    await scroll(10);
    await press(page, 'widen');
    const seen = [];
    for (const top of [10, 15]) {
      await scroll(top);
      seen.push(await page.getByTestId('risen').evaluate(node => {
        const plate = node.previousElementSibling, port = node.parentElement;
        return [plate.getBoundingClientRect().y - node.getBoundingClientRect().y, node.getBoundingClientRect().y - port.getBoundingClientRect().y,
          plate.offsetParent === port];
      }));
    }
    expect(seen).toEqual([[0, -10, true], [0, -15, true]]);
    await page.close();
  });

  test(`${engine}: a rotated drawing keeps its clock when the page updates`, async () => {
    const page = await open(await suiteBrowser(engine), 'extras/');
    // Reads where the drawing is at a time of its motion.
    const shown = ms => page.getByTestId('tilted').evaluate((node, ms) => {
      for (const animation of node.getAnimations()) animation.currentTime = ms;
      return Math.round(node.getBoundingClientRect().x);
    }, ms);
    const from = await shown(0);
    await press(page, 'widen');
    expect([await shown(0), await shown(200)]).toEqual([from, from + 15]);
    await page.getByTestId('widen').evaluate(button => button.title = 'Another update');
    expect(await shown(300)).toBe(from + 23);
    await page.close();
  });

  test(`${engine}: a fragment in a shadow root moves the box at its top`, async () => {
    const page = await open(await suiteBrowser(engine), 'shadow');
    await press(page, 'toggle');
    await at(page, 200);
    expect((await plate(page, 'top')).box[1]).toBe(200);
    await page.close();
  });

  test(`${engine}: an embedded view opens its address in place and ends its motion with its signal`, async () => {
    const page = await open(await suiteBrowser(engine), 'mount');
    expect(await page.evaluate(async () => {
      const {mount} = await import('/routed/index.js');
      const host = document.querySelector('#host'), stop = new AbortController(), frame = () => new Promise(requestAnimationFrame);
      const view = mount(host, {initialUrl: '/wide', signal: stop.signal}), tree = host.shadowRoot, seen = [];
      const look = () => seen.push([tree.querySelector('[data-testid=routed]').offsetWidth, tree.getAnimations().length > 0, tree.querySelectorAll('[inert]').length]);
      await frame();
      await frame();
      look();
      view.navigate('/');
      await frame();
      await frame();
      look();
      stop.abort();
      look();
      return seen;
    })).toEqual([[300, false, 0], [100, true, 1], [100, false, 0]]);
    await page.close();
  });

  test(`${engine}: an embedded view can start in a loading page and stops with its signal`, async () => {
    const page = await open(await suiteBrowser(engine), 'mount');
    expect(await page.evaluate(async () => {
      Object.defineProperty(document, 'readyState', {value: 'loading'});
      const {mount} = await import('/embed/index.js');
      const host = document.querySelector('#host'), stop = new AbortController(), frame = () => new Promise(requestAnimationFrame);
      mount(host, {signal: stop.signal});
      await frame();
      await frame();
      const tree = host.shadowRoot, field = tree.querySelector('[data-testid=message]'), seen = [];
      for (const lines of [3, 5, 7]) {
        if (lines === 7) stop.abort();
        field.value = '\n'.repeat(lines);
        field.dispatchEvent(new Event('input', {bubbles: true}));
        await frame();
        await frame();
        seen.push(tree.getAnimations().length > 0);
        // The next change comes before the browser reports the end.
        tree.getAnimations().forEach(animation => animation.finish());
      }
      return seen;
    })).toEqual([true, true, false]);
    await page.close();
  });

  test(`${engine}: an embedded view plays it and leaves nothing behind`, async () => {
    const page = await open(await suiteBrowser(engine), 'mount');
    await page.evaluate(async () => {
      const {mount} = await import('/embed/index.js');
      window.view = await mount(document.querySelector('#host'));
      await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
    });
    await press(page, 'toggle');
    await at(page, 100);
    expect((await plate(page, 'panel')).box[1]).toBe(150);
    expect(await page.evaluate(async () => {
      const tree = document.querySelector('#host').shadowRoot, panel = tree.querySelector('[data-testid=panel]');
      tree.getAnimations().forEach(animation => animation.finish());
      await new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done)));
      return [tree.getAnimations().length, tree.querySelectorAll('[inert]').length, getComputedStyle(panel).backgroundColor];
    })).toEqual([0, 0, 'rgb(204, 221, 238)']);
    await page.close();
  });
}
