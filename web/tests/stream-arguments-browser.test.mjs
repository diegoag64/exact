// A stream follows its arguments (LLP 1016.000 D7).
import {expect, test} from 'bun:test';
import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {suiteBrowser} from '../../tools/browser/launch.mjs';
import {staticPublication} from '../serve/static-publication.mjs';
import {webPublisher} from './support/browser.mjs';

const cli=webPublisher(process.env.EXACT_WEB_PUBLISHER);
async function until(predicate,description){
  for(let i=0;i<400;i++){
    if(await predicate())return;
    await Bun.sleep(10);
  }
  throw Error('No '+description);
}
const frame=value=>'data: '+JSON.stringify(value)+'\n\n';

// `extra` adds declarations beside the stream, which select another gate runtime of the page.
const roomApp=({source='',extra='',views='',context='',args='id, token',beside=''}={})=>`type Event = { text: string }
source room(id: string, token: string) -> Event:
${source||`  origin serving
  url "/rooms/{id}/events"
  header "X-Token" "{token}"`}
${extra.split('---')[0]}
component App:
  state id = "a"
  state token = "one"
  state open = true
  state log: string[] = []
  state opens = 0
  state ends = 0
${extra.split('---')[1]??''}
  resource event = room(${context?'id) with token':args+')'} when open as shape Event?
${beside}  action opened:
    opens = opens + 1
  action record:
    log = log.concat([match event { case some(e) => e.text, case none => "none" }])
  action closed:
    ends = ends + 1
  action noted:
    log = log.concat(["noted"])
  action choose(next: string):
    id = next
  action hop:
    id = "b"
    id = "a"
  action renew:
    token = "two"
  action toggle:
    open = !open
  view:
    column:
      text (match event { case some(e) => e.text, case none => "none" }) testId="event"
      text log.join(",") testId="log"
      text opens testId="opens"
      text ends testId="ends"
      text (failed(event) ? "failed" : pending(event) ? "waiting" : "ready") testId="status"
      text (current(event) ? "current" : "old") testId="current"
      button "A" press=choose("a")
      button "B" press=choose("b")
      button "Hop" press=hop
      button "Renew" press=renew
      button "Toggle" press=toggle
${views}`;

function write(root,source,manifest={}){
  writeFileSync(join(root,'app.contract'),source);
  writeFileSync(join(root,'app.json'),JSON.stringify({name:'Rooms',app:{id:'dev.exact.rooms',name:'Rooms'},
    event_streams:{event:{on_open:'opened',on_event:'record',on_end:'closed'}},...manifest}));
}

/** Publish `source`, serve it with event streams under `/rooms/`, and drive the page. */
async function rooms(source,drive,{dev=false,socket=false,script,streams}={}){
  const root=mkdtempSync(join(tmpdir(),'exact-rooms-')),out=join(root,'site');
  const calls=[],errors=[];
  let browser,serve;
  const server=Bun.serve({hostname:'127.0.0.1',port:0,idleTimeout:0,
    async fetch(req,srv){
      const {pathname,searchParams}=new URL(req.url);
      if(pathname==='/more')return Response.json({items:['x'],next:null});
      if(pathname==='/picked')return Response.json('b');
      if(pathname.startsWith('/title/'))return Response.json('title '+pathname.slice(7));
      if(pathname.startsWith('/rooms/')){
        const call={room:decodeURIComponent(pathname.split('/')[2]),token:req.headers.get('x-token')??searchParams.get('token'),closed:false};
        if(socket)return srv.upgrade(req,{data:call})?undefined:new Response(null,{status:400});
        const body=new ReadableStream({start(c){call.send=text=>c.enqueue(new TextEncoder().encode(text));call.end=()=>c.close();}});
        req.signal.addEventListener('abort',()=>call.closed=true);
        call.send(': open\n\n');
        calls.push(call);
        return new Response(body,{headers:{'Content-Type':'text/event-stream'}});
      }
      const {found}=await serve(pathname);
      if(!found)return new Response(null,{status:404});
      return new Response(found.body,{headers:{'Content-Type':pathname==='/'?'text/html':'text/javascript','Content-Security-Policy':found.policy}});
    },
    websocket:{
      open(ws){ws.data.send=text=>ws.send(text);calls.push(ws.data);},
      message(ws,text){(ws.data.heard??=[]).push(text);},
      close(ws,code){ws.data.closed=code;},
    }});
  try{
    const origin=`ws://127.0.0.1:${server.port}`;
    write(root,source.replaceAll('ORIGIN',origin),{...streams&&{event_streams:streams},...socket&&{grants:['net.websocket '+origin]}});
    if(script)writeFileSync(join(root,'app.ts'),script);
    const built=Bun.spawnSync([cli,'--static-web','build',root,...dev||socket?['--dev']:[],'--out',out,'--json']);
    expect(built.exitCode,built.stdout.toString().slice(0,1500)).toBe(0);
    writeFileSync(out+'.json',built.stdout);
    serve=staticPublication(out);
    browser=await suiteBrowser();
    const page=await browser.newPage();
    page.on('pageerror',error=>errors.push(error.message));
    await page.goto(server.url.href,{waitUntil:'domcontentloaded'});
    const text=id=>page.getByTestId(id).textContent();
    await drive({out,page,calls,text,
      show:(id,value)=>until(async()=>await text(id)===value,id+'='+value),
      press:name=>page.getByRole('button',{name,exact:true}).click(),
      call:async n=>{await until(()=>calls.length>n,'connection '+n);return calls[n];}});
    expect(errors).toEqual([]);
  }finally{
    await browser?.close();
    server.stop(true);
    rmSync(root,{recursive:true,force:true});
  }
}

