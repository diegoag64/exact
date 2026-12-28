// LLP 1172.009 E8: a root state that says `restore` belongs to one tab. A reload keeps it.
import {afterAll, beforeAll, expect, test} from 'bun:test';
import {mkdirSync, mkdtempSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const source=`component App:
  state selection = "" restore
  state open = false restore
  state note: string? = none restore
  state marks = [1, 2] restore
  state units = "C" persist
  action choose(name: string):
    selection = name
    open = true
    note = some(name)
    marks = [3]
  action long:
    selection = "${'é'.repeat(8192)}"
  action warm:
    units = "F"
  view:
    column:
      text(\`\${selection.slice(0, 1)} \${open} \${note ?? "none"} \${marks.join(",")}\`, testId="kept")
      text(units, testId="units")
      button "A" press=choose("A")
      button "B" press=choose("B")
      button "Long" press=long
      button "Warm" press=warm
`;
// The guard of the second app sends a tab that hears of a sign-out to the login page.
const routed=(guard,out)=>`routes nav:
  tab home "/"${guard}
  tab login "/login"
component App:
  state token = "" persist
  state selection = "" restore
  action enter:
    token = "ann"
    nav = go(nav, "/")
  action choose:
    selection = "A"
  action leave:
    token = ""
    nav = reset(nav, "${out}")
  view:
    column:
      button "Enter" press=enter
      button "Choose" press=choose
      button "Leave" press=leave
      text(token, testId="token")
      text(selection, testId="kept")
`;
// The server knows the person by a cookie, so the other tab learns of the sign-out only from `reset`.
const session=`type Me = { signedIn: bool }
routes nav:
  home "/"
    when me.signedIn else redirect login
  login "/login"
source getMe() -> Me:
  origin serving
  url "/me"
component App:
  state selection = "" restore
  resource me = getMe() as shape Me else empty()
  action choose:
    selection = "A"
  action leave:
    nav = reset(nav, "/login")
  view:
    column:
      button "Choose" press=choose
      button "Leave" press=leave
      text(selection, testId="kept")
`;
const key='exact:persist:v1:dev.exact.tabs:selection';
const servers={};
let root,browser,signedIn=true,edit=html=>html;
beforeAll(async()=>{
  root=mkdtempSync(join(tmpdir(),'exact-restore-'));
  servers.release=publish('release',source);
  servers.development=publish('development',source,['--dev']);
  servers.plain=publish('plain',routed('','/'));
  // Development has every route operation, also those that the source does not call.
  servers.unreset=publish('unreset',routed('','/').replace('reset(','go('),['--dev']);
  // A blur can arrive while the page is patched, so its turns wait for the patch.
  servers.blurs=publish('blurs',routed('','/').replace('    column:\n','    column:\n      input value=token blur=enter aria-label="Token"\n'));
  const guarded=routed('\n    when token != "" else redirect login','/login');
  servers.guarded=publish('guarded',guarded);
  // Without tabs, a login page has no refused page under it and stays where it is.
  servers.pages=publish('pages',guarded.replaceAll('  tab ','  '));
  servers.session=publish('session',session);
  browser=await suiteBrowser();
},120000);
afterAll(async()=>{
  await browser?.close();
  for(const server of Object.values(servers))server.stop(true);
  if(root)rmSync(root,{recursive:true,force:true});
});

function publish(name,source,flags=[]){
  const app=join(root,name),out=app+'-site';
  mkdirSync(app);
  writeFileSync(join(app,'app.json'),JSON.stringify({name:'Tabs',app:{id:'dev.exact.tabs',name:'Tabs'}}));
  writeFileSync(join(app,'app.contract'),source);
  const built=Bun.spawnSync([webPublisher(process.env.EXACT_WEB_PUBLISHER),'--static-web','build',app,'--out',out,'--json',...flags]);
  expect(built.exitCode,built.stdout.toString().slice(0,1300)).toBe(0);
  writeFileSync(out+'.json',built.stdout);
  const serve=staticPublication(out);
  return Bun.serve({hostname:'127.0.0.1',port:0,fetch:async request=>{
    const {pathname}=new URL(request.url);
    if(pathname==='/elsewhere')return new Response('<p>Elsewhere',{headers:{'Content-Type':'text/html'}});
    if(pathname==='/me')return Response.json({signedIn});
    const {body}=(await serve(pathname)).found;
    if(/\.m?js$/.test(pathname))return new Response(body,{headers:{'Content-Type':'text/javascript'}});
    return new Response(edit(Buffer.from(body).toString()),{headers:{'Content-Type':'text/html; charset=utf-8'}});
  }});
}
const press=(page,name)=>page.getByRole('button',{name,exact:true}).click();
const read=(page,id='kept')=>page.getByTestId(id).textContent();
const shows=(page,text,id='kept')=>page.waitForFunction(([id,text])=>document.querySelector(`[data-testid="${id}"]`)?.textContent===text,[id,text]);
const stored=(page,store)=>page.evaluate(store=>Object.keys(globalThis[store]).filter(k=>k.startsWith('exact:persist:')),store);

/** Runs `body` with a function that opens a new tab of the same browser session. */
async function tabs(server,body,within=browser){
  const context=await within.newContext(),errors=[];
  try{
    await body(async()=>{
      const page=await context.newPage();
      page.setDefaultTimeout(5000);
      page.on('pageerror',error=>errors.push(error.message));
      // The text of each frame, read just before the browser paints it.
      await page.addInitScript(()=>{
        const frames=window.frames_=[];
        requestAnimationFrame(function each(){
          const node=document.querySelector('[data-testid=kept]');
          if(node)frames.push(node.textContent);
          if(frames.length<5)requestAnimationFrame(each);
        });
      });
      await page.goto(server.url.href);
      return page;
    });
    expect(errors).toEqual([]);
  }finally{await context.close();}
}
/** What two tabs show after each chose its own value and loaded again. */
async function chosenInTwo(server){
  let shown;
  await tabs(server,async open=>{
    const [a,b]=[await open(),await open()];
    await press(a,'A');
    await press(b,'B');
    for(const page of [a,b])await page.reload();
    shown=[await read(a),await read(b)];
  });
  return shown;
}

for(const name of ['release','development']){
  test(`${name}: each tab keeps its own choice through a reload`,async()=>{
    expect(await chosenInTwo(servers[name])).toEqual(['A true A 3','B true B 3']);
  });

  test(`${name}: a new tab starts from the declared values and stores nothing`,()=>tabs(servers[name],async open=>{
    const first=await open();
    await press(first,'A');
    const page=await open();
    expect(await read(page)).toBe(' false none 1,2');
    // Saving another state writes none of the untouched ones.
    await press(page,'Warm');
    await shows(page,'F','units');
    expect(await stored(page,'sessionStorage')).toEqual([]);
    expect(await stored(page,'localStorage')).toEqual(['exact:persist:v1:dev.exact.tabs:units']);
  }));

  test(`${name}: every frame after a reload has the kept value`,()=>tabs(servers[name],async open=>{
    const page=await open();
    await press(page,'A');
    await page.reload();
    await page.waitForFunction(()=>frames_.length>=5);
    expect(await page.evaluate(()=>frames_)).toEqual(Array(5).fill('A true A 3'));
  }));
}

test('the check of two tabs refuses a page that keeps the values for all of them',async()=>{
  const before=edit;
  edit=html=>html.replaceAll('sessionStorage','localStorage');
  try{expect(await chosenInTwo(servers.release)).toEqual(['B true B 3','B true B 3']);}
  finally{edit=before;}
});

test('every frame after Back from another page has the kept value',()=>tabs(servers.release,async open=>{
  const page=await open();
  await press(page,'A');
  await page.goto(new URL('/elsewhere',page.url()).href);
  await page.goBack();
  await page.waitForFunction(()=>window.frames_?.length>=5);
  expect(await page.evaluate(()=>frames_)).toEqual(Array(5).fill('A true A 3'));
}));

test('a value over 16 KiB or of another type is not kept, and the console names the key',()=>tabs(servers.release,async open=>{
  const page=await open(),said=[];
  page.on('console',message=>said.push(message.text()));
  await press(page,'A');
  await press(page,'Long');
  await shows(page,'é true A 3');
  expect(said).toEqual([`${key} was not saved. The next start reads the last saved value. Keep its JSON within 16 KiB.`]);
  await page.reload();
  expect(await read(page)).toBe('A true A 3');
  await page.evaluate(key=>sessionStorage.setItem(key,'7'),key);
  await page.reload();
  expect(await read(page)).toBe(' true A 3');
  expect(said.at(-1)).toStartWith(`${key} was not read`);
}));

test('a write that the browser refuses leaves the value on the screen',()=>tabs(servers.release,async open=>{
  const page=await open(),said=[];
  page.on('console',message=>said.push(message.text()));
  await page.evaluate(()=>{Storage.prototype.setItem=()=>{throw new DOMException('Full','QuotaExceededError');};});
  await press(page,'A');
  await shows(page,'A true A 3');
  expect(said.some(text=>text.startsWith(`${key} was not saved.`)),said.join('\n')).toBe(true);
}));

for(const name of ['plain','guarded'])test(`${name}: a sign-out clears the value here and for a tab that missed it`,()=>tabs(servers[name],async open=>{
  const [here,away]=[await open(),await open()];
  await press(here,'Enter');
  for(const page of [here,away]){
    await shows(page,'ann','token');
    await press(page,'Choose');
    await shows(page,'A');
  }
  const url=away.url();
  await away.goto(new URL('/elsewhere',url).href);
  await press(here,'Leave');
  await shows(here,'','token');
  expect(await read(here)).toBe('');
  await here.reload();
  expect(await read(here)).toBe('');
  await away.goto(url);
  await shows(away,'');
}));

for(const [name,path] of [['plain','/'],['guarded','/'],['pages','/login']])
  test(`${name}: a sign-out clears the value of another tab open at ${path}, which then keeps a new one`,()=>tabs(servers[name],async open=>{
    const [here,other]=[await open(),await open()];
    await press(here,'Enter');
    await shows(other,'ann','token');
    await other.goto(new URL(path,other.url()).href);
    await press(other,'Choose');
    await shows(other,'A');
    await press(here,'Leave');
    await shows(other,'');
    await press(other,'Choose');
    await shows(other,'A');
    await other.reload();
    expect(await read(other)).toBe('A');
  }));

test('a sign-out clears the value of a page that Back brings to life again',async()=>{
  const kept=await suiteBrowser('chromium',{needs:['bfcache'],ignoreDefaultArgs:['--disable-back-forward-cache']});
  try{
    await tabs(servers.plain,async open=>{
      const [here,away]=[await open(),await open()];
      // Chromium hands such a page the events that it missed. Safari and Firefox do not.
      await away.addInitScript(()=>{
        addEventListener('pagehide',()=>{window.left=true;});
        addEventListener('storage',event=>{if(window.left)event.stopImmediatePropagation();});
      });
      await away.reload();
      await press(away,'Choose');
      await shows(away,'A');
      await away.goto(new URL('/elsewhere',away.url()).href);
      await press(here,'Leave');
      await away.goBack({waitUntil:'commit'});
      await shows(away,'');
      expect(await away.evaluate(()=>window.left)).toBe(true);
    },kept);
  }finally{await kept.close();}
},20000);

test('a sign-out that only the server records clears the value of another open tab',()=>tabs(servers.session,async open=>{
  const [here,other]=[await open(),await open()];
  await press(other,'Choose');
  await shows(other,'A');
  signedIn=false;
  await press(here,'Leave');
  await shows(other,'');
}));

test('development: a routed app that never calls reset takes turns and keeps the value',()=>tabs(servers.unreset,async open=>{
  const page=await open();
  await press(page,'Choose');
  await shows(page,'A');
  await page.reload();
  expect(await read(page)).toBe('A');
}));

/**
 * A tab with a chosen value that has not heard of a sign-out yet. `during` runs in it at the first
 * text that the page writes from then on, and `tell` lets the page hear.
 */
async function unheard(server,open,during){
  const here=await open(),other=await here.context().newPage();
  other.setDefaultTimeout(5000);
  await other.addInitScript(()=>{
    globalThis.BroadcastChannel=undefined;
    addEventListener('storage',event=>{
      if(!event.isTrusted||!event.key?.startsWith('exact:af:'))return;
      event.stopImmediatePropagation();
      window.tell=()=>dispatchEvent(new StorageEvent('storage',{key:event.key,newValue:event.newValue}));
    });
  });
  await other.goto(server.url.href);
  await press(here,'Enter');
  await shows(other,'ann','token');
  await press(other,'Choose');
  await shows(other,'A');
  await press(here,'Leave');
  await other.waitForFunction(()=>window.tell);
  await other.evaluate(during=>{
    let armed=true;
    for(const [proto,name] of [[CharacterData.prototype,'data'],[Node.prototype,'textContent']]){
      const own=Object.getOwnPropertyDescriptor(proto,name);
      Object.defineProperty(proto,name,{...own,set(value){
        if(armed){armed=false;window.interrupted=true;new Function(during)();}
        own.set.call(this,value);
      }});
    }
  },during);
  return other;
}
const interrupted=page=>page.evaluate(()=>window.interrupted);

test('a sign-out heard in the middle of a patch clears the value after it',()=>tabs(servers.blurs,async open=>{
  const page=await unheard(servers.blurs,open,'tell()');
  await press(page,'Enter');
  expect(await interrupted(page)).toBe(true);
  await shows(page,'');
  await page.reload();
  expect(await read(page)).toBe('');
}));

for(const name of ['plain','pages'])
  test(`${name}: a sign-out whose turn is refused still ends the value`,()=>tabs(servers[name],async open=>{
    for(const next of ['reload','turn']){
      const page=await unheard(servers[name],open,'throw Error("A refused patch")');
      await page.evaluate(()=>tell());
      expect(await interrupted(page)).toBe(true);
      expect(await read(page)).toBe('A');
      expect(await page.evaluate(key=>sessionStorage.getItem(key),key)).toBeNull();
      if(next==='reload')await page.reload();
      else await press(page,'Enter');
      await shows(page,'');
    }
  }));
