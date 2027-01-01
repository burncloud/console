import fs from 'node:fs';
import path from 'node:path';
import http from 'node:http';
import {spawn} from 'node:child_process';
import {setTimeout as wait} from 'node:timers/promises';
import {createHash} from 'node:crypto';
import os from 'node:os';
const [, , folder, stage, ...pages]=process.argv;
const dist=path.resolve(folder);
const fixture={prices:[
 {model:'gpt-5.4',input:'2500000000',cached_input:'250000000',output:'15000000000'},
 {model:'gpt-5.4',input:'5000000000',cached_input:'500000000',output:'22500000000'},
 {model:'qwen-3.5',input:'320000000',cached_input:'80000000',output:'1280000000',processing_region:'US'},
 {model:'team/long-developer-model-1.0-preview-v8',input:'1198765432',cached_input:'299691358',output:'2397530864'}]};
let mode='ok';const api=[],errors=[];
const server=http.createServer((q,r)=>{
 r.setHeader('Cache-Control','no-store');
 if(q.method!=='GET'){errors.push('method');r.writeHead(405).end();return}
 const p=new URL(q.url,'http://localhost').pathname;
 if(p.endsWith('.wasm')&&mode==='nowasm')return r.writeHead(503).end();
 if(p.startsWith('/console/')){
  api.push(p);r.setHeader('Content-Type','application/json');
  if(p==='/console/v1/catalog'&&mode==='down')return r.writeHead(503).end();
  if(p==='/console/v1/catalog'&&mode==='empty')return r.end('{"prices":[]}');
  if (p==='/console/v1/catalog')return r.end(JSON.stringify(fixture));
  if (p==='/console/v1/features')return r.end(JSON.stringify({signed:false,identity_v2:true}));
  errors.push('unrecognized '+p);return r.writeHead(404).end()
 }
 const file=path.resolve(dist,'.'+p+(p.endsWith('/')?'index.html':''));
 if(!file.startsWith(dist+'/')||!fs.existsSync(file)||!fs.statSync(file).isFile())return r.writeHead(404).end();
 const mime={'.wasm':'application/wasm','.html':'text/html;charset=utf-8','.js':'text/javascript','.css':'text/css','.svg':'image/svg+xml','.woff2':'font/woff2','.ico':'image/x-icon','.png':'image/png','.json':'application/json'};
 r.setHeader('Content-Type',mime[path.extname(file)]||'application/octet-stream');
 fs.createReadStream(file).pipe(r)
});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
const origin='http://127.0.0.1:'+server.address().port;
const profile=fs.mkdtempSync(path.join(os.tmpdir(),'p0-chrome-'));
const p=spawn(process.env.CHROME||'google-chrome',['--headless=new','--disable-background-networking','--disable-sync','--no-first-run','--no-default-browser-check','--remote-debugging-port=0','--user-data-dir='+profile,'--host-resolver-rules=MAP * ~NOTFOUND,EXCLUDE localhost,EXCLUDE 127.0.0.1','about:blank'],{stdio:'ignore'});
let ws;
const output=path.resolve('report');
fs.mkdirSync(output,{recursive:true});
fs.writeFileSync(output+'/catalog.json',JSON.stringify(fixture,null,2));
try{
 for(let i=0;i<200&&!fs.existsSync(profile+'/DevToolsActivePort');i++)await wait(75);
 const port=fs.readFileSync(profile+'/DevToolsActivePort','utf8').split('\n')[0];
 const targets=await (await fetch('http://127.0.0.1:'+port+'/json/list')).json();
 ws=new WebSocket(targets.find(t=>t.type==='page').webSocketDebuggerUrl);
 await new Promise((ok,fail)=>{ws.onopen=ok;ws.onerror=fail});
 let id=0;const tasks=new Map();
 ws.onmessage=event=>{
  const {id,result,method,params,error}=JSON.parse(event.data);
  if(method==='Runtime.exceptionThrown')errors.push(params.exceptionDetails.text);
  if(!tasks.has(id))return;
  const {ok,fail,t}=tasks.get(id);tasks.delete(id);clearTimeout(t);
  if(error)fail(Error(JSON.stringify(error)));else ok(result);
 };
 const send=(method,params={})=>new Promise((ok,fail)=>{
  const t=setTimeout(()=>fail(Error(method+' timed out')),30000);tasks.set(++id,{ok,fail,t});
  ws.send(JSON.stringify({id,method,params}))
 });
 const js=async expression=>{
  const r=await send('Runtime.evaluate',{expression,userGesture:true,returnByValue:true,awaitPromise:true});
  if(r.exceptionDetails)throw Error(r.exceptionDetails.text);return r.result.value
 };
 await send('Page.enable');await send('Runtime.enable');await send('Network.enable');
 await send('Network.setCacheDisabled',{cacheDisabled:true});
 const version=await send('Browser.getVersion');

 const tests=[];
 async function check(label,ok,more=''){tests.push({label,ok:!!ok,more});console.log(ok?'OK':'FAIL',label,more);fs.writeFileSync(output+'/results.json',JSON.stringify(tests,null,2))}
 async function until(expression,limit=70){for(let i=0;i<limit;i++){try{if(await js(expression))return true}catch{}await wait(110)}return false}
 async function go(route,selector){
  await send('Page.navigate',{url:'about:blank'});await wait(75);api.length=0;errors.length=0;
  await send('Page.navigate',{url:origin+route});
  const ok=await until('location.pathname==='+JSON.stringify(route.split('?')[0])+'&&document.readyState==="complete"&&!!document.querySelector('+JSON.stringify(selector)+')');
  await wait(240);return ok
 }
 async function click(sel){await js('document.querySelector('+JSON.stringify(sel)+')?.click()');await wait(230)}
 async function press(sel,touch){
  const b=await js("(()=>{let e=document.querySelector("+JSON.stringify(sel)+");if(!e)return null;e.scrollIntoView({block:'center',behavior:'instant'});const r=e.getBoundingClientRect(),s=getComputedStyle(e);return {x:r.x+r.width/2,y:r.y+r.height/2,hit:document.elementFromPoint(r.x+r.width/2,r.y+r.height/2)===e,fg:s.color,bg:s.backgroundColor,h:r.height,w:r.width}})()");
  console.log('button',sel,JSON.stringify(b));
  if(!b||!b.hit)return false;
  const pt={x:b.x,y:b.y};
  if(touch){await send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[pt]});await wait(75);await send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})}
  else for(const type of ['mousePressed','mouseReleased'])await send('Input.dispatchMouseEvent',{type,button:'left',clickCount:1,...pt});
  await wait(450);
  console.log('feedback',await js("JSON.stringify({focus:document.hasFocus(),active:navigator.userActivation.isActive,visible:document.visibilityState,status:document.querySelector('#status')?.innerText,manual:!!document.querySelector('dialog[open]')})"));
  return true;
 }
 async function readPublicCopy(expected){
  const result=await js("navigator.clipboard.readText().then(t=>t==="+JSON.stringify(expected)+"?'match':t.length?'different':'empty').catch(e=>e.name)");
  console.log('clipboard-read',result);
  return result==='match'
 }
 async function fill(sel,value){await js('(()=>{const e=document.querySelector('+JSON.stringify(sel)+');if(e){e.value='+JSON.stringify(value)+';e.dispatchEvent(new Event("input",{bubbles:true}))}})()');await wait(180)}
 async function sample(name,width,height){
  const img=(await send('Page.captureScreenshot',{format:'jpeg',quality:69,fromSurface:true,clip:{x:0,y:0,width,height,scale:width>500?.57:1}})).data;
  fs.writeFileSync(output+'/'+name+'.jpg',Buffer.from(img,'base64'));
  if(name.startsWith('zh-')||name==='en-390-home'){
   for(let j=0;j<img.length;j+=5800)console.log('SCREEN',name,j,img.slice(j,j+5800))
  }
 }
 await send('Page.bringToFront');
 await send('Emulation.setFocusEmulationEnabled',{enabled:true});
 await send('Browser.grantPermissions',{origin,permissions:['clipboardReadWrite','clipboardSanitizedWrite']});
 for(const lang of ['en','zh-cn'])for(const [width,height]of [[1440,900],[390,844],[320,568]]){
  const k=lang+'-'+width+'-',base=lang==='en'?'/':'/zh-cn/';
  await send('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<768,deviceScaleFactor:1});
  await send('Emulation.setTouchEmulationEnabled',{enabled:width<768});
  await send('Emulation.setLocaleOverride',{locale:lang==='en'?'en-US':'zh-CN'});
  await send('Network.setExtraHTTPHeaders',{headers:{'Accept-Language':lang==='en'?'en-US,en;q=0.9':'zh-CN,zh;q=0.9'}});
  mode='ok';
  try{
   await check(k+'home',await go(base,'.api-picker select option'));
   await wait(1400);
   await sample(k+'home',width,height);
   const links=await js("[...document.querySelectorAll('.api-copy a')].map(x=>x.pathname)");
   await check(k+'CTA',JSON.stringify(links)===JSON.stringify(['docs/','pricing/','node/'].map(v=>base+v)),links.join(' '));
   await js("(()=>{const e=document.querySelector('.api-picker select');if(e){e.value='qwen-3.5';e.dispatchEvent(new Event('change',{bubbles:true}))}})()");
   await wait(250);
   await check(k+'retain-model',await js("document.querySelector('.api-start a:last-child')?.search==='?model=qwen-3.5'"));
   api.length=0;
   await click('.node-entry');
   await check(k+'SPA-node',await until("!!document.querySelector('#node-unavailable')")&&!api.length&&!await js("!!document.querySelector('a[download]')"),api.join());
   await sample(k+'node',width,height);
   const link=await js("document.querySelector('.node-link code')?.textContent");
   await check(k+'share',link==='https://www.burncloud.com'+base+'node/',link);
   const hit=await press('.node-link button',width<768);
   await check(k+'copy',!!link&&hit&&await readPublicCopy(link));
   await check(k+'catalog',await go(base+'models/','.model-card'));
   await sample(k+'models',width,height);
   await fill('#search','absent-test-query');
   await check(k+'empty',await until('!!document.querySelector(".empty button")',14));
   await click('.empty button');
   await check(k+'reset',await js("document.querySelectorAll('.model-card').length===3"));
   await fill('#search','qwen');
   await check(k+'filter',await js("document.querySelectorAll('.model-card').length===1"));
   const copied=await press('.model-card .model-id button',width<768);
   await check(k+'copy-id',copied&&await readPublicCopy("qwen-3.5"));
   await click('.card-acts a[href*="pricing"]');
   await check(k+'choose-price',await until("document.querySelector('.pricing-page .selectmodel')?.value==='qwen-3.5'&&location.search==='?model=qwen-3.5'"));
   await sample(k+'pricing',width,height);
   await fill('input.qty','1000000001');
   await check(k+'invalid-count',await js("document.querySelector('input.qty')?.getAttribute('aria-invalid')==='true'&&document.querySelector('#estimate')?.textContent==='—'"));
   await fill('input.qty','1000000');
   await js("document.querySelectorAll('input.qty').forEach((el,i)=>{if(i){el.value='0';el.dispatchEvent(new Event('input',{bubbles:true}))}})");
   await wait(250);
   await check(k+'amount',await js("document.querySelector('#estimate')?.textContent==='$0.32'"),await js("document.querySelector('#estimate')?.textContent"));
   await check(k+'trial-id',await js("document.querySelector('.pricing-page .actions a[href*=\"console/play\"]')?.search==='?model=qwen-3.5'"));
   if(width===320){
    mode='down';await go(base+'models/','.catalog-notice button');
    await check(k+'retry',await js("!!document.querySelector('.catalog-notice button')&&!document.querySelector('.model-card')"));
    mode='ok';await click('.catalog-notice button');
    await check(k+'recover',await until('!!document.querySelector(".model-card")'));
    mode='empty';await go(base+'pricing/','#catalog-status');
    await check(k+'absent',await js("!document.querySelector('.selected-cost')&&!document.querySelector('.pricing-page .actions')&&document.querySelector('#estimate')?.textContent==='—'"));
    mode='nowasm';await go(base+'node/','#node-unavailable');
    await check(k+'no-wasm',await js("!!document.querySelector('.node-guide a')&&!!document.querySelector('.node-link code')&&!document.querySelector('a[download]')")&&!api.length);
    mode='ok';
    await send('Emulation.setScriptExecutionDisabled',{value:true});
    for(const route of ['','node/','models/','pricing/']){
     await send('Page.navigate',{url:origin+base+route});await wait(420);
     const {root}=await send('DOM.getDocument',{depth:0});
     const selector={'':'.api-start a','node/':'.node-guide a','models/':'#catalog-status','pricing/':'#catalog-status'}[route];
     const {nodeId}=await send('DOM.querySelector',{nodeId:root.nodeId,selector});
     await check(k+'noscript-'+route,nodeId>0);
    }
    await send('Emulation.setScriptExecutionDisabled',{value:false});
   }
  }catch(e){await check(k+'interaction',false,String(e).slice(0,180));await send('Emulation.setScriptExecutionDisabled',{value:false})}
 }
 console.log('Assertions',tests.length,tests.filter(x=>x.ok).length,'passed');
 if(tests.some(x=>!x.ok))process.exitCode=1;
} finally {ws?.close();p.kill();server.close();server.closeAllConnections()}