// Each entry makes the page use another way to compare arguments.
const byKey={extra:`source title(id: string) -> string:
  origin serving
  url "/title/{id}"
---  resource names = title(x) for x in ["p", "q"] as shape string`,views:'      text names.join(" ") testId="names"\n'};
const byPage={extra:`type More = { items: string[], next: string? }
source more(after: string) -> More:
  origin serving
  url "/more"
---  resource feed = more(cursor ?? "")
    pages cursor: string
    next p => p.next
    limit 2`,views:'      text feed.length testId="pages"\n'};
const both=(...parts)=>({extra:[0,1].map(i=>parts.map(p=>p.extra.split('---')[i]).join(i?'\n':'')).join('---'),
  views:parts.map(p=>p.views).join('')});
// The rows show a draft that a press leaves alone, so the page can update that text without the row.
const byRow={extra:`---  state draft = "x"
  action edit(value: string):
    draft = value`,views:`      input value=draft input=edit aria-label="Draft"
      for name in ["a", "b"] key=name:
        row:
          text draft
          Counter()
component Counter():
  state seen = 0
  action look:
    seen = seen + 1
  view:
    button seen.toString() press=look
`};
const runtimes={
  'one stream':{},
  'with a read by key':byKey,
  'with a list by page':byPage,
  'with a read by key and a list by page':both(byKey,byPage),
  'with rows that show a draft':byRow,
};
for(const [name,options] of Object.entries(runtimes))for(const dev of [false,true])
test(`a stream follows its room, ${name}, dev=${dev}`,()=>rooms(roomApp(options),async({page,call,calls,text,show,press})=>{
  const first=await call(0);
  expect(first).toMatchObject({room:'a',token:'one'});
  await show('opens','1');
  first.send(frame({text:'a1'}));
  await show('event','a1');
  await show('status','ready');
  await show('current','current');
  if(options.views?.includes('names'))await show('names','title p title q');
  // The reader yields after 32 events, so the rest of this chunk is in its buffer at the press.
  await page.evaluate(()=>{
    const schedule=window.setTimeout.bind(window);
    window.setTimeout=(run,ms,...rest)=>ms===0?(window.resumeReader=run,0):schedule(run,ms,...rest);
  });
  first.send(Array.from({length:40},(_,i)=>frame({text:'n'+i})).join(''));
  await until(()=>page.evaluate(()=>!!window.resumeReader),'a full batch');
  const before=await text('log');
  await press('B');
  // One turn shows the new room without a value, before its server has answered.
  expect([await text('event'),await text('status'),await text('current')]).toEqual(['none','waiting','old']);
  await page.evaluate(()=>window.resumeReader());
  const second=await call(1);
  expect(second.room).toBe('b');
  await until(()=>first.closed,'the first room to close');
  await show('opens','2');
  expect(await text('status')).toBe('waiting');
  second.send(frame({text:'b1'}));
  await show('event','b1');
  await show('status','ready');
  expect(await text('log')).toBe(before+',b1');
  expect(await text('ends')).toBe('0');
  await press('Toggle');
  await until(()=>second.closed,'the gate to close');
  await press('A');
  expect(calls.length).toBe(2);
  await press('Toggle');
  expect([await text('event'),await text('status')]).toEqual(['none','waiting']);
  const third=await call(2);
  expect(third.room).toBe('a');
  third.end();
  await show('ends','1');
  await show('status','ready');
  // A room that ended opens again when the arguments change.
  await press('Renew');
  expect(await call(3)).toMatchObject({room:'a',token:'two'});
  expect(calls.length).toBe(4);
},{dev}),30000);

