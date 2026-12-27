import { expect, test } from 'bun:test';
import { join } from 'node:path';
import { readFileSync, writeFileSync } from 'node:fs';
import { withDelayedWebModule, withWebModule } from './support/browser.mjs';

test.each(['input', 'change', 'input change'])('a hidden file picker reports %s when the same file is chosen twice', async events => {
  const kinds = events.split(' ');
  await withDelayedWebModule('Files', `export const implementation = () => ({
    pickFiles: files => Array.from(files, f => ({ path: 'picked', name: f.name, type: f.type, size: f.size })),
    saveFile: (path, name) => (window.saved ??= []).push([path, name]),
  });`, `component App:
  state result = ""
  state shown = true
  action toggle:
    shown = !shown
  action pick:
    showPicker("files")
  action receive(kind: string, files: Picked[]):
    match first(files)
      case some(f)
        result = f.name + " " + f.type
        saveFile("files", f.path, kind + " " + f.name)
      case none
  view:
    column:
      button "Attach" press=pick
      button "Toggle picker" press=toggle
      if shown:
        input id="files" aria-label="Files" type="file" multiple=true display="none" ${kinds.map(k => `${k}=receive("${k}")`).join(' ')}
      text result
`, async (page, app) => {
    const html = readFileSync(join(app, 'site/index.html'), 'utf8');
    // A file path lets the browser compare choices. A buffer always fires both events.
    writeFileSync(join(app, 'memo.txt'), 'memo');
    async function pick(name) {
      const chooser = page.waitForEvent('filechooser');
      await page.getByRole('button', { name: 'Attach' }).click();
      await (await chooser).setFiles(join(app, name));
    }
    expect(html.includes('dataTransfer')).toBe(false);
    await pick('app.json');
    const toggle = page.getByRole('button', { name: 'Toggle picker' });
    await toggle.click();
    await page.locator('input[type=file]').waitFor({ state: 'detached' });
    await toggle.click();
    // Neither choice can depend on a timer running between them.
    await page.clock.install({ time: new Date(0) });
    await page.clock.pauseAt(new Date(10000));
    await pick('memo.txt');
    expect(await page.locator('#files').inputValue()).toBe('');
    await pick('memo.txt');
    await page.clock.resume();
    await page.waitForFunction(() => typeof window.loadProvider === 'function');
    await page.evaluate(() => window.loadProvider());
    await page.getByText('memo.txt text/plain').waitFor();
    const choice = kinds.map(kind => ['picked', `${kind} memo.txt`]);
    await page.waitForFunction(n => window.saved?.length === n, 2 * choice.length);
    expect(await page.evaluate(() => window.saved)).toEqual([...choice, ...choice]);
  });
}, 30000);

