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
const api=[],errors=[];
const server=http.createServer((q,r)=>{
 r.setHeader('Cache-Control','no-store');
 if(q.method!=='GET'){errors.push('method');r.writeHead(405).end();return}
 const p=new URL(q.url,'http://localhost').pathname;
 if(p.startsWith('/console/')){
  api.push(p);r.setHeader('Content-Type','application/json');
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
  const r=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});
  if(r.exceptionDetails)throw Error(r.exceptionDetails.text);return r.result.value
 };
 await send('Page.enable');await send('Runtime.enable');await send('Network.enable');
 await send('Network.setCacheDisabled',{cacheDisabled:true});
 const version=await send('Browser.getVersion');
 let failures=0;
 for(const slug of pages)for(const lang of ['en','zh-cn'])for(const [width,height] of [[1440,900],[390,844],[320,568]]){
  const page=(lang==='en'?'/':'/zh-cn/')+(slug==='home'?'':slug+'/');
  const name=slug+'/'+lang+'-'+width+'-'+stage;
  fs.mkdirSync(output+'/'+slug,{recursive:true});
  await send('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<768,deviceScaleFactor:1});
  await send('Emulation.setTouchEmulationEnabled',{enabled:width<768});
  await send('Emulation.setLocaleOverride',{locale:lang==='en'?'en-US':'zh-CN'});
  await send('Network.setExtraHTTPHeaders',{headers:{'Accept-Language':lang==='en'?'en-US,en;q=0.9':'zh-CN,zh;q=0.9'}});
  await send('Page.navigate',{url:'about:blank'});await wait(80);
  errors.length=0;api.length=0;
  await send('Page.navigate',{url:origin+page});
  const selector={home:'#world',models:'.model-card',pricing:'.rates tbody tr',node:'#node-unavailable'}[slug];
  let ready=false;
  for(let i=0;i<100;i++){
   await wait(110);
   try{ready=await js("document.readyState==='complete'&&location.pathname==="+JSON.stringify(page)+"&&!!document.querySelector('"+selector+"')&&"+(slug==='home'?"!!document.querySelector('.selectmodel option')":slug==='node'?"!!document.querySelector('.node-link button[data-dioxus-id]')":"true"))}catch{}
   if(ready)break;
  }
  await js('document.fonts.ready.then(()=>true)');await wait(slug==='home'?2050:300);
  const measure=await js("(()=>{let b=document.querySelector('#body');return {w:innerWidth,h:innerHeight,lang:document.documentElement.lang,title:document.title,route:location.pathname,canonical:document.querySelector('link[rel=canonical]')?.href,alternates:document.querySelectorAll('link[rel=alternate]').length,h1:document.querySelector('h1')?.textContent,overflow:document.documentElement.scrollWidth-innerWidth,mainOverflow:b?.scrollWidth-b?.clientWidth,max:b?.scrollHeight-b?.clientHeight,visible:b?.clientHeight,links:[...document.querySelectorAll('#body a')].map(a=>a.getAttribute('href')),download:!!document.querySelector('[download]'),longPrices:[...document.querySelectorAll('.tariff b,.price-table bdi')].filter(x=>x.textContent.includes('1.198765432')).map(x=>[x.textContent,x.getBoundingClientRect().height,parseFloat(getComputedStyle(x).lineHeight)])}})()");
  const files=[];
  for(let i=0;i<20;i++){
   const y=Math.min(measure.max||0,i*Math.max(120,(measure.visible||height)-48));
   await js("document.querySelector('#body')?.scrollTo({top:"+y+",behavior:'instant'})");await wait(150);
   const actual=await js("document.querySelector('#body')?.scrollTop||0");
   const file=name+'-'+String(i+1).padStart(2,'0')+'.png';
   const png=Buffer.from((await send('Page.captureScreenshot',{format:'png',fromSurface:true})).data,'base64');
   fs.writeFileSync(output+'/'+file,png);
   files.push({path:file,scrollTop:actual,sha256:createHash('sha256').update(png).digest('hex')});
   if(y>=(measure.max||0))break;
  }
  const good=ready&&measure.w===width&&measure.route===page&&!errors.length&&(slug!=='node'||(!api.length&&!measure.download))&&(stage!=='after'||(measure.overflow<=1&&measure.mainOverflow<=1));
  if(!good)failures++;
  console.log(name,ready,good,measure.h1,measure.overflow,measure.mainOverflow,files.length,JSON.stringify(errors));
  fs.writeFileSync(output+'/'+name+'.json',JSON.stringify({version:version.product,stage,slug,lang,width,height,ready,good,measure,files,api,errors},null,2));
 }
 if(failures)process.exitCode=1;
} finally {ws?.close();p.kill();server.close();server.closeAllConnections()}