for(const [args,follows] of [['id, token',true],['"a", "one"',false]])
test('only a stream whose arguments can change has the script for it, follows='+follows,()=>rooms(roomApp({...byKey,args}),async({out,call,show,press})=>{
  const files=[...new Bun.Glob('**/*.{html,js,mjs}').scanSync(out)].map(f=>readFileSync(join(out,f),'utf8'));
  expect(files.some(text=>text.includes('streamsMoved('))).toBe(follows);
  const first=await call(0);
  first.send(frame({text:'a1'}));
  await show('event','a1');
  await show('current','current');
  await show('names','title p title q');
  await press('Toggle');
  await until(()=>first.closed,'the stream to close');
  await show('current','old');
  await press('Toggle');
  const second=await call(1);
  expect(second).toMatchObject({room:'a',token:'one'});
  second.send(frame({text:'a2'}));
  await show('event','a2');
  await show('current','current');
}),30000);

for(const [name,options] of [['on its own',{}],['with rows that show a draft',byRow]])
test('a stream does not start from the event of another one, '+name,()=>rooms(roomApp({...options,
  beside:'  resource other = room("b", token) as shape Event?\n'}),async({page,calls,text,show,press})=>{
  const call=async(room,n)=>{
    await until(()=>calls.filter(c=>c.room===room).length>n,room+' connection '+n);
    return calls.filter(c=>c.room===room)[n];
  };
  (await call('b',0)).send(frame({text:'b1'}));
  (await call('a',0)).send(frame({text:'a1'}));
  await show('event','a1');
  await until(async()=>(await text('log')).includes('noted'),'the event of the other stream');
  await press('B');
  await until(async()=>await text('event')!=='a1','the switch');
  expect([await text('event'),await text('status'),await text('current')]).toEqual(['none','waiting','old']);
  (await call('b',1)).send(frame({text:'b2'}));
  await show('event','b2');
  await show('current','current');
},{streams:{event:{on_event:'record'},other:{on_event:'noted'}}}),30000);

test('a quick switch there and back leaves one connection',()=>rooms(roomApp(),async({page,call,calls,text,show,press})=>{
  const first=await call(0);
  first.send(frame({text:'a1'}));
  await show('event','a1');
  await page.evaluate(()=>{for(const name of ['B','A'])
    [...document.querySelectorAll('button')].find(b=>b.textContent===name).click();});
  await until(()=>first.closed&&calls.at(-1)!==first&&calls.at(-1).room==='a','the last room');
  const last=calls.at(-1);
  await show('status','waiting');
  expect([await text('event'),await text('current')]).toEqual(['none','old']);
  last.send(frame({text:'a2'}));
  await show('log','a1,a2');
  await until(()=>calls.filter(c=>!c.closed).length===1,'one connection');
  expect(last.closed).toBe(false);
  // A turn that ends with the same arguments keeps the connection and the value.
  const count=calls.length;
  await press('Hop');
  last.send(frame({text:'a3'}));
  await show('log','a1,a2,a3');
  expect(calls.length).toBe(count);
  expect(await text('ends')).toBe('0');
}),30000);

test('a change after `with` opens a new connection and keeps the event',()=>rooms(roomApp({context:true}),async({call,text,show,press})=>{
  const first=await call(0);
  first.send(frame({text:'a1'}));
  await show('event','a1');
  await press('Renew');
  expect([await text('event'),await text('status'),await text('current')]).toEqual(['a1','waiting','current']);
  const second=await call(1);
  expect(second).toMatchObject({room:'a',token:'two'});
  await until(()=>first.closed,'the first connection to close');
  second.send(frame({text:'a2'}));
  await show('log','a1,a2');
  await press('B');
  expect(await text('event')).toBe('none');
  expect((await call(2)).room).toBe('b');
}),30000);

for(const context of [false,true])
test('an argument that leaves the request the same still opens a new connection, with='+context,()=>rooms(roomApp({context,source:`  origin serving
  url "/rooms/{id}/events"`}),async({call,calls,text,show,press})=>{
  const first=await call(0);
  first.send(frame({text:'a1'}));
  await show('event','a1');
  await press('Renew');
  expect([await text('event'),await text('status')]).toEqual([context?'a1':'none','waiting']);
  const second=await call(1);
  await until(()=>first.closed,'the first connection to close');
  second.send(frame({text:'a2'}));
  await show('log','a1,a2');
  expect(calls.length).toBe(2);
}),30000);