test('a web module can show a MediaSource and picked files through object URLs', async () => {
  await withWebModule('Preview', `export const implementation = () => ({
      stream() {
        const source = new MediaSource();
        source.addEventListener('sourceopen', () => window.streamOpened = true);
        return URL.createObjectURL(source);
      },
      pickFiles: files => Array.from(files, f => ({ path: URL.createObjectURL(f), name: f.name, type: f.type, size: f.size })),
    });`, `component App:
  resource clip = stream() as shape string
  state photo = ""
  state sound = ""
  action receive(files: Picked[]):
    match first(files)
      case some(file)
        if file.type == "image/svg+xml":
          photo = file.path
        else:
          sound = file.path
      case none
  view:
    column:
      input aria-label="Files" type="file" change=receive
      if photo != "":
        image photo alt="Photo"
      if sound != "":
        video src=sound
        audio src=sound controls=true
      elif current(clip):
        video src=clip
`, async page => {
    await page.waitForFunction(() => window.streamOpened);
    const pick = (name, mimeType, buffer) => page.getByLabel('Files').setInputFiles({ name, mimeType, buffer });
    await pick('photo.svg', 'image/svg+xml', Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"/>'));
    await page.waitForFunction(() => document.images[0]?.naturalWidth === 20);
    // One second of mono silence at 8,000 unsigned bytes per second.
    const wave = Buffer.alloc(8044, 128);
    wave.write('RIFF', 0);
    wave.writeUInt32LE(8036, 4);
    wave.write('WAVEfmt ', 8);
    wave.writeUInt32LE(16, 16);
    wave.writeUInt16LE(1, 20);
    wave.writeUInt16LE(1, 22);
    wave.writeUInt32LE(8000, 24);
    wave.writeUInt32LE(8000, 28);
    wave.writeUInt16LE(1, 32);
    wave.writeUInt16LE(8, 34);
    wave.write('data', 36);
    wave.writeUInt32LE(8000, 40);
    await pick('sound.wav', 'audio/wav', wave);
    await page.waitForFunction(() => document.querySelector('video')?.duration === 1 && document.querySelector('audio')?.duration === 1);
    expect(await page.locator('img,video,audio').evaluateAll(nodes => nodes.map(node => new URL(node.src).protocol))).toEqual(['blob:', 'blob:', 'blob:']);
  });
}, 30000);

test('a file drop reaches only the nearest mounted receiver when the picker loads', async () => {
  await withDelayedWebModule('Files', `export function implementation() {
    const files = new Map();
    window.picked = [];
    return {
      pickFiles: list => Array.from(list, f => {
        const path = 'doc:/' + (files.size + 1);
        files.set(path, f);
        window.picked.push(f.name);
        return { path, name: f.name, type: f.type, size: f.size };
      }),
      saveFile: (path, name) => (window.saved ??= []).push([files.get(path).name, files.get(path).size, name]),
    }
  }`, `component App:
  state result = ""
  state shown = true
  action toggle:
    shown = !shown
  action got(zone: string, e: DragEvent):
    let detail = zone + " " + e.files.map(f => f.path).join(",") + " " + e.types.join(",") + " " + e.offsetX.toString() + "," + e.offsetY.toString()
    result = detail + " " + e.clientX.toString() + "," + e.clientY.toString() + (e.shiftKey && !e.ctrlKey && e.altKey && !e.metaKey ? " shift-alt" : "")
    match first(e.files)
      case some(p)
        saveFile("files", p.path, "copy.txt")
      case none
  view:
    column:
      button "Toggle" height=44 press=toggle
      if shown:
        column padding=10 drop=got("outer"):
          column width=200 height=200 testId="zone" drop=got("inner")
      input type="file" aria-label="Upload"
      text result testId="result"
`, async (page, app) => {
    const html = readFileSync(join(app, 'site/index.html'), 'utf8');
    expect(html.includes('target.files')).toBe(false);
    const zone = page.getByTestId('zone');
    const client = await page.context().newCDPSession(page);
    async function drop(names) {
      const box = await zone.boundingBox();
      const x = box.x + 20, y = box.y + 30;
      const files = names.map(name => join(app, name));
      for (const path of files) writeFileSync(path, 'memo');
      for (const type of ['dragEnter', 'dragOver', 'drop']) {
        await client.send('Input.dispatchDragEvent', {
          type, x, y, modifiers: 9, data: { items: [], files, dragOperationsMask: 1 },
        });
      }
      return [x, y];
    }
    await drop(['retired.txt']);
    const toggle = page.getByRole('button', { name: 'Toggle' });
    await toggle.click();
    await zone.waitFor({ state: 'detached' });
    await toggle.click();
    await zone.evaluate(node => {
      for (const type of ['dragover', 'drop']) {
        node.addEventListener(type, e => { window[type] = e.defaultPrevented; }, { once: true });
      }
    });
    const point = await drop(['memo.txt', 'second.txt']);
    expect(await page.evaluate(() => [window.dragover, window.drop])).toEqual([true, true]);
    await page.waitForFunction(() => typeof window.loadProvider === 'function');
    await page.evaluate(() => window.loadProvider());
    await page.waitForFunction(() => window.saved);
    expect(await page.evaluate(() => [window.picked, window.saved])).toEqual([
      ['memo.txt', 'second.txt'], [['memo.txt', 4, 'copy.txt']],
    ]);
    expect(await page.getByTestId('result').textContent()).toBe(`inner doc:/1,doc:/2 Files 20,30 ${point} shift-alt`);
    expect(await zone.evaluate(node => {
      const transfer = new DataTransfer();
      transfer.setData('text/plain', 'a native text edit');
      return ['dragover', 'drop'].map(type =>
        node.dispatchEvent(new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: transfer })));
    })).toEqual([true, true]);
  });
}, 30000);

