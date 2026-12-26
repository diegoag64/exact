// A design's dial that a slider changes (LLP 1172.020 E3). Each seed changes the
// published page and must fail the check it names.
import { afterAll, beforeAll, expect, test } from 'bun:test';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { inBrowsers as inEngines } from './mode-pins/publications.mjs';

const inBrowsers = run => inEngines(run, []);

const prebuilt = process.env.EXACT_DIAL_PREBUILT;
let directory;
beforeAll(async () => {
  directory = prebuilt ?? mkdtempSync(join(tmpdir(), 'exact-dial-'));
  if (prebuilt) return;
  const cargo = Bun.spawn(['cargo', 'test', '-p', 'exact-static-web', '--test', 'run_time_dial', '--', '--ignored'], {
    env: { ...process.env, CARGO_INCREMENTAL: '0', EXACT_DIAL_OUT: directory },
    stdout: 'inherit', stderr: 'inherit',
  });
  expect(await cargo.exited).toBe(0);
}, 600000);
afterAll(() => { if (!prebuilt && directory) rmSync(directory, { recursive: true, force: true }); });

/** Open `site` at the root of an origin of its own, with `seed` over its page. */
async function open(browser, site, run, { seed = html => html, options = {} } = {}) {
  const base = join(directory, site);
  const server = Bun.serve({
    hostname: '127.0.0.1', port: 0,
    async fetch(request) {
      const { pathname } = new URL(request.url);
      if (pathname === '/index.js') return new Response(Bun.file(join(directory, 'embed/index.js')));
      const file = Bun.file(join(base, pathname, 'index.html'));
      if (!await file.exists()) return new Response(null, { status: 404 });
      return new Response(seed(await file.text()), { headers: { 'content-type': 'text/html' } });
    },
  });
  const page = await browser.newPage(options);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  try {
    await page.goto(server.url.href);
    await page.waitForFunction(() => document.querySelector('[data-testid]') || document.body.dataset.ready === '');
    const result = await run(page);
    expect(errors).toEqual([]);
    return result;
  } finally {
    await page.context().close();
    server.stop(true);
  }
}

/** Replace `from`, which the page must hold, with `to`. */
const swap = (from, to) => html => {
  expect(html).toContain(from);
  return html.replaceAll(from, to);
};

/** Give a slider a value as a drag does, within the page. A turn ends before the input event returns. */
const slide = (page, value, id = 'hue') => page.locator(`[data-testid=${id}]`).evaluate((input, value) => {
  input.value = value;
  input.dispatchEvent(new Event('input', { bubbles: true }));
}, String(value));

const press = (page, id) => page.locator(`[data-testid=${id}]`).click();

const look = page => page.evaluate(() => {
  const read = {};
  for (const node of document.querySelectorAll('[data-testid]')) {
    const { color, backgroundColor: ground } = getComputedStyle(node);
    read[node.dataset.testid] = { color, ground, text: node.value || node.textContent };
  }
  read.page = getComputedStyle(document.body).backgroundColor;
  return read;
});

const inks = { 295: 'oklch(0.25 0.03 295)', 120: 'oklch(0.25 0.03 120)' };
const pages = { 295: 'oklch(0.985 0.005 295)', 120: 'oklch(0.985 0.005 120)' };
const fills = { 295: 'oklch(0.54 0.21 295)', 120: 'oklch(0.54 0.11 120)' };
const FIXED = 'rgb(51, 102, 153)';

async function follows(browser, site, seed) {
  await open(browser, site, async page => {
    for (const hue of [295, 120]) {
      if (hue !== 295) await slide(page, hue);
      const read = await look(page);
      expect(read.page).toBe(pages[hue]);
      expect(read.row.ground).toBe(fills[hue]);
      expect(read.plain).toEqual({ color: inks[hue], ground: FIXED, text: 'Plain' });
      expect(read.hue.text).toBe(String(hue));
      expect(read.text.text).toBe(`Hue ${hue}`);
      // It has the value that `bg.page` has at the default.
      expect(read.literal.ground).toBe(pages[295]);
    }
  }, { seed });
}

test('a slider changes the page, its text and its fills, and no colour with an equal value', async () => {
  await inBrowsers(async browser => {
    for (const site of ['plain-false', 'plain-true']) await follows(browser, site);
    for (const seed of [
      // The tokens are on the root, above the element that has the value.
      swap('document.documentElement.style.setProperty', 'document.body.style.setProperty'),
      // The literal is taken for the token.
      swap('oklch(0.985 0.005 295)', 'oklch(0.985 0.005 var(--exact-dial-hue))'),
    ]) await expect(follows(browser, 'plain-false', seed)).rejects.toThrow('toBe');
  });
}, 120000);