for(const beside of [null,both(byKey,byPage)])
test('a WebSocket follows its room, and a send goes to the open one, beside='+!!beside,()=>rooms(roomApp({
  source:'  url "ORIGIN/rooms/{id}/socket?token={token}"',
  ...both({extra:`source say(text: string) -> bool:
  socket room
  body json
---  mutation said as shape bool queue
  action speak:
    send said = say(id)`,views:'      button "Speak" press=speak\n'},...beside?[beside]:[]),
}),async({call,calls,text,show,press})=>{
  const first=await call(0);
  first.send('{"text":"a1"}');
  await show('event','a1');
  await press('B');
  expect([await text('event'),await text('status')]).toEqual(['none','waiting']);
  const second=await call(1);
  await until(()=>first.closed===1000,'a clean close');
  first.send('{"text":"late"}');
  await show('opens','2');
  await press('Speak');
  await until(()=>second.heard?.length===1,'a message');
  expect(JSON.parse(second.heard[0])).toEqual({text:'b'});
  expect(first.heard).toBeUndefined();
  second.send('{"text":"b1"}');
  await show('log','a1,b1');
  expect(calls.length).toBe(2);
},{socket:true}),30000);

test('a stream follows a room that another resource names',()=>rooms(roomApp({extra:`source picked() -> string:
  origin serving
  url "/picked"
---  resource chosen = picked() as shape string else empty()`}).replace('room(id, token)','room(chosen, "one")')
.replace('text opens testId','text chosen testId="chosen"\n      text opens testId'),async({call,calls,text,show})=>{
  await show('chosen','b');
  await until(()=>calls.at(-1)?.room==='b','the named room');
  await until(()=>calls.filter(c=>!c.closed).length===1,'one connection');
  (await call(calls.length-1)).send(frame({text:'b1'}));
  await show('event','b1');
  expect(await text('log')).toBe('b1');
}),30000);

for(const context of [false,true])
test('a change that also moves an app.ts read asks both, with='+context,()=>rooms(roomApp({context,
  extra:'---  resource detail = describe(id) as shape string',views:'      text detail testId="detail"\n'}),
async({call,show,press})=>{
  await call(0);
  await show('detail','room a');
  await press('B');
  expect((await call(1)).room).toBe('b');
  await show('detail','room b');
},{script:'export async function describe(id: string) { return "room " + id }'}),30000);

test('`pointer` picks the value out of each event, and an app can wait longer before each retry',()=>rooms(roomApp({
  source:`  origin serving
  url "/rooms/{id}/events"
  header "X-Token" "{token}"
  pointer "/data/message"`,
}).replace('  action closed:\n    ends = ends + 1\n',`  state tries = 0
  state down = false
  action closed:
    ends = ends + 1
    down = true
  action again:
    tries = tries + 1
    down = false
    refresh event
  task retry when down key=tries:
    after(min(30000, 50 * pow(2, tries)), again)
`),async({call,text,show})=>{
  const first=await call(0);
  first.send(frame({data:{message:{text:'a1'}},id:7}));
  await show('event','a1');
  first.send(frame({type:'typing'}));
  await show('status','failed');
  await show('ends','1');
  expect(await text('event')).toBe('a1');
  const second=await call(1);
  expect(second.room).toBe('a');
  second.end();
  const third=await call(2);
  third.send(frame({data:{message:{text:'a2'}}}));
  await show('log','a1,a2');
  await show('status','ready');
}),30000);

test('publication refuses a stream that keeps, pages or repeats, and says why',()=>{
  const root=mkdtempSync(join(tmpdir(),'exact-rooms-refused-'));
  const app=resource=>`source room(id: string) -> string:
  origin serving
  url "/rooms/{id}/events"
component App:
  state seen = 0
${resource}
  action record:
    seen = seen + 1
  view:
    text seen
`;
  try{
    for(const [resource,why] of [
      ['  resource event = room("a") keep','Remove `keep` from event'],
      ['  resource event = room(cursor ?? "a")\n    pages cursor: string\n    next p => some(p)\n    limit 2','one reply per page'],
      ['  resource event = room(x) for x in ["a", "b"] as shape string','allows six'],
      ['  resource event = room("a")',null],
    ]){
      write(root,app(resource),{event_streams:{event:{on_event:'record'}}});
      const checked=Bun.spawnSync([cli,'check','web','--json'],{cwd:root});
      const errors=JSON.parse(checked.stdout).findings.filter(f=>f.severity==='error').map(f=>f.message);
      if(why===null)expect(errors).toEqual([]);
      else expect(errors.join('\n')).toContain(why);
    }
  }finally{rmSync(root,{recursive:true,force:true});}
},30000);
