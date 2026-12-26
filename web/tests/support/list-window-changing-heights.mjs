import { expect, test } from 'bun:test';
import { rejectionMessage } from './differential.mjs';

/** Rows whose heights change keep the visible anchor, and stale extents are dropped. */
export function registerChangingHeights({
  withPage, measuredSeed, fill, frames, mounted, scroll, click, snapshot, sizes, pitch, height, engine,
}) {
  async function variableAnchor(page, port, mode, sizesToCheck = sizes, heldX = 120) {
    const rows = i => page.locator('[data-testid=row-' + i + ']');
    const total = () => page.locator('[data-testid=list]').evaluate(list => list.firstElementChild.offsetHeight);
    const position = () => snapshot(page, port, 7);
    const work = () => page.locator('[data-testid=list]').evaluate(list => list.windowRowWork ?? null);
    const samples = [];
    for (const size of sizesToCheck) {
      await fill(page, size);
      await scroll(page, port, 0);
      await frames(page);
      expect(await Promise.all([0,1,2].map(i => rows(i).evaluate(row => row.offsetHeight)))).toEqual([72,96,120]);
      await scroll(page, port, pitch * 7 + 12);
      await rows(7).waitFor();
      await frames(page);
      const before = await position();
      const baseline = await work();
      const started = performance.now();
      const positions = page.evaluate(port => new Promise(resolve => {
        const samples = [];
        const sample = () => {
          const node = document.querySelector('[data-testid=row-7]');
          const list = document.querySelector('[data-testid=list]');
          const origin = port === 'document' ? 0 : list.getBoundingClientRect().top;
          if (node) samples.push(node.getBoundingClientRect().top - origin);
          if (samples.length >= 8) resolve(samples);
          else requestAnimationFrame(sample);
        };
        requestAnimationFrame(sample);
      }), port);
      await click(page, 'change-height');
      const observed = await positions;
      expect(observed.filter(top => Math.abs(top - observed.at(-1)) > 1).length,
        'at most the first anchor frame differs from the settled one').toBeLessThanOrEqual(1);
      expect(Math.abs((await position()).top - before.top), 'the settled correction keeps its anchor').toBeLessThanOrEqual(1);
      expect((await mounted(page)).length).toBeLessThanOrEqual(Math.ceil(height / 72) + 4);
      const done = await work();
      if (mode === 'development') {
        expect(done.patches - baseline.patches, 'one accepted view and one measurement each patch at most a band').toBeLessThanOrEqual(2 * (Math.ceil(height / 72) + 4));
        const steps = 1 + Math.ceil(Math.log2(size + 1));
        const allowance = steps * (12 * (done.frames - baseline.frames)
          + done.positions - baseline.positions + done.measurements - baseline.measurements);
        expect(done.prefix - baseline.prefix, 'prefix work follows observed rows and band visits').toBeLessThanOrEqual(allowance);
        expect(done.reindexed - baseline.reindexed, 'one height edit leaves row identity positions alone').toBe(0);
      } else expect(done).toBeNull();
      samples.push({size, elapsedMs:performance.now() - started, frames:observed.length,
        position:before.top, patches:done && done.patches - baseline.patches,
        prefix:done && done.prefix - baseline.prefix, measured:done && done.measurements - baseline.measurements});

      const expanded = await total();
      await page.mouse.move(heldX, 200);
      await page.mouse.down();
      await click(page, 'change-height');
      await frames(page);
      expect(await total(), 'the rail keeps its height while pressed').toBeGreaterThanOrEqual(expanded);
      await page.mouse.move(1, 1);
      await page.mouse.up();
      try {
        await page.waitForFunction(extent => document.querySelector('[data-testid=list]')?.firstElementChild.offsetHeight === extent - 36, expanded, {timeout:2000});
      } catch (error) {
        if(error.name!=='TimeoutError')throw error;
        expect(await total(), 'the rail settles after pointer release').toBe(expanded - 36);
      }
    }
    console.log(JSON.stringify({port, mode, measured:samples}));
  }

  for (const port of ['document', 'element']) for (const mode of ['release', 'development']) {
    test(port + ' ' + mode + ' settles variable heights and defers extent shrink while pressed', () =>
      withPage(port, mode, page => variableAnchor(page, port, mode), '-variable'));
  }

  test('discarding prefix correction fails the visible-anchor acceptance', async () => {
    measuredSeed('element', 'release', 'moving-anchor', 'offset=windowOffset(state,key,offset-top)??offset;', '');
    expect(await rejectionMessage(withPage('element', 'release', page => variableAnchor(page, 'element', 'release', [24]),
      '-moving-anchor'))).toMatch(/anchor frame|settled correction/);
  });

  test('shrinking during a pointer gesture fails the same scrollbar acceptance', async () => {
    measuredSeed('element', 'release', 'shrinking-rail', 'if(!force&&total<before&&(state.scrolling||state.pressed))return;', '');
    expect(await rejectionMessage(withPage('element', 'release', page => variableAnchor(page, 'element', 'release', [24]),
      '-shrinking-rail'))).toMatch('the rail keeps its height while pressed');
  });

  if(engine==='webkit')test('a native link drag releases the same held extent',async()=>{
    measuredSeed('element','release','lost-drag-end',"'pointercancel','dragend'","'pointercancel'");
    const drag = page => variableAnchor(page,'element','release',[24],380);
    await withPage('element','release',drag,'-variable');
    expect(await rejectionMessage(withPage('element','release',drag,'-lost-drag-end')))
      .toMatch('the rail settles after pointer release');
  });
  test('walking retained measurements fails the separately counted prefix bound', async () => {
    const anchor = 'state.rowAt=y=>{';
    measuredSeed('element','development','prefix-walk',anchor,
      anchor + 'for(const row of rows)node.windowRowWork.prefix++;');
    expect(await rejectionMessage(withPage('element','development',
      page => variableAnchor(page,'element','development',[840]),'-prefix-walk'))).toMatch(
        'prefix work follows observed rows and band visits');
  });

  async function invalidateMeasuredRows(page, port, kind, size) {
    await fill(page,size);
    await scroll(page,port,0);
    await frames(page);
    const list = page.getByTestId('list');
    const railHeight = () => list.evaluate(node => node.firstElementChild.offsetHeight);
    const beforeResize = await railHeight();
    const first = page.getByTestId('row-0');
    await first.evaluate(node => { node.style.height = '312px'; });
    await page.waitForFunction(extent =>
      document.querySelector('[data-testid=list]').firstElementChild.offsetHeight > extent + 180,
    beforeResize, { timeout:2000 });
    await scroll(page,port,pitch * 12 + 240 + 12);
    await page.getByTestId('row-12').waitFor();
    await frames(page);
    expect(await first.count(), 'the old measurement is now offscreen').toBe(0);
    const before = await snapshot(page,port,12);
    const estimatedTotal = await railHeight();
    if (kind === 'width') {
      await page.setViewportSize({width:390,height});
    } else {
      await page.evaluate(async () => {
        const face = new FontFace('Window fixture','url(/window-fixture-font.ttf)');
        document.fonts.add(face);
        const loaded = await document.fonts.load('16px "Window fixture"');
        if (!loaded.includes(face)) throw Error('The fixture font did not load');
      });
    }
    await frames(page);
    expect(await railHeight(), 'invalidating layout drops stale offscreen extents').toBeLessThan(estimatedTotal - 150);
    expect(Math.abs((await snapshot(page,port,12)).top - before.top),
      'layout invalidation preserves the visible anchor').toBeLessThanOrEqual(1);
  }

  for (const kind of ['width','font']) for (const port of ['document','element']) for (const mode of ['release','development']) {
    test(port + ' ' + mode + ' invalidates offscreen extents after ' + kind, async () => {
      for (const size of sizes) {
        await withPage(port,mode,page => invalidateMeasuredRows(page,port,kind,size),'-variable');
      }
    });
  }

  for (const [kind,anchor] of [
    ['width', /if\((?:\(heights\.width\?\?next\)!==next|width!==undefined&&width!==next)\)reset\(\);/],
    ['font',"fonts.addEventListener('loading',settle,{signal});"],
  ]) test('retaining stale ' + kind + ' extents fails the invalidation acceptance',async () => {
    measuredSeed('element','release','stale-'+kind,anchor,'');
    expect(await rejectionMessage(withPage('element','release',
      page => invalidateMeasuredRows(page,'element',kind,24),'-stale-'+kind))).toMatch(
        'invalidating layout drops stale offscreen extents');
  });
}