test('picked, pasted and dropped files wait for the app and reach only a mounted target', async () => {
  // The app answers each choice when the test says so, and calls an array method on what it is given.
  await withWebModule('Files', `export const implementation = () => ({
    pickFiles: files => new Promise((resolve, reject) => {
      window.answer = refusal => refusal ? reject(Error(refusal))
        : resolve(files.map(f => ({ path: f.name, name: f.name, type: f.type, size: f.size })));
    }),
  });`, `component App:
  state log = ""
  state over = false
  state shown = true
  action toggle:
    shown = !shown
  action enter:
    over = true
  action leave:
    over = false
  action picked(files: Picked[]):
    log = log + "picked " + files.map(f => f.name + "/" + f.type + "/" + f.size.toString()).join(",") + ";"
  action pasted(e: ClipboardEvent):
    log = log + "pasted " + e.files.map(f => f.name + "/" + f.type + "/" + f.size.toString()).join(",") + ";"
  action dropped(e: DragEvent):
    over = false
    log = log + "dropped " + e.files.map(f => f.name + "/" + f.type + "/" + f.size.toString()).join(",") + ";"
  view:
    column:
      button "Toggle" press=toggle
      text log testId="log"
      text (over ? "over" : "idle") testId="over"
      if shown:
        column testId="zone" dragenter=enter dragleave=leave drop=dropped:
          input type="file" multiple=true aria-label="Files" change=picked
          textarea aria-label="Note" paste=pasted
`, async page => {
    const errors = [];
    page.on('pageerror', error => errors.push(error.message));
    const names = ['b.txt', 'a.txt'];
    const transfer = (target, types) => target.evaluate((node, [names, types]) => {
      const data = new DataTransfer();
      for (const name of names) data.items.add(new File(['x'], name, { type: 'text/plain' }));
      for (const type of types) node.dispatchEvent(type === 'paste'
        ? new ClipboardEvent(type, { bubbles: true, cancelable: true, clipboardData: data })
        : new DragEvent(type, { bubbles: true, cancelable: true, dataTransfer: data }));
    }, [names, types]);
    const sources = {
      picked: () => page.getByLabel('Files').setInputFiles(names.map(name => ({ name, mimeType: 'text/plain', buffer: Buffer.from('x') }))),
      pasted: () => transfer(page.getByLabel('Note'), ['paste']),
      dropped: () => transfer(page.getByTestId('zone'), ['dragenter', 'dragover', 'drop']),
    };
    const choose = async source => {
      await page.evaluate(() => { window.answer = null; });
      await sources[source]();
      await page.waitForFunction(() => window.answer);
    };
    // The page runs its continuations of the answer before the next task.
    const answer = refusal => page.evaluate(async refusal => {
      window.answer(refusal);
      await new Promise(resolve => setTimeout(resolve));
    }, refusal);
    const text = id => page.getByTestId(id).textContent();
    let log = '';
    for (const source in sources) {
      await choose(source);
      expect(await text('log')).toBe(log);
      await answer();
      log += `${source} b.txt/text/plain/1,a.txt/text/plain/1;`;
      expect(await text('log')).toBe(log);
    }
    const toggle = page.getByRole('button', { name: 'Toggle' });
    for (const source in sources) {
      await choose(source);
      await toggle.click();
      await page.getByTestId('zone').waitFor({ state: 'detached' });
      await answer();
      await toggle.click();
      await page.getByTestId('zone').waitFor();
      expect(await text('log')).toBe(log);
    }
    expect(errors).toEqual([]);
    await choose('dropped');
    expect(await text('over')).toBe('over');
    await answer('no room');
    expect([await text('over'), await text('log')]).toEqual(['idle', log]);
    expect(errors).toEqual(['no room']);
  });
}, 30000);