/** The largest difference of a channel from the colour that the design's check computes, at every hue. */
const furthest = (browser, expected, seed) => open(browser, 'forms-false', page => page.evaluate(expected => {
  const slider = document.querySelector('[data-testid=hue]');
  const rows = expected.map((_, i) => document.querySelector(`[data-testid=form-${i}]`));
  const canvas = document.createElement('canvas');
  canvas.width = rows.length;
  canvas.height = 361;
  const ink = canvas.getContext('2d', { colorSpace: 'srgb', willReadFrequently: true });
  for (let hue = 0; hue <= 360; hue++) {
    slider.value = hue;
    slider.dispatchEvent(new Event('input', { bubbles: true }));
    rows.forEach((row, i) => {
      ink.fillStyle = getComputedStyle(row).backgroundColor;
      ink.fillRect(i, hue, 1, 1);
    });
  }
  const pixels = ink.getImageData(0, 0, rows.length, 361).data;
  let most = 0, compared = 0;
  expected.forEach((hues, i) => hues.forEach((want, hue) => {
    if (!want) return;
    compared++;
    want.forEach((channel, c) => { most = Math.max(most, Math.abs(pixels[(hue * rows.length + i) * 4 + c] - channel)); });
  }));
  return { most, compared };
}, expected), { seed });

test('each form has the colour the design was checked with, at every hue', async () => {
  const expected = await Bun.file(join(directory, 'forms.json')).json();
  const inGamut = expected.flat().filter(Boolean).length;
  expect(inGamut).toBeGreaterThan(361 * 4);
  await inBrowsers(async browser => {
    const { most, compared } = await furthest(browser, expected);
    expect(compared).toBe(inGamut);
    expect(most).toBeLessThanOrEqual(1);
    // The peak of the lobe is 5° further.
    expect((await furthest(browser, expected, swap('- 295) * 1deg', '- 300) * 1deg'))).most).toBeGreaterThan(1);
  });
}, 120000);

/** What the document's tree and attributes record while `act` runs. */
const changes = (page, act) => page.evaluate(({ id, value }) => {
  const seen = [];
  const note = list => { for (const r of list) seen.push([r.type, r.target.nodeName, r.attributeName].filter(Boolean).join(' ')); };
  const observer = new MutationObserver(note);
  observer.observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
  const node = document.querySelector(`[data-testid=${id}]`);
  if (value === undefined) node.click();
  else {
    node.value = value;
    node.dispatchEvent(new Event('input', { bubbles: true }));
  }
  note(observer.takeRecords());
  observer.disconnect();
  return seen;
}, act);

test('a step is one write of one style, and a turn that sets no new value writes none', async () => {
  await inBrowsers(async browser => {
    const step = seed => open(browser, 'forms-false', async page => {
      const wrote = [await changes(page, { id: 'hue', value: '120' }), await changes(page, { id: 'hue', value: '121' })];
      // The slider reflects the value it already shows.
      return wrote.map(list => list.filter(change => !change.startsWith('attributes INPUT')));
    }, { seed });
    const one = ['attributes HTML style'];
    expect(await step()).toEqual([one, one]);
    for (const write of ["document.body.classList.toggle('dial');", "for(const n of document.querySelectorAll('[data-testid^=form]'))n.style.opacity=v;"]) {
      const [first] = await step(swap('function writeDials(){', `function writeDials(){const v=Math.random();${write}`));
      expect(first).not.toEqual(one);
    }

    const refused = seed => open(browser, 'parts-false', async page => {
      const writes = {};
      await slide(page, 120);
      // `broken` sets 10 and then fails. `nothing` sets a value that is not a number.
      for (const id of ['broken', 'nothing']) writes[id] = await changes(page, { id });
      const { page: ground, text } = await look(page);
      return { writes, ground, text: text.text };
    }, { seed });
    const kept = { writes: { broken: [], nothing: [] }, ground: pages[120], text: 'Hue 120! 120' };
    expect(await refused()).toEqual(kept);
    // The page writes before the turn is accepted.
    const early = await refused(swap('applyWrite(i,v);d0', '{applyWrite(i,v);writeDials();}d0'));
    expect(early.writes.broken.length).toBeGreaterThan(0);
  });
}, 120000);

test('a value is kept on a step of the range, and a child, a function and an initial state read it', async () => {
  await inBrowsers(browser => open(browser, 'parts-false', async page => {
    expect((await look(page)).opened.text).toBe('296');
    // The action adds 0.4 to what the slider gives.
    for (const [value, want] of [[999, 360], [-50, 0], [40, 40], [40.1, 41]]) {
      await slide(page, value);
      const read = await look(page);
      expect(read.text.text).toBe(`Hue ${want}! ${want}`);
      expect(read['swatch-30'].text).toBe(`30 ${want}`);
    }
    await press(page, 'swatch-200');
    expect((await look(page)).page).toBe('oklch(0.985 0.005 200)');
  }));
}, 60000);

