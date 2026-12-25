import {afterAll,beforeAll,expect,test} from 'bun:test';
import {mkdirSync,mkdtempSync,readFileSync,rmSync,writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {dirname,join,resolve} from 'node:path';
import {cdpBrowser,closePage,suiteBrowser} from '../../tools/browser/launch.mjs';
import {fixtureReady,webPublisher} from './support/browser.mjs';
const root=resolve(import.meta.dir,'../..');
let browser,server,temp,data,html,requests=0,sourcePage=true;
function replaceOnce(source,from,to){
  if(source.split(from).length!==2)throw Error(`event seed needs exactly one ${JSON.stringify(from)} hook`);
  return source.replace(from,to);
}
beforeAll(async()=>{
  temp=mkdtempSync(resolve(tmpdir(),'exact-events-'));
  const out=resolve(temp,'cases.json');
  const p=Bun.spawn(['cargo','test','-q','-p','exact-static-web','--test','events','events_browser_cases'],{cwd:root,env:{...process.env,EXACT_EVENTS_CASES:out},stdout:'inherit',stderr:'inherit'});
  expect(await p.exited).toBe(0);
  data=JSON.parse(readFileSync(out,'utf8'));
  expect(data.accepted_kinds).toBe(12);
  expect(data.awaited_kinds).toEqual(['navigate','submit']);
  const pages = new Map([['/toggle', data.toggle_html], ['/wheel', data.wheel_html]]);
  server=Bun.serve({hostname:'127.0.0.1',port:0,fetch(req){
    const {pathname} = new URL(req.url);
    if (pages.has(pathname)) return new Response(pages.get(pathname), {headers:{'content-type':'text/html'}});
    if(pathname==='/rows'){requests++;return Response.json([]);}
    return new Response(sourcePage?(expect(html).toContain('https://events.example'),html.replaceAll('https://events.example',server.url.origin)):html,{headers:{'content-type':'text/html'}});
  }});
  browser=await cdpBrowser();
},120000);
afterAll(async()=>{await browser?.close();server?.stop(true);if(temp)rmSync(temp,{recursive:true,force:true});});
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
async function openPage() {
  const {targetId, sessionId} = await browser.page();
  const call = (method, params) => browser.cdp.send(method, params, sessionId);
  const evaluate = async expression => {
    const {result, exceptionDetails} = await call('Runtime.evaluate', {expression, returnByValue:true, awaitPromise:true});
    if (exceptionDetails) throw Error(JSON.stringify(exceptionDetails));
    return result.value;
  };
  return {sessionId, call, evaluate, close: () => browser.cdp.send('Target.closeTarget', {targetId})};
}

async function compare(mutate=s=>s,active=false,retire=false){
  sourcePage=!active;const expectedRequests=active?0:1;html=mutate(active?data.active_html:data.html);requests=0;
  const {sessionId, call, evaluate, close} = await openPage();
  const errors=[];
  const listener=m=>{if(m.sessionId===sessionId&&m.method==='Runtime.exceptionThrown')errors.push(m.params.exceptionDetails);};
  browser.cdp.listeners.push(listener);
  const find=id=>`document.querySelector('[data-testid="${id}"]')`;
  const capture=()=>evaluate("document.querySelector('[data-testid=state]').textContent");
  const states=[];
  const keys=async(id,key,code)=>{await evaluate(`${find(id)}.focus()`);for(const type of ['keyDown','keyUp'])await call('Input.dispatchKeyEvent',{type,key,code,windowsVirtualKeyCode:key==='Enter'?13:key==='Escape'?27:9});};
  try{
    await call('Page.enable');await call('Runtime.enable');await call('Page.navigate',{url:server.url.href});
    for(let i=0;i<200&&!(requests===expectedRequests&&await evaluate("!!document.querySelector('[data-testid=focus]')?._eventAttached"));i++)await sleep(10);
    expect(requests).toBe(expectedRequests);
    states.push(await capture());
    await evaluate(`${find('press')}.click()`);states.push(await capture());
    if(!active){await evaluate(`${find('input')}.focus()`);await call('Input.insertText',{text:'typed'});states.push(await capture());}
    await evaluate(`${find('focus')}.focus()`);states.push(await capture());
    await evaluate(`${find('blur')}.focus();${find('blur')}.blur()`);states.push(await capture());
    await keys('key','Enter','Enter');states.push(await capture());
    await keys('keyup','Escape','Escape');states.push(await capture());
    await keys('keycapture','Tab','Tab');states.push(await capture());
    await evaluate(`${find('change')}.focus()`);await call('Input.insertText',{text:'committed'});await evaluate(`${find('change')}.blur()`);states.push(await capture());
    await evaluate(`${find('focusin')}.focus()`);states.push(await capture());
    await evaluate(`${find('focusout')}.focus();${find('focusout')}.blur()`);states.push(await capture());
    if(!active){await evaluate(`new Promise(done=>requestAnimationFrame(()=>{const n=${find('scroll')};n.scrollLeft=30;n.scrollTop=80;for(let i=0;i<3;i++)n.dispatchEvent(new Event('scroll'));requestAnimationFrame(()=>requestAnimationFrame(done));}))`);states.push(await capture());}
    expect(errors).toEqual([]);
    expect(requests).toBe(expectedRequests);
    expect(states).toEqual(active?data.active_states:data.states);
    if(retire){const result=await evaluate(`new Promise(done=>{const state=${find('state')},before=state.textContent;${find('scroll')}.dispatchEvent(new Event('scroll'));document.body.remove();requestAnimationFrame(()=>done({before,after:state.textContent}));})`);expect(result.after).toBe(result.before);}
    return states.length;
  }finally{browser.cdp.listeners.splice(browser.cdp.listeners.indexOf(listener),1);await close();}
}
test('page listeners and native frames match eleven runner inputs without injected timers',async()=>{
  expect(await compare()).toBe(12);
  console.info('events: 11 accepted kinds, 12 observations, one real source request, no exceptions');
},30000);
test('comparison refuses duplicate frames, canceled typing and a wrong key',async()=>{
  const seeds=[
    ['scroll more than once per frame','if(pending)return;',''],
    ['beforeinput cancels typing','n.oninput=e=>{','n.onbeforeinput=()=>false;n.oninput=e=>{'],
    ['wrong carried value','const p0=e.key;write(4,p0);','const p0="wrong";write(4,p0);'],
  ];
  for(const [name,from,to]of seeds){
    const seeded=replaceOnce(data.html,from,to);
    await expect(compare(()=>seeded),name).rejects.toThrow();
    console.info('events seed refused: '+name);
  }
},60000);
test('seed hooks refuse absent and duplicate anchors',()=>{
  expect(()=>replaceOnce('absent','hook','attached')).toThrow();
  expect(()=>replaceOnce('hook hook','hook','attached')).toThrow();
});

test('scalar activation listeners match the runner and reject a wrong key',async()=>{
  expect(await compare(s=>s,true)).toBe(10);
  const from='value:raw.key},stopPropagation:()=>raw.stopPropagation()};e.stopPropagation();s4=';
  await expect(compare(s=>replaceOnce(s,from,from.replace('raw.key','"wrong"')),true)).rejects.toThrow();
  console.info('events active: 9 inputs, 10 observations, zero requests; wrong key refused');
},30000);

test('queued frame drops after its mount is detached',async()=>{
  expect(await compare(s=>s,false,true)).toBe(12);
  await expect(compare(s=>replaceOnce(s,'r.isConnected&&',''),false,true)).rejects.toThrow();
  console.info('events seed refused: detached mount delivers a queued frame');
},30000);

test('a plain toggle button exposes each pressed state to Chrome', async () => {
  expect(data.toggle_html).toContain('aria-pressed="false"');
  const {call, evaluate, close} = await openPage();
  try {
    await call('Page.navigate', {url:new URL('/toggle', server.url).href});
    await fixtureReady({evaluate}, 'toggle button', "document.readyState === 'complete' && !!document.querySelector('button')");
    for (const [presses, expected] of ['false', 'true', 'false'].entries()) {
      if (presses) await evaluate("document.querySelector('button').click()");
      expect(await evaluate("document.querySelector('button').ariaPressed")).toBe(expected);
      const {nodes} = await call('Accessibility.getFullAXTree');
      const button = nodes.find(n => n.role?.value === 'button' && n.name?.value === 'Mute');
      expect(button?.properties.find(p => p.name === 'pressed')?.value.value).toBe(expected);
    }
  } finally {
    await close();
  }
}, 30000);

test('wheel actions preserve units and only a mounted, zoomed editor asks before leaving', async () => {
  const {sessionId, call, evaluate, close} = await openPage();
  try {
    await call('Page.enable');
    await call('Page.navigate', {url:new URL('/wheel', server.url).href});
    const point = await evaluate(`new Promise(resolve => {
      function ready() {
        const track = document.querySelector('[data-testid=track]');
        if (!track || document.readyState !== 'complete') return requestAnimationFrame(ready);
        const box = track.getBoundingClientRect();
        resolve({x: box.left + 32, y: box.top + 17});
      }
      ready();
    })`);
    const attempts = "document.querySelector('[data-testid=attempts]').textContent";
    const unload = () => evaluate(`(() => {
      const event = new Event('beforeunload', {cancelable:true});
      dispatchEvent(event);
      return [event.defaultPrevented, ${attempts}];
    })()`);
    expect(await unload()).toEqual([false, '1']);
    const send = async options => evaluate(`(() => {
      const event = new WheelEvent('wheel', {bubbles:true, cancelable:true, clientX:${point.x},
        clientY:${point.y}, deltaX:-0.5, deltaY:1.25, ...${JSON.stringify(options)}});
      document.querySelector('[data-testid=label]').dispatchEvent(event);
      return [event.defaultPrevented, document.querySelector('[data-testid=sample]').textContent,
        document.querySelector('[data-testid=zoom]').textContent];
    })()`);
    expect(await send({deltaMode:1, shiftKey:true, altKey:true})).toEqual(
      [false, '32 17 -0.5 1.25 1 true false true false changed false', '0 1']);
    expect(await send({deltaMode:2, ctrlKey:true})).toEqual(
      [true, '32 17 -0.5 1.25 2 false true false false changed false', '-32 2']);
    expect(await send({deltaMode:0, metaKey:true})).toEqual(
      [true, '32 17 -0.5 1.25 0 false false false true changed false', '-96 4']);
    // A refused turn rolls back its zoom and its request to consume the event.
    expect(await send({deltaY:0, ctrlKey:true})).toEqual(
      [false, '32 17 -0.5 1.25 0 false false false true changed false', '-96 4']);
    const scale = await evaluate('visualViewport.scale');
    await evaluate(`window.handledWheel = new Promise(resolve => {
      document.querySelector('[data-testid=track]').addEventListener('wheel',
        event => resolve([event.isTrusted, event.defaultPrevented]), {once:true});
    }); void 0`);
    await call('Input.dispatchMouseEvent', {type:'mouseWheel', ...point, modifiers:2, deltaX:0, deltaY:-60});
    expect(await evaluate('handledWheel')).toEqual([true, true]);
    expect(await evaluate("[scrollY, visualViewport.scale, document.querySelector('[data-testid=zoom]').textContent]"))
      .toEqual([0, scale, '-224 8']);
    await call('Input.dispatchMouseEvent', {type:'mouseWheel', ...point, deltaX:0, deltaY:60});
    await evaluate('new Promise(done => { function moved(){if(scrollY>0)done();else requestAnimationFrame(moved)}moved() })');
    expect(await evaluate("document.querySelector('[data-testid=zoom]').textContent")).toBe('-224 8');
    expect(await unload()).toEqual([true, '2']);

    // A real click gives Chrome the user activation it requires for the close prompt.
    const button = await evaluate(`(() => {
      const box = document.querySelector('button').getBoundingClientRect();
      return {x:box.left + box.width / 2, y:box.top + box.height / 2};
    })()`);
    for (const type of ['mousePressed','mouseReleased']) {
      await call('Input.dispatchMouseEvent', {type, ...button, button:'left', clickCount:1});
    }
    expect(await evaluate("document.querySelector('[data-testid=track]') === null")).toBe(true);
    const {result} = await call('Runtime.evaluate', {expression:'window'});
    const {listeners} = await call('DOMDebugger.getEventListeners', {objectId:result.objectId});
    await call('Runtime.releaseObject', {objectId:result.objectId});
    expect(listeners.filter(l => l.type === 'beforeunload')).toHaveLength(0);
    expect(await unload()).toEqual([false, '2']);
    await evaluate("document.querySelector('button').click()");
    const frame = () => evaluate('new Promise(resolve => requestAnimationFrame(resolve))');
    const outcome = await closePage({close:true}, {cdp:browser.cdp, sessionId, call, frame});
    expect(outcome.closed).toBe(false);
    expect(await evaluate(attempts)).toBe('3');
  } finally {
    await close();
  }
}, 15000);

const picture = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

/** Publishes the app for release and for development, and checks the page of each.
 * The check must refuse the release page with each seeded fault. */
async function published(contract, check, implementation, seeds = [], {module = 'modules/web/index.mjs', init} = {}) {
  const app = mkdtempSync(join(tmpdir(), 'exact-field-events-'));
  let chromium;
  try {
    const manifest = {app: {id: 'dev.example.events', name: 'Events'}, 
      web_live_markdown: true, web_styled_markdown: true};
    if (implementation) {
      mkdirSync(dirname(join(app, module)), {recursive: true});
      writeFileSync(join(app, module), implementation);
      manifest.modules = ['app-sources'];
    }
    writeFileSync(join(app, 'app.json'), JSON.stringify(manifest));
    writeFileSync(join(app, 'app.contract'), contract);
    writeFileSync(join(app, 'a.pdf'), 'x');
    chromium = await suiteBrowser();
    const sites = await Promise.all([[], ['--dev']].map(async flags => {
      const site = join(app, `site${flags}`);
      const build = Bun.spawn([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', app, '--out', site, ...flags],
        {stdout: 'pipe', stderr: 'pipe'});
      const output = await new Response(build.stdout).text() + await new Response(build.stderr).text();
      expect(await build.exited, output).toBe(0);
      return site;
    }));
    // The pages share one clipboard, so they take turns.
    const visit = async (site, seed) => {
      const context = await chromium.newContext({permissions: ['clipboard-read', 'clipboard-write']});
      const page = await context.newPage(), errors = [];
      page.setDefaultTimeout(seed ? 500 : 5000);
      page.on('pageerror', error => errors.push(String(error)));
      if (init) await page.addInitScript(init);
      await page.route('https://app.test/**', route => {
        const {pathname} = new URL(route.request().url());
        const path = join(site, pathname === '/' ? 'index.html' : pathname);
        if (!seed || pathname !== '/') return route.fulfill({path});
        return route.fulfill({contentType: 'text/html', body: replaceOnce(readFileSync(path, 'utf8'), ...seed)});
      });
      try {
        await page.goto('https://app.test/');
        await check(page, app, errors);
        expect(errors).toEqual([]);
      } finally { await context.close(); }
    };
    for (const site of sites) await visit(site);
    for (const seed of seeds) {
      expect(readFileSync(join(sites[0], 'index.html'), 'utf8').split(seed[0]), seed[0]).toHaveLength(2);
      expect(await visit(sites[0], seed).then(() => 'accepted', () => 'refused'), seed[0]).toBe('refused');
    }
  } finally {
    await chromium?.close();
    rmSync(app, {recursive: true, force: true});
  }
}

test('paste reaches the action before the field, and files stay out of the field', async () => {
  await published(`component App:
  state draft = ""
  state notes = "# Notes"
  state seen = ""
  state shut = false
  state shown = false
  action edit(value: string):
    draft = value
  action note(value: string):
    notes = value
  action pasted(field: string, e: ClipboardEvent):
    let html = match e.html { case some(h) => h, case none => "none" }
    seen = field + "|" + e.text + "|" + e.files.join(",") + "|" + html + "|" + (field == "plain" ? draft : notes)
    if e.text == "stop":
      preventDefault()
  action toggle:
    shut = !shut
  action open:
    shown = true
  view:
    column:
      textarea value=draft input=edit paste=pasted("plain") readonly=shut aria-label="Plain"
      if shown:
        textarea value=notes input=note paste=pasted("notes") markup="markdown" aria-label="Notes"
      button "Open" press=open
      button "Shut" press=toggle
      text seen testId="seen"
`, async page => {
    const seen = page.getByTestId('seen');
    const saw = text => page.waitForFunction(text => document.querySelector('[data-testid=seen]').textContent === text, text);
    const paste = async (field, items) => {
      await field.focus();
      await page.evaluate(items => navigator.clipboard.write([new ClipboardItem(Object.fromEntries(
        Object.entries(items).map(([type, value]) => [type, type === 'image/png'
          ? fetch(value).then(reply => reply.blob()) : new Blob([value], {type})])))]), items);
      await page.keyboard.press('ControlOrMeta+v');
    };
    // Sends what a file manager or an office app copies, which a page cannot put on the clipboard.
    const copied = (field, names, data) => field.evaluate((node, [names, data]) => {
      const clipboardData = new DataTransfer();
      for (const name of names) clipboardData.items.add(new File(['x'], name));
      for (const type in data) clipboardData.setData(type, data[type]);
      const event = new ClipboardEvent('paste', {clipboardData, bubbles: true, cancelable: true});
      node.dispatchEvent(event);
      return event.defaultPrevented;
    }, [names, data]);
    const plain = page.getByRole('textbox', {name: 'Plain'}), notes = page.getByRole('textbox', {name: 'Notes'});
    const value = field => field.evaluate(node => node.value);
    // The server's page holds a native field. One that opens later is the styled editor.
    await page.getByRole('button', {name: 'Open'}).click();
    expect(await notes.evaluate(node => node.contentEditable)).toBe('plaintext-only');
    for (const [name, field, first] of [['plain', plain, ''], ['notes', notes, '# Notes']]) {
      await field.focus();
      await page.keyboard.press('ControlOrMeta+End');
      await paste(field, {'text/plain': 'one'});
      await saw(`${name}|one||none|${first}`);
      const now = first + 'one';
      await page.waitForFunction(([label, now]) => document.querySelector(`[aria-label=${label}]`).value === now,
        [name === 'plain' ? 'Plain' : 'Notes', now]);
      await paste(field, {'text/plain': 'stop'});
      await saw(`${name}|stop||none|${now}`);
      expect(await value(field)).toBe(now);
      await paste(field, {'image/png': picture});
      await saw(`${name}||picked:image.png|none|${now}`);
      expect(await copied(field, ['a.pdf', 'b.png'], {'text/plain': 'a.pdf\nb.png'})).toBe(true);
      await seen.filter({hasText: 'picked:a.pdf,picked:b.png'}).waitFor();
      expect(await value(field)).toBe(now);
      // An office app adds a picture of the copied text. The text is what the person copied.
      await copied(field, ['image.png'], {'text/plain': 'cell', 'text/html': '<td>cell</td>'});
      expect(await seen.textContent()).toBe(`${name}|cell||<td>cell</td>|${now}`);
      await copied(field, ['image.png', 'c.png'], {'text/plain': 'cell'});
      await seen.filter({hasText: 'picked:image.png,picked:c.png'}).waitFor();
      await copied(field, ['image.png'], {'text/plain': 'https://a.test/i', 'text/html': '<img src="https://a.test/i">'});
      await seen.filter({hasText: `${name}|https://a.test/i|picked:image.png|`}).waitFor();
    }
    await page.getByRole('button', {name: 'Shut'}).click();
    const before = await seen.textContent();
    await paste(plain, {'text/plain': 'late'});
    expect([await seen.textContent(), await value(plain)]).toEqual([before, 'one']);
  }, `export const implementation = () => ({
    pickFiles: files => files.map(f => ({path: 'picked:' + f.name, name: f.name, type: f.type, size: f.size})),
  });`, [
    ['stopPropagation() {},});}, true);', 'stopPropagation() {},});});'],
    ['if (files.length) e.preventDefault();', ''],
    ['drawn ? [] : ', ''],
    ['data.files.length === 1 && ', ''],
    ['n.readOnly || ', ''],
  ]);
}, 60000);

test('a file drag enters and leaves each drop target once, and a drop leaves only the others', async () => {
  await published(`component App:
  state log = ""
  state over = false
  action enter(zone: string, e: DragEvent):
    log = log + "+" + zone + (zone == "inner" ? "@" + e.offsetX.toString() + "," + e.offsetY.toString() + (e.types.includes("Files") ? "F" : "") + e.files.length.toString() : "")
    over = true
  action leave(zone: string):
    log = log + "-" + zone
    over = false
  action receive(zone: string, e: DragEvent):
    log = log + "!" + zone + e.files.join(",")
  action clear:
    log = ""
  view:
    column gap=20:
      column testId="outer" padding=20 width=300 dragenter=enter("outer") dragleave=leave("outer"):
        box height=30 testId="edge"
        column testId="inner" height=200 dragenter=enter("inner") dragleave=leave("inner") drop=receive("inner"):
          if over:
            text "Drop it here"
          else:
            text "Waiting"
          box height=60 testId="child"
      text log testId="log"
      button "Clear" press=clear
`, async (top, app) => {
    // Leaving the frame leaves the page, which the browser reports as it does at a window's edge.
    await top.route('https://app.test/frame', route => route.fulfill({contentType: 'text/html', body:
      '<p data-testid="outside">Outside</p><iframe src="/" width="600" height="400"></iframe>'}));
    await top.goto('https://app.test/frame');
    const page = top.frames()[1];
    await page.getByTestId('edge').waitFor();
    const client = await top.context().newCDPSession(top);
    const file = join(app, 'a.pdf');
    const drag = async (type, id, x, y, data = {items: [], files: [file]}) => {
      const box = await (id === 'outside' ? top : page).getByTestId(id).boundingBox();
      await client.send('Input.dispatchDragEvent',
        {type, x: box.x + x, y: box.y + y, data: {dragOperationsMask: 1, ...data}});
    };
    const logged = async pattern => {
      await page.waitForFunction(pattern => new RegExp(`^${pattern}$`).test(
        document.querySelector('[data-testid=log]').textContent), pattern);
      await page.getByRole('button', {name: 'Clear'}).click();
    };
    // The outer element has no drop of its own, so its edge takes no files.
    await drag('dragEnter', 'edge', 5, 5);
    await drag('dragOver', 'edge', 6, 6);
    await logged('');
    await drag('dragOver', 'inner', 30, 8);
    await drag('dragOver', 'inner', 31, 8);
    await drag('dragOver', 'child', 20, 20);
    await drag('dragOver', 'child', 25, 25);
    await drag('dragOver', 'inner', 12, 150);
    await logged('\\+outer\\+inner@30,8F0');
    await drag('dragOver', 'edge', 5, 5);
    await logged('-inner-outer');
    // `enter` replaces the text under the pointer, so the browser leaves a detached element.
    for (const id of ['child', 'inner']) {
      await drag('dragOver', id, 5, 5);
      await page.getByText('Drop it here').waitFor();
      await drag('dragOver', 'outside', 5, 5);
      await logged(String.raw`\+outer\+inner@\S+F0-inner-outer`);
    }
    await drag('dragOver', 'edge', 5, 5);
    await drag('dragOver', 'child', 5, 5);
    await drag('drop', 'child', 5, 5);
    await logged(String.raw`\+outer\+inner@\S+F0-outer!innerpicked:a\.pdf`);
    const text = {items: [{mimeType: 'text/plain', data: 'words'}], files: []};
    await drag('dragEnter', 'child', 5, 5, text);
    await drag('dragOver', 'inner', 12, 150, text);
    await logged('');
  }, `export const implementation = () => ({
    pickFiles: files => files.map(f => ({path: 'picked:' + f.name, name: f.name, type: f.type, size: f.size})),
  });`, [
    ['if (e.target === dragAt) ', ''],
    ["e.target.addEventListener('dragleave', dragLeft);", "r.addEventListener('dragleave', dragLeft, true);"],
    ['n !== taker && ', ''],
    ['drops ? path : []', 'path'],
    ["if (!e.dataTransfer?.types.includes('Files')) return;", ''],
  ]);
}, 60000);

test('a drop that the app cannot take leaves its target', async () => {
  await published(`component App:
  state over = false
  state taken = 0
  action enter:
    over = true
  action leave:
    over = false
  action receive(e: DragEvent):
    over = false
    taken = e.files.length
  action pasted(e: ClipboardEvent):
    taken = e.files.length
  view:
    column testId="zone" height=100 dragenter=enter dragleave=leave drop=receive:
      text (over ? "Drop it here" : \`Received \${taken}\`) testId="state"
      textarea dragleave=leave paste=pasted aria-label="Note"
`, async (page, app, errors) => {
    const client = await page.context().newCDPSession(page);
    const data = {items: [], files: [join(app, 'a.pdf')], dragOperationsMask: 1};
    const {x, y} = await page.getByTestId('zone').boundingBox();
    const failed = async (...reasons) => {
      for (const reason of reasons) {
        while (!errors.some(error => error.includes(reason))) await page.waitForEvent('pageerror');
      }
      errors.splice(0);
    };
    const drag = async type => client.send('Input.dispatchDragEvent', {type, x: x + 5, y: y + 5, data});
    const refused = async (...reasons) => {
      for (const type of ['dragEnter', 'dragOver']) await drag(type);
      await page.getByText('Drop it here').waitFor();
      await drag('drop');
      await failed(...reasons);
      await page.getByText('Received 0').waitFor();
    };
    await refused('too many files');
    await refused('late', 'pickFiles must return an array');
    // A paste that fails says nothing about a drag.
    for (const type of ['dragEnter', 'dragOver']) await drag(type);
    await page.getByText('Drop it here').waitFor();
    await page.getByRole('textbox').evaluate(node => {
      const clipboardData = new DataTransfer();
      clipboardData.items.add(new File(['x'], 'a.pdf'));
      node.dispatchEvent(new ClipboardEvent('paste', {clipboardData, cancelable: true}));
    });
    await failed('no paste');
    expect(await page.getByTestId('state').textContent()).toBe('Drop it here');
    await page.route('**/exact-modules.*', route => route.abort());
    await page.reload();
    await failed('Failed to fetch');
    await refused('Failed to fetch');
  }, `let calls = 0;
export const implementation = () => ({pickFiles() {
  if (++calls === 2) return Promise.reject(Error('late'));
  throw Error(calls === 1 ? 'too many files' : 'no paste');
}});`, [
    ['data.target._drag?.dragleave?.(data);', ''],
    ["if (!Array.isArray(dropped.picked)) throw Error('pickFiles must return an array');", ''],
    ['return function (event) { return (event.files.length ? take : handler).call(this, event); };',
      'return function (event) { return take.call(this, event).catch(error => {event.target._drag.dragleave(event); throw error;}); };'],
  ]);
}, 60000);

for (const takes of [true, false]) {
  test(`a person ${takes ? 'shares a file that the app holds' : 'saves the file where the browser shares none'}`, async () => {
    await published(`type Page = { canShareFiles: bool }
component App:
  resource page = exactPage() as shape Page
  state report = "app:/data/7"
  action send:
    if page.canShareFiles:
      share(title="Report", files=[report])
    else:
      saveFile("report", report, "Report.pdf")
  view:
    button (page.canShareFiles ? "Share" : "Download") press=send
`, async page => {
      await page.getByRole('button', {name: takes ? 'Share' : 'Download'}).click();
      await page.waitForFunction(() => window.shared ?? window.saved);
      expect(await page.evaluate(() => ({shared: window.shared, saved: window.saved}))).toEqual(takes
        ? {shared: [true, 'Report', 'Report.pdf', 'application/pdf', '%PDF-']} : {saved: [5, 'Report.pdf']});
    }, `const held = new Map([["app:/data/7", new File(["%PDF-"], "Report.pdf", { type: "application/pdf" })]])

export function shareFiles(paths: string[]) {
  return paths.map(path => held.get(path))
}
export function saveFile(path: string, name: string) {
  Object.assign(window, { saved: [held.get(path)?.size, name] })
}
`, [], {module: 'app.ts',
      // No headless browser has a share sheet, so this one records what would open it.
      init: `
        navigator.canShare = data => ${takes} && data.files.every(file => file instanceof File);
        navigator.share = async data => {
          const [file] = data.files;
          window.shared = [navigator.userActivation.isActive, data.title, file.name, file.type, await file.text()];
        };`});
  }, 30000);
}

test('beforeinput reaches the action before the field, which can cancel the edit', async () => {
  await published(`atom mention prefix="@"
component App:
  state draft = ""
  state notes = ""
  state tagged = ""
  state faces: AtomFace[] = []
  state seen = ""
  state shown = false
  action open:
    shown = true
  action edit(value: string):
    draft = value
  action note(value: string):
    notes = value
  action tag(value: string):
    tagged = value
  action before(e: InputEvent):
    seen = e.inputType + "|" + (match e.data { case some(d) => d, case none => "none" }) + "|" + e.value + "|" + e.selectionStart.toString()
    if e.inputType == "historyUndo" || e.inputType == "historyRedo" || e.data == some("#") || e.data == some("no") || e.inputType == "deleteByCut" && e.value == "keep":
      preventDefault()
  view:
    column:
      textarea value=draft input=edit beforeinput=before aria-label="Plain"
      if shown:
        textarea value=notes input=note beforeinput=before markup="markdown" aria-label="Notes"
      textarea value=tagged input=tag beforeinput=before atoms="mention" atomFaces=faces aria-label="Tags"
      button "Open" press=open
      text seen testId="seen"
`, async page => {
    const client = await page.context().newCDPSession(page);
    const shows = (label, value, seen) => page.waitForFunction(([label, value, seen]) =>
      document.querySelector(`[aria-label=${label}]`).value === value
      && document.querySelector('[data-testid=seen]').textContent === seen, [label, value, seen]);
    await page.getByRole('button', {name: 'Open'}).click();
    for (const label of ['Plain', 'Notes']) {
      const field = page.getByRole('textbox', {name: label});
      // The editor of Notes answers its own Undo, Redo and paste.
      const styled = label === 'Notes';
      expect(await field.evaluate(node => node.contentEditable === 'plaintext-only')).toBe(styled);
      await field.focus();
      await page.keyboard.type('ab');
      await shows(label, 'ab', 'insertText|b|a|1');
      await page.keyboard.type('#');
      await shows(label, 'ab', 'insertText|#|ab|2');
      for (const keys of ['ControlOrMeta+z', 'ControlOrMeta+Shift+z']) {
        // A browser proposes Redo only after an Undo.
        if (keys.includes('Shift') && !styled) continue;
        await page.keyboard.press(keys);
        await shows(label, 'ab', `history${keys.includes('Shift') ? 'Redo' : 'Undo'}|none|ab|2`);
      }
      for (const [text, value] of [['no', 'ab'], ['cd', 'abcd']]) {
        await page.evaluate(text => navigator.clipboard.writeText(text), text);
        await page.keyboard.press('ControlOrMeta+v');
        await shows(label, value, `insertFromPaste|${text}|ab|2`);
      }
      // The Edit menu runs this command of the browser. The key itself has no meaning.
      await field.press('End');
      await page.keyboard.type('e');
      await shows(label, 'abcde', 'insertText|e|abcd|4');
      if (!styled) {
        await client.send('Input.dispatchKeyEvent', {type: 'rawKeyDown', key: 'F20', commands: ['undo']});
        await shows(label, 'abcde', 'historyUndo|none|abcde|5');
      }
    }
    // The editor of a field with atoms also cuts by itself.
    const tags = page.getByRole('textbox', {name: 'Tags'});
    await tags.focus();
    for (const [text, value, left] of [['keep', 'keep', 'keep'], ['s', 'keeps', '']]) {
      await page.keyboard.press('End');
      await page.keyboard.type(text);
      await page.keyboard.press('ControlOrMeta+a');
      await page.keyboard.press('ControlOrMeta+x');
      await shows('Tags', left, `deleteByCut|none|${value}|0`);
    }
  }, undefined, [
    ['raw.preventDefault()', '0'],
    ['stopPropagation(){}}),true);', 'stopPropagation(){}}));'],
    ["if(type==='insertFromPaste'&&!propose(type,data))return;", ''],
    ["propose('deleteByCut')&&", ''],
    ["propose(k==='z'&&!e.shiftKey?'historyUndo':'historyRedo')", "history(k==='z'&&!e.shiftKey)"],
  ]);
}, 60000);