test('a mode, a scheme and a pinned subtree each show their own side of the formula', async () => {
  await inBrowsers(async browser => {
    for (const site of ['modes-false', 'modes-true']) for (const colorScheme of ['light', 'dark']) await open(browser, site, async page => {
      const calm = { light: 'oklch(0.54 0.1 200)', dark: 'oklch(0.8 0.1 200)' };
      const vivid = { light: 'oklch(0.6 0.2 200)', dark: 'oklch(0.7 0.2 260)' };
      await slide(page, 200);
      const grounds = async () => {
        const read = await look(page);
        return [read.row.ground, read['dark-row'].ground, read['pin-row'].ground];
      };
      expect(await grounds()).toEqual([calm[colorScheme], calm.dark, vivid[colorScheme]]);
      await press(page, 'vivid');
      expect(await grounds()).toEqual([vivid[colorScheme], vivid.dark, vivid[colorScheme]]);
      // The other dial has half steps, and moves only its own colours.
      await slide(page, 10.5, 'warm');
      expect(await grounds()).toEqual([vivid[colorScheme], vivid.dark, vivid[colorScheme]]);
      const read = await look(page);
      const ink = { light: 'rgb(17, 34, 51)', dark: 'oklch(0.8 0.1 10.5)' };
      expect([read.text.color, read['dark-text'].color]).toEqual([ink[colorScheme], ink.dark]);
    }, { options: { colorScheme } });
  });
}, 120000);

test('a page past its content, a page where nothing reads the dial, and the next route follow', async () => {
  const pixel = async page => {
    const { width, height } = page.viewportSize();
    const shot = await page.screenshot({ clip: { x: width - 4, y: height - 4, width: 1, height: 1 } });
    return page.evaluate(async data => {
      const canvas = new OffscreenCanvas(1, 1).getContext('2d');
      canvas.drawImage(await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob()), 0, 0);
      return [...canvas.getImageData(0, 0, 1, 1).data];
    }, shot.toString('base64'));
  };
  await inBrowsers(async browser => {
    for (const site of ['silent-false', 'silent-true']) await open(browser, site, async page => {
      const before = await pixel(page);
      await press(page, 'green');
      const read = await look(page);
      expect([read.page, read.row.ground]).toEqual([pages[120], fills[120]]);
      expect(await pixel(page)).not.toEqual(before);
    });
    for (const site of ['routed-false', 'routed-true']) await open(browser, site, async page => {
      await slide(page, 120);
      await press(page, 'about');
      const read = await look(page);
      expect([read.page, read.row.ground, read.text.color]).toEqual([pages[120], fills[120], inks[120]]);
    });
  });
}, 120000);

test('a turn that the browser refuses at its history entry writes no value, nor does the field it leaves', async () => {
  await inBrowsers(async browser => {
    for (const site of ['departing-false', 'departing-true']) for (const refuse of [true, false]) await open(browser, site, async page => {
      const leave = id => page.evaluate(({ id, refuse }) => {
        const written = [], set = CSSStyleDeclaration.prototype.setProperty, push = history.pushState;
        CSSStyleDeclaration.prototype.setProperty = function (name, value) {
          if (name.startsWith('--exact-dial-')) written.push(value);
          return set.call(this, name, value);
        };
        if (refuse) history.pushState = () => { throw new DOMException('Refused', 'SecurityError'); };
        document.querySelector(`[data-testid=${id}]`).click();
        CSSStyleDeclaration.prototype.setProperty = set;
        history.pushState = push;
        return { written, path: location.pathname, text: document.querySelector('[data-testid=text]').textContent };
      }, { id, refuse });
      if (refuse) expect(await leave('green')).toEqual({ written: [], path: '/', text: 'Hue 295' });
      // The field's blur sets 30.
      await page.locator('[data-testid=name]').focus();
      expect(await leave('about')).toEqual(refuse
        ? { written: [], path: '/', text: 'Hue 295' }
        : { written: [30], path: '/about', text: 'Hue 30' });
    });
  });
}, 60000);

test('two copies of an app on one page each keep a value', async () => {
  await inBrowsers(async browser => {
    for (const site of ['fragments', 'shadow', 'light']) await open(browser, site, async page => {
      const copies = () => page.evaluate(() => ['left', 'right'].map(id => {
        const host = document.getElementById(id);
        const row = (host.shadowRoot ?? host).querySelector('[data-testid=row]');
        return [row.textContent, getComputedStyle(row).backgroundColor];
      }));
      expect(await copies()).toEqual([['Hue 295', fills[295]], ['Hue 295', fills[295]]]);
      for (const [side, hue] of [['left', 120], ['right', 30]]) {
        await page.locator(`#${side} [data-testid=hue]`).evaluate((input, hue) => {
          input.value = hue;
          input.dispatchEvent(new Event('input', { bubbles: true }));
        }, String(hue));
      }
      expect(await copies()).toEqual([['Hue 120', fills[120]], ['Hue 30', 'oklch(0.54 0.11 30)']]);
      expect(await page.evaluate(() => document.documentElement.getAttribute('style'))).toBeNull();
    });
  });
}, 60000);
