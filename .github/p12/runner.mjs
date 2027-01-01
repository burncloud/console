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
const mockNow = Date.parse('2027-01-01T08:00:00Z');
const mockId = '12345678abcdef0012345678abcdef00';
const mockPosted = mockNow - 360000;
const mockRates = {version:'rates-demo-01', input:'2500000000', cached_input:'250000000', output:'15000000000'};
const mockUsage = {amount:'5500000',input_tokens:'900',cached_input_tokens:'1000',output_tokens:'200'};
if (['input','cached_input','output'].reduce((sum,x)=>sum+BigInt(mockRates[x])*BigInt(mockUsage[x+'_tokens']),0n)!==BigInt(mockUsage.amount)*1000000n) throw Error('invalid mock amount');
const mockCharge = {at:mockPosted,kind:'charge',status:'settled',reference:'req-20270101-example',model:'gpt-5.4',estimated:false,basis:mockRates,...mockUsage};
const mockPrices = [fixture.prices[0],fixture.prices[2]].map(({model,input,cached_input,output})=>({model,input,cached_input,output,channel:'Standard',cached_fallback:false,effective_at:mockNow-86400000}));
const mockPlan = {
 intent:'preview-01', device:'dev-01', alias:'Studio PC', hardware:'NVIDIA GeForce RTX 3060 · 12 GiB', fingerprint:'b'.repeat(64),
 model:'qwen3-4b-pilot:q4_k_m', revision:'bc640142c66e1fdd12af0bd68f40445458f3869b',
 files:[
  ['llama-b13799-bin-win-cuda-13.5-x64.zip',230873930,'571974aa30b8930af61d55cbd591d9906daea97d881cbbf9e3c77eb0d9ddab08'],
  ['cudart-llama-bin-win-cuda-13.5-x64.zip',426314199,'c2bf4cc202bfbaaa7a0b75f5082457c3811326947bb216059b72839d844e9cba'],
  ['Qwen3-4B-Q4_K_M.gguf',2497280256,'7485fe6f11af29433bc51cab58009521f205840f5b4ae3a32fa7f92e8534fdf5']
 ],
 cached:0, required:6000000000, license:'Apache-2.0', upload:false, paid_jobs:false, price:0
};
const mockKey=key_id=>({key_id,prefix:key_id.slice(0,8),status:'active',created_at:mockPosted});
let mockSigned, mockKeys, mockPreference, mockTask;
function resetMock(route) {
 api.length=0; errors.length=0;
 const p=new URL(route,'http://localhost').pathname;
 mockSigned=/(^|\/)console(\/|$)/.test(p)&&!['signedout','conflict','expiredSession'].includes(mode);
 mockKeys=mode==='zero'?[]:[mockKey(mockId)];
 mockPreference='stable';
 mockTask=false;
}
resetMock('/');
const server=http.createServer(async(q,r)=>{
 r.setHeader('Cache-Control','no-store');
 const url=new URL(q.url,'http://localhost'), p=url.pathname;
 if(!p.startsWith('/console/v1/')){
  if(q.method!=='GET') {errors.push('unexpected method');return r.writeHead(405).end()}
  if(mode==='offline'&&p.endsWith('/terms/'))return r.writeHead(503).end();
  if(p.endsWith('.wasm')&&mode==='nowasm')return r.writeHead(503).end();
  const file=path.resolve(dist,'.'+p+(p.endsWith('/')?'index.html':''));
  if(!file.startsWith(dist+'/')||!fs.existsSync(file)||!fs.statSync(file).isFile()||!fs.realpathSync(file).startsWith(fs.realpathSync(dist)+'/'))return r.writeHead(404).end();
  const mime={'.wasm':'application/wasm','.html':'text/html;charset=utf-8','.js':'text/javascript','.mjs':'text/javascript','.css':'text/css','.svg':'image/svg+xml','.woff2':'font/woff2','.ico':'image/x-icon','.png':'image/png','.json':'application/json','.webp':'image/webp','.jpg':'image/jpeg','.avif':'image/avif'};
  r.setHeader('Content-Type',mime[path.extname(file)]||'application/octet-stream');
  return fs.createReadStream(file).on('error',()=>r.destroy()).pipe(r);
 }
 const op=q.method+' '+p.slice('/console/v1/'.length);
 api.push(q.method+' '+p);
 const send=(status,data={})=>r.writeHead(status,{'Content-Type':'application/json'}).end(JSON.stringify(data));
 const ok=data=>send(200,data);
 const zero=mode==='zero';
 const session={role:'customer',username:mode==='long'?'dev-team'.padEnd(96,'x'):'dev-team',account:'u_'+mockId,csrf:'X'.repeat(43)};
 const params=url.searchParams;
 const inRange=(!params.has('since')||Number(params.get('since'))<=mockPosted)&&(!params.has('until')||mockPosted<Number(params.get('until')));
 if(op==='GET features')return ok({signed:mockSigned,identity_v2:false});
 if(op==='GET catalog')return mode==='down'?send(503):ok(mode==='empty'?{prices:[]}:fixture);
 if(op==='POST session'||op==='POST register'){
  q.resume();
  if(mode==='conflict')return send(409);
  mockSigned=true;
  return ok(session);
 }
 if(!mockSigned)return send(401);
 let body={};
 if(q.method==='POST'||q.method==='PUT'){
  try{
   let bytes=0;const chunks=[];
   for await(const chunk of q){bytes+=chunk.length;if(bytes>65536)return send(413);chunks.push(chunk)}
   body=JSON.parse(Buffer.concat(chunks).toString()||'{}');
   if(!body||typeof body!=='object')return send(400);
  }catch{return send(400)}
 }
 switch(op){
  case 'GET session':return ok(session);
  case 'DELETE session':mockSigned=false;return ok({ok:true});
  case 'GET balance':return ok(zero?{available:'0',held:'0',deposited:'0'}:{available:'24994500000',held:'500000000',deposited:'25500000000'});
  case 'GET usage':{
   const empty=zero||!inRange;
   return ok({requests:empty?0:1,unknown_requests:0,estimated_requests:0,...(empty?{amount:'0',input_tokens:'0',cached_input_tokens:'0',output_tokens:'0'}:mockUsage)});
  }
  case 'GET ledger':{
   const ref=params.get('request_id');
   if(ref&&mode==='denied')return send(403);
   const empty=zero||!inRange||mode==='notfound'||(ref&&ref!==mockCharge.reference);
   return ok({entries:empty?[]:[mockCharge],next_cursor:null});
  }
  case 'GET prices':return mode==='down'?send(503):ok({prices:mode==='empty'?[]:mockPrices});
  case 'POST play':
   if(mode==='budget')return send(402);
   if(mode==='interrupt')return send(504);
   if(!mockPrices.some(item=>item.model===body.model))return send(400);
   return ok({request_id:'bc_'+'a'.repeat(32),answer:'42',model:body.model,input:6,output:1,finish_reason:'stop'});
  case 'GET keys':return ok({keys:mockKeys,has_next:false});
  case 'POST keys':{
   const key=mockKey((mockKeys.length+1).toString(16).padStart(8,'0').padEnd(32,'f'));
   mockKeys.unshift(key);
   return ok({key_id:key.key_id,prefix:key.prefix,plaintext:key.key_id+'.'+'a'.repeat(64)});
  }
  case 'POST keys/revoke':
  case 'POST keys/disable':{
   const key=mockKeys.find(item=>item.key_id===body.key_id&&item.prefix===body.prefix&&item.status==='active');
   if(!key)return send(409);
   key.status=op==='POST keys/revoke'?'revoked':'disabled';
   return ok({status:key.status});
  }
  case 'PUT settings/customer-type':
   if(!['cheapest','stable','quality'].includes(body.customer_type))return send(400);
   mockPreference=body.customer_type;
   return ok({customer_type:mockPreference});
  case 'GET settings/customer-type':return ok({customer_type:mockPreference});
  case 'GET deployments':{
   if(mode==='denied')return send(403);
   const offer={...mockPlan,free:mode==='low'?1000:40000000000,expires:mockNow+(mode==='expired'?-1:86400000)};
   return ok({offers:zero||mockTask?[]:[offer],tasks:mockTask?['DEMO-001']:[]});
  }
  case 'POST deployments/confirm':
   if(['low','expired','denied','zero'].includes(mode)||mockTask||body.intent!==mockPlan.intent||body.fingerprint!==mockPlan.fingerprint||body.confirmed!==true)return send(403);
   mockTask=true;
   return ok({ok:true});
  default:errors.push('unrecognized API');return send(404);
 }
});
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve));
const origin='http://127.0.0.1:'+server.address().port;
const profile=fs.mkdtempSync(path.join(os.tmpdir(),'review-chrome-'));
const p=spawn(process.env.CHROME||'google-chrome',['--headless=new','--disable-background-networking','--disable-sync','--no-first-run','--no-default-browser-check','--remote-debugging-port=0','--user-data-dir='+profile,'--host-resolver-rules=MAP * ~NOTFOUND,EXCLUDE localhost,EXCLUDE 127.0.0.1','about:blank'],{stdio:'ignore'});
let ws;
const output=path.resolve(process.env.REPORT||'report');
fs.mkdirSync(output,{recursive:true});
const metadata=JSON.parse(fs.readFileSync(new URL('./meta.json',import.meta.url)));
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
  if(stage==='flows'&&errors.length)await check('runtime-before-'+tests.length,false,errors.length);await send('Page.navigate',{url:'about:blank'});await wait(55);resetMock(route);
  await send('Page.navigate',{url:origin+route});
  const ok=await until('location.pathname==='+JSON.stringify(route.split('?')[0])+'&&document.readyState==="complete"&&!!document.querySelector('+JSON.stringify(selector)+')');
  await wait(240);return ok
 }
 async function click(sel){await js('document.querySelector('+JSON.stringify(sel)+')?.click()');await wait(230)}
 async function press(sel,touch){
  const b=await js("(()=>{let e=document.querySelector("+JSON.stringify(sel)+");if(!e)return null;e.scrollIntoView({block:'center',behavior:'instant'});const r=e.getBoundingClientRect(),s=getComputedStyle(e);return {x:r.x+r.width/2,y:r.y+r.height/2,hit:e.contains(document.elementFromPoint(r.x+r.width/2,r.y+r.height/2)),fg:s.color,bg:s.backgroundColor,h:r.height,w:r.width}})()");
  if(!b||!b.hit)return false;
  const pt={x:b.x,y:b.y};
  if(touch){await send('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[pt]});await wait(75);await send('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})}
  else for(const type of ['mousePressed','mouseReleased'])await send('Input.dispatchMouseEvent',{type,button:'left',clickCount:1,...pt});
  await wait(450);
  return true;
 }
 async function readPublicCopy(expected){
  const result=await js("navigator.clipboard.readText().then(t=>t==="+JSON.stringify(expected)+"?'match':t.length?'different':'empty').catch(e=>e.name)");
  return result==='match'
 }
 async function fill(sel,value){await js('(()=>{const e=document.querySelector('+JSON.stringify(sel)+');if(e){e.value='+JSON.stringify(value)+';e.dispatchEvent(new Event("input",{bubbles:true}))}})()');await wait(180)}
 await send('Page.bringToFront');
 await send('Emulation.setFocusEmulationEnabled',{enabled:true});
 await send('Browser.grantPermissions',{origin,permissions:['clipboardReadWrite','clipboardSanitizedWrite']});
 await send('Page.addScriptToEvaluateOnNewDocument',{source:'Date.now=()=>'+mockNow});
 await send('Emulation.setTimezoneOverride',{timezoneId:'UTC'});
 const stateShots=[];
 async function evidence(key,slug,title,selector){
  if(!tests.at(-1)?.ok)return;
  const ok=await js("!document.querySelector('#key-once') && ![...document.querySelectorAll('input[type=password]')].some(x=>x.value)");
  if(!ok)throw Error('Redaction guard');
  await js('document.querySelector('+JSON.stringify(selector)+')?.scrollIntoView({block:"center",behavior:"instant"})');
  await wait(135);
  if(!await js("(()=>{const b=document.querySelector("+JSON.stringify(selector)+")?.getBoundingClientRect();return !!b&&b.height>0&&b.width>0&&b.top<innerHeight&&b.bottom>0})()"))throw Error('Invisible evidence target '+slug);
  const png=Buffer.from((await send('Page.captureScreenshot',{format:'png',fromSurface:true})).data,'base64');
  if(png.readUInt32BE(16)!==Number(key.split("-").at(key.startsWith("zh")?2:1))||png.readUInt32BE(20)!==({1440:900,390:844,320:640})[png.readUInt32BE(16)])throw Error('Evidence dimensions');
  fs.mkdirSync(output+'/states',{recursive:true});
  const file='states/'+key+'.png';
  fs.writeFileSync(output+'/'+file,png);
  stateShots.push({slug,title,path:file,key,sha256:createHash('sha256').update(png).digest('hex')});
  fs.writeFileSync(output+'/states.json',JSON.stringify(stateShots,null,2));
 }
 for(const lang of ['en','zh-cn'])for(const [width,height]of [[1440,900],[390,844],[320,640]]){
  if(process.env.W&&Number(process.env.W)!==width || process.env.L&&process.env.L!==lang)continue;
  const k=lang+'-'+width+'-',base=lang==='en'?'/':'/zh-cn/';
  await send('Emulation.setDeviceMetricsOverride',{width,height,mobile:width<768,deviceScaleFactor:1});
  await send('Emulation.setTouchEmulationEnabled',{enabled:width<768});
  await send('Emulation.setLocaleOverride',{locale:lang==='en'?'en-US':'zh-CN'});
  await send('Network.setExtraHTTPHeaders',{headers:{'Accept-Language':lang==='en'?'en-US,en;q=0.9':'zh-CN,zh;q=0.9'}});
  if(stage==='flows'){
if(!process.env.P||process.env.P==='overview')try{
{
  const home=base+'console/', mobile=width<=1020;
  const rail=mobile?'.customer-menu .side':'.customer-rail .side';
  const fit="document.documentElement.scrollWidth<=innerWidth+1";
  const paths=sel=>js("[...document.querySelectorAll("+JSON.stringify(sel)+")].map(a=>a.pathname)");
  const match=async(sel,expected)=>JSON.stringify(await paths(sel))===JSON.stringify(expected);
  const totals="[...document.querySelectorAll('.customer-space .stats b')].map(b=>b.textContent).join('|')";
  const loaded=totals+"==='$24.9945|$0.50|$0.0055'";
  mode='long';
  await check(k+'overview-money',await go(home,'.customer-space .stats b') && await until(loaded,20) && api.includes('GET /console/v1/balance'));
  const y=await js("['.stats','.stats b'].map(s=>Math.ceil(document.querySelector('.customer-space '+s)?.getBoundingClientRect().top))");
  await check(k+'overview-first-metric',y?.[0]>0 && (!mobile||y[0]<=240) && await js("document.querySelector('.customer-space .stats b')?.getBoundingClientRect().bottom<=innerHeight"),JSON.stringify(y));
  await check(k+'overview-user',await js("(()=>{const n=document.querySelector('.customer-bar .customer-name'),t=n?.querySelector('span'),b=document.querySelector('.customer-bar button')?.getBoundingClientRect();return n?.title.length===96&&t?.textContent===n.title&&getComputedStyle(t).textOverflow==='ellipsis'&&t.clientWidth>0&&n.getBoundingClientRect().right<=b.left&&b.right<=innerWidth&&b.height>=44&&"+fit+"})()"));
  await check(k+'overview-tokens',await js("[...document.querySelectorAll('.customer-space .facts>div b')].slice(0,4).map(b=>b.textContent).join('|')==='1|900|1000|200'&&!document.querySelector('.first-call')"));
  await check(k+'overview-range-default',await js("!!document.querySelector('.overview-period button[data-range=\"7D\"][aria-pressed=true]')"));
  const reads=()=>api.filter(x=>x==='GET /console/v1/usage').length;
  const before=reads();
  const tapped=await press('.overview-period button[data-range="30D"]',mobile);
  await check(k+'overview-range-change',tapped&&await until("!!document.querySelector('.overview-period button[data-range=\"30D\"][aria-pressed=true]:not(:disabled)')&&"+loaded,20)&&reads()>before);
  await fill('#topup input','0.99');
  await check(k+'overview-minimum',await js("document.querySelector('#topup input')?.validity.rangeUnderflow===true"));
  await fill('#topup input','1.01');
  await check(k+'overview-cents',await js("document.querySelector('#topup input')?.validity.valid===true && document.querySelector('#topup button')?.getBoundingClientRect().height>=44")&&api.every(x=>x.startsWith('GET ')));
  if(mobile){
    await check(k+'overview-menu-closed',await js("document.querySelector('.customer-menu')?.open===false&&document.querySelector('.customer-menu summary')?.offsetHeight>=44&&document.querySelector('.customer-rail')?.offsetWidth===0"));
    await click('.customer-menu summary');
    await check(k+'overview-menu-open',await js("!!document.querySelector('.customer-menu[open]')&&[...document.querySelectorAll('.customer-menu .side a')].every(a=>a.offsetWidth>=44&&a.offsetHeight>=44)&&"+fit));
  }else{
    await check(k+'overview-rail',await js("document.querySelector('.customer-rail')?.offsetWidth>0&&document.querySelector('.customer-menu')?.offsetWidth===0"));
  }
  const routes=['','play/','usage/','keys/','profile/','nodes/'].map(s=>home+s);
  await check(k+'overview-navigation',await match(rail+' a',routes)&&await match(rail+' a[aria-current=page]',[home]));
  await click(rail+' a[href="'+home+'keys/"]');
  await check(k+'overview-open-keys',await until("location.pathname==="+JSON.stringify(home+'keys/')+"&&!!document.querySelector('.customer-space [data-view=\"console/keys\"]')&&!document.querySelector('.customer-menu[open]')",22)&&await match(rail+' a[aria-current=page]',[home+'keys/']));
  mode='zero';
  await check(k+'overview-onboarding',await go(home,'.first-call .actions a') && await match('.first-call a',[home+'keys/',home+'play/',base+'docs/'])&&await js(fit));
  await evidence(k+'overview-onboarding','overview','新账户接入引导','.first-call');
  await check(k+'overview-empty-money',await js(totals+"==='$0.00|$0.00|$0.00'")&&api.every(x=>x.startsWith('GET ')));
  if(width===320){
    mode='expiredSession';
    await check(k+'overview-unauthenticated',await go(home,'.signed-out .actions a')&&await js("!document.querySelector('.customer-space,#topup')&&document.querySelector('.signed-out .actions a')?.pathname==="+JSON.stringify(base+'login/'))&&!api.includes('GET /console/v1/balance'));
  }
  mode='ok';
}

}catch(e){await check(k+'overview-exception',false,String(e).slice(0,90));await send('Emulation.setScriptExecutionDisabled',{value:false})}
if(!process.env.P||process.env.P==='accounts')try{
{
  const has = s => "!!document.querySelector(" + JSON.stringify(s) + ")";
  const calls = path => api.filter(item => item === path).length;
  const submit = '.key-confirm-submit';
  const doubleClick = s => js("(()=>{const b=document.querySelector("+JSON.stringify(s)+"); b?.click(); b?.click()})()");
  const signup = async () => {
    await fill('#username', 'guest'.padEnd(96, 'x'));
    await js("document.querySelector('#password').value=crypto.randomUUID()");
  };
  const keyRoute = base+'console/keys/';
  const after = s => until(has(s),20);
  mode='ok';
  await check(k+'keys-active',await go(keyRoute,'.key-manager .key-revoke:not(:disabled)'));
  await click('#issue-key');
  await check(k+'key-creation-pending',await after(submit) && calls('POST /console/v1/keys')===0);
  await doubleClick(submit);
  await check(k+'key-issue-once',await after('#key-once code') && calls('POST /console/v1/keys')===1);
  const pressed = await press('#copy-key',width<768);
  const copied = await js("navigator.clipboard.readText().then(value=>!!value && value===document.querySelector('#key-once code')?.textContent).catch(()=>false)");
  await check(k+'key-clipboard',pressed && copied && await after('#key-feedback:not(:empty)'));
  await js("navigator.clipboard.writeText('').catch(()=>{})");
  await click('#hide-key');
  await check(k+'key-cleared',await js("!document.querySelector('#key-once')&&!document.querySelector('#issue-key')?.disabled"));
  if(width===320){
    await click('#issue-key');
    await click(submit);
    await check(k+'key-revealed-again',await after('#key-once code'));
    await js("document.dispatchEvent(new Event('visibilitychange'))");
    await check(k+'key-tab-hidden',await until("!document.querySelector('#key-once')",12));
  }
  await go(keyRoute,'.key-manager .key-revoke:not(:disabled)');
  await click('.key-revoke');
  await fill('#key-prefix','00000000');
  await click(submit);
  await check(k+'key-wrong-prefix',await js(has(submit+':disabled')) && calls('POST /console/v1/keys/revoke')===0);
  await evidence(k+'key-wrong-prefix','keys','前缀不符时禁止撤销','#key-confirm');
  await fill('#key-prefix','12345678');
  await check(k+'key-confirm-target',await after(submit+':not(:disabled)'));
  await doubleClick(submit);
  await check(k+'key-revoked',await until("!document.querySelector('#key-confirm') && [...document.querySelectorAll('.key-actions')].some(row=>row.querySelector('summary bdi')?.textContent.startsWith('12345678') && !row.querySelector('.key-revoke') && row.querySelector('.key-state')?.dataset.active==='false')",20) && calls('POST /console/v1/keys/revoke')===1);
  if(width===320){
    await go(keyRoute,'.key-manager .key-disable:not(:disabled)');
    await click('.key-disable');
    await fill('#key-prefix','12345678');
    await click('#key-confirm .outline');
    await check(k+'disable-cancel',!await js(has('#key-confirm')) && calls('POST /console/v1/keys/disable')===0);
    await click('.key-disable');
    await check(k+'prefix-reset',await js(has(submit+':disabled')) && await js("document.querySelector('#key-prefix')?.value===''"));
    await fill('#key-prefix','12345678');
    await click(submit);
    await check(k+'disabled-key',await until("document.querySelector('.key-actions .key-state')?.dataset.active==='false'",15) && calls('POST /console/v1/keys/disable')===1);
  }
  mode='ok';
  const profile = base+'console/profile/';
  const selected = '.profile-settings .preferences button:nth-child(2)[aria-pressed=true]';
  const save = 'PUT /console/v1/settings/customer-type';
  await check(k+'profile-default',await go(profile,selected) && await js(has('.account-id code')));
  await click('.profile-settings .preferences button:first-child');
  await check(k+'profile-confirm',await after('.profile-settings + .prompt .outline') && calls(save)===0);
  await evidence(k+'profile-confirm','profile','切换偏好前确认','.profile-settings + .prompt');
  await click('.profile-settings + .prompt .outline');
  await check(k+'profile-cancel',await js(has(selected)) && calls(save)===0);
  await click('.profile-settings .preferences button:first-child');
  await doubleClick('.profile-settings + .prompt .primary');
  await check(k+'profile-set-once',await after('.profile-settings .preferences button:first-child[aria-pressed=true]') && calls(save)===1);
  mode='signedout';
  const readyForm='#customer-auth #auth #username:not(:disabled)';
  await check(k+'login-controls',await go(base+'login/?model=qwen-3.5',readyForm)
    && await after('#password[type=password][autocomplete=current-password]')
    && await js("document.querySelector('#username')?.autocomplete==='username' && document.querySelector('.auth-switch a')?.search==='?model=qwen-3.5'"));
  await click('#auth button[type=submit]');
  await check(k+'login-empty-guard',calls('POST /console/v1/session')===0);
  await signup();
  await click('#auth button[type=submit]');
  await check(k+'login-returns-to-model',await until("location.pathname==="+JSON.stringify(base+'console/play/')+" && new URLSearchParams(location.search).get('model')==='qwen-3.5'",24) && calls('POST /console/v1/session')===1);
  mode='signedout';
  await check(k+'registration-controls',await go(base+'register/?local=pilot',readyForm)
    && await after('#password[type=password][autocomplete=new-password]')
    && await js("document.querySelector('.auth-switch a')?.search==='?local=pilot'"));
  await signup();
  await click('#auth button[type=submit]');
  await check(k+'registration-returns-to-pilot',await until("location.pathname==="+JSON.stringify(base+'console/nodes/'),24) && calls('POST /console/v1/register')===1);
  if(width===320){
    mode='conflict';
    await go(base+'register/',readyForm);
    await signup();
    await click('#auth button[type=submit]');
    await check(k+'duplicate-username-hint',await after('#hint[role=alert]') && await js("document.querySelector('#username')?.getAttribute('aria-invalid')==='true' && document.querySelector('#username')?.closest('div')?.contains(document.querySelector('#hint')) && document.querySelector('#password')?.value===''") && calls('POST /console/v1/register')===1);
    mode='expiredSession';
    await check(k+'expired-no-keys',await go(keyRoute,'.signed-out .actions a') && await js("!document.querySelector('.key-manager,#key-once') && document.querySelector('.signed-out .actions a')?.pathname==="+JSON.stringify(base+'login/')));
  }
  mode='ok';
}

}catch(e){await check(k+'accounts-exception',false,String(e).slice(0,90));await send('Emulation.setScriptExecutionDisabled',{value:false})}
if(!process.env.P||process.env.P==='charges')try{
{
  mode='ok';
  const play=base+'console/play/', usage=base+'console/usage/';
  const posted=()=>api.filter(op=>op==='POST /console/v1/play').length;
  const playReady=".trial-prices .tariff";
  const disabled="document.querySelector('#play-send')?.disabled";
  const cleared="document.querySelector('#play-key')?.value===''&&!document.querySelector('#billable')?.checked";
  const requestId='req-20270101-example';
  const receiptVisible="!!document.querySelector('.ledger-list details[open] .receipt-rates')";
  const submitTwice=async()=>await js("(()=>{const send=document.querySelector('#play-send');send?.click();send?.click()})()");
  const lookup=async ref=>{
    await fill('#request-id',ref);
    await click('.ledger-search .primary');
  };
  await check(k+'play-prices',await go(play,playReady));
  if(width===1440){
    await check(k+'play-first-fold',await js("(()=>{const b=document.querySelector('#play-send')?.getBoundingClientRect(),m=document.querySelector('#body')?.getBoundingClientRect();return !!b&&!!m&&b.top>=m.top&&b.bottom<=Math.min(m.bottom,innerHeight)})()"));
  }
  await fill('#play-prompt','Reply with the number 42.');
  await click('#billable');
  await click('#play-send');
  await check(k+'play-no-key',posted()===0&&await js(disabled+"&&!!document.querySelector('#play-key-hint')"));
  await click('#billable');
  await fill('#play-key','x'.repeat(97));
  await click('#play-send');
  await check(k+'play-no-consent',posted()===0&&await js(disabled));
  await click('#billable');
  await fill('#play-limit','4097');
  await check(k+'play-limit',posted()===0&&await js(disabled+"&&document.querySelector('#play-limit')?.getAttribute('aria-invalid')==='true'"));
  await fill('#play-limit','256');
  await check(k+'play-ready',await until("document.querySelector('#play-send')?.disabled===false",15));
  await submitTwice();
  await check(k+'play-one-request',await until("!!document.querySelector('#play-answer')?.textContent.trim()",20)&&posted()===1);
  await evidence(k+'play-one-request','play','试用返回与请求号','#play-answer');
  await check(k+'play-reset',await js(cleared));
  await check(k+'usage-ready',await go(usage,'.ledger-list summary'));
  await check(k+'usage-find',await js("document.querySelector('.ledger-search .primary')?.disabled===true"));
  await lookup(requestId);
  await check(k+'usage-open',await until(receiptVisible,20));
  await check(k+'usage-details',await js("(()=>{const row=document.querySelector('.ledger-list details[open]');return row?.querySelector('.receipt-id')?.textContent==='req-20270101-example'&&row.querySelector('.version')?.textContent==='rates-demo-01'&&row.querySelector('.ledger-amount')?.textContent.includes('$0.0055')&&row.querySelector('.ledger-amount')?.textContent.includes('USD')&&row.querySelectorAll('.receipt-rates>div').length===3&&!document.querySelector('#export-ledger')?.disabled})()"));
  await evidence(k+'usage-details','usage','已结算收据与成交价','.ledger-list details[open]');
  await click('.ledger-search .outline');
  await check(k+'usage-clear',await until("document.querySelector('#request-id')?.value===''&&!!document.querySelector('.ledger-list summary')&&!document.querySelector('.ledger-list details[open]')",20));
  if(width===320){
    for(const issue of ['budget','interrupt']){
      mode=issue;
      await go(play,playReady);
      await fill('#play-prompt','Fixture only');
      await fill('#play-key','x'.repeat(97));
      await click('#billable');
      await submitTwice();
      const warned=await until("!!document.querySelector('.trial-notice')?.textContent.trim()",20);
      await click('#play-send');
      await check(k+'play-'+issue,warned&&posted()===1&&await js(cleared+"&&!document.querySelector('#play-answer')"));
    }
    mode='ok';
    await go(usage,'.ledger-list summary');
    mode='notfound';
    await lookup('req-not-found');
    await check(k+'usage-not-found',await until("document.querySelector('.ledger-empty bdi')?.textContent==='req-not-found'&&!!document.querySelector('#export-ledger')?.disabled&&!document.querySelector('.receipt-rates')",20));
    mode='denied';
    await lookup('other-account-fixture');
    await check(k+'usage-denied',await until("!document.querySelector('.receipt-id,.receipt-rates,.ledger-empty,#export-ledger')&&!!document.querySelector('.signed-out')",20));
  }
  mode='ok';
}

}catch(e){await check(k+'charges-exception',false,String(e).slice(0,90));await send('Emulation.setScriptExecutionDisabled',{value:false})}
if(!process.env.P||process.env.P==='device-docs')try{
{
  mode = 'ok';
  const confirms = () => api.filter(x => x === 'POST /console/v1/deployments/confirm').length;
  const nodes = base + 'console/nodes/';
  await check(k+'devices-ready',await go(nodes,'.device-card .device-confirm'));
  await check(k+'devices-read-only',confirms()===0 && await js("document.querySelector('.device-card')?.innerText.includes('USD 0') && document.querySelectorAll('.device-storage dd').length>=3"));
  await click('.device-files summary');
  await check(k+'devices-checksums',await js("document.querySelector('.device-files')?.open && [...document.querySelectorAll('.device-files code')].filter(el=>/SHA-256.*[a-f0-9]{64}/.test(el.textContent)).length>=3"));
  await evidence(k+'devices-checksums','nodes','文件与校验值','.device-files');
  await click('.device-cancel');
  await check(k+'devices-cancel',confirms()===0 && await js("!!document.querySelector('.device-state[role=status]') && !document.querySelector('.device-confirm')"));
  await click('.device-refresh');
  await check(k+'devices-refresh',await until("!!document.querySelector('.device-confirm')",25) && confirms()===0);
  await js("(()=>{const btn=document.querySelector('.device-confirm');btn?.click();btn?.click()})()");
  await check(k+'devices-single-submit',await until("!!document.querySelector('.local-task')",25) && confirms()===1);
  if(width===320){
    for(const scenario of ['expired','low','denied']){
      mode=scenario;
      const state=await go(nodes,'.device-state');
      await check(k+'devices-block-'+scenario,state && confirms()===0 && await js("!document.querySelector('.device-confirm') && !document.querySelector('.local-task') && !!document.querySelector('.device-refresh:not(:disabled)')"));
    }
  }
  mode='ok';
}
{
  mode='ok';
  const docs=base+'docs/';
  await check(k+'docs-ready',await go(docs,'.api-guide .endpoint select.selectmodel option'));
  const paths=await js("[...document.querySelectorAll('.guide-steps a')].map(el=>el.pathname)");
  await check(k+'docs-steps',JSON.stringify(paths)===JSON.stringify(['console/keys/','models/','docs/chat/','console/usage/'].map(slug=>base+slug)));
  await check(k+'docs-origin',await js("document.querySelector('.api-guide .baseurl code')?.textContent===location.origin+'/v1'"));
  const model=await js("document.querySelector('.api-guide .endpoint select.selectmodel')?.value");
  const requestCode="document.querySelector('.api-guide pre[data-sample=\"0\"]')?.textContent";
  for(const [i,token] of ['curl -i','import requests','await fetch'].entries()){
    await click('.api-guide .snippet .codebar .tabs button:nth-child('+(i+1)+')');
    const code=await js(requestCode);
    await check(k+'docs-example-'+i,!!model && !!code && code.includes(token) && code.includes(model) && code.includes('BURNCLOUD_API_KEY') && code.includes('/v1/chat/completions'));
  }
  await press('.api-guide .doc > .snippet .codebar > button.link',width<768);
  await check(k+'docs-copy-request',await js("navigator.clipboard.readText().then(t=>t===("+requestCode+")).catch(()=>false)"));
  await click('.doc-response summary');
  await check(k+'docs-reply',await js("document.querySelector('.doc-response')?.open && !!document.querySelector('.doc-response .response-note') && JSON.parse(document.querySelector('.doc-response pre code').textContent).model===document.querySelector('.endpoint select').value"));
  await evidence(k+'docs-reply','docs','响应示例','.doc-response');
  await click('.doc-stream summary');
  await check(k+'docs-stream',await js("document.querySelector('.doc-stream')?.open && document.querySelector('.doc-stream pre')?.textContent.includes('curl -iN') && /\"stream\"\\s*:\\s*true/.test(document.querySelector('.doc-stream pre').textContent)"));
  await click('.doc-recovery summary');
  await check(k+'docs-original-id',await js("document.querySelector('.doc-recovery')?.open && document.querySelector('.doc-recovery pre')?.textContent.includes('/v1/requests/$BURNCLOUD_REQUEST_ID') && document.querySelector('.doc-recovery')?.innerText.includes('X-Request-ID')"));
  await click('.guide-steps li:nth-child(3) a');
  await check(k+'docs-deeplink',await until("location.pathname==="+JSON.stringify(docs+'chat/')+" && new URLSearchParams(location.search).get('model')==="+JSON.stringify(model)+" && !!document.querySelector('.api-guide .doc-stream')",25));
  await check(k+'docs-no-write',!api.some(a=>a.startsWith('POST ')));
  if(width===320){
    for(const scenario of ['empty','down']){
      mode=scenario;
      const ready=await go(docs+'chat/','.model-template');
      await check(k+'docs-template-'+scenario,ready && await js("!!document.querySelector('.model-template') && !document.querySelector('.doc .actions a[href*=\"console/play\"]') && "+requestCode+".includes('MODEL_ID')"));
    }
    mode='ok';
    await check(k+'docs-list',await go(docs+'models/','.api-guide .codebar .tabs button') && (await js(requestCode)).includes('/v1/models'));
    await check(k+'docs-auth',await go(docs+'auth/','.api-guide .doc .outline') && await js("document.querySelector('.api-guide .doc pre')?.textContent.includes('Bearer $BURNCLOUD_API_KEY')"));
    await check(k+'docs-errors',await go(docs+'errors/','.doc-recovery') && await js("document.querySelector('.api-guide .errors')?.textContent.includes('404')"));
  }
  mode='ok';
}

}catch(e){await check(k+'device-docs-exception',false,String(e).slice(0,90));await send('Emulation.setScriptExecutionDisabled',{value:false})}
if(!process.env.P||process.env.P==='shared')try{
{
  mode='ok';
  const pathIs=route=>'location.pathname==='+JSON.stringify(route);
  const fits="document.documentElement.scrollWidth<=innerWidth+1 && [...document.querySelectorAll('#body,#top,#modal[open]')].every(e=>e.scrollWidth<=e.clientWidth+1)";
  const touch=width<768;
  const docs=base+'docs/', chat=docs+'chat/';
  const model="new URLSearchParams(location.search).get('model')==='qwen-3.5'";
  const currentRoute=route=>pathIs(route)+" && document.querySelector('link[rel=canonical]')?.href==='https://www.burncloud.com'+location.pathname";
  const focus="document.activeElement?.id==='body'";
  const checkShared=(name,ok)=>check(k+'shared-'+name,ok);
  const waitFor=expr=>until(expr,28);
  const topTargets=touch?'#locale,#top #tint,#top .menu':'#locale,#top #tint';
  await checkShared('ready',await go(docs+'?model=qwen-3.5','.endpoint select.selectmodel option'));
  await checkShared('touch-targets',await js(fits+" && [...document.querySelectorAll("+JSON.stringify(topTargets)+")].filter(e=>{const r=e.getBoundingClientRect();return r.width>=44&&r.height>=44&&r.left>=0&&r.right<=innerWidth+1}).length==="+(touch?3:2)));
  const oldColor=await js('document.documentElement.dataset.color');
  await click('#tint');
  const day=oldColor!=='day';
  const switched="document.documentElement.dataset.color==="+JSON.stringify(day?'day':'night')+" && document.querySelector('#tint')?.getAttribute('aria-pressed')==="+JSON.stringify(String(day));
  await checkShared('theme',await js(switched));
  for(const [code,prefix] of [[lang==='en'?'zh-cn':'en',lang==='en'?'/zh-cn/':'/'],[lang,base]]){
    const opened=await press('#locale',touch);
    await checkShared('locale-open-'+code,opened && await waitFor("!!document.querySelector('#locale[aria-expanded=true]') && !!document.querySelector('#modal[open] .regions [aria-current=page]') && "+fits));
    await click('#modal[open] .regions a[href="'+prefix+'docs/?model=qwen-3.5"]');
    await checkShared('locale-'+code,await waitFor(currentRoute(prefix+'docs/')+' && '+model+' && '+switched+" && document.documentElement.dataset.code==="+JSON.stringify(code)+" && !document.querySelector('#modal[open]') && document.querySelector('#locale')?.getAttribute('aria-expanded')==='false'"));
  }
  await click('#tint');
  await checkShared('restore-theme',await js('document.documentElement.dataset.color==='+JSON.stringify(oldColor)));
  const setPosition=async y=>{
    await js("document.getElementById('body').scrollTop="+y);
    await wait(280);
    return js("document.getElementById('body').scrollTop");
  };
  const at=y=>"Math.abs(document.getElementById('body').scrollTop-"+y+")<=1";
  const fromY=await setPosition(165);
  await click('.side a[href*="/docs/chat/"]');
  await checkShared('new-page',await waitFor(currentRoute(chat)+' && '+model+' && '+focus+' && '+at(0)));
  const toY=await setPosition(91);
  await js('history.back()');
  await checkShared('back-position',fromY>0 && await waitFor(currentRoute(docs)+' && '+at(fromY)+' && '+focus));
  await js('history.forward()');
  await checkShared('forward-position',toY>0 && await waitFor(currentRoute(chat)+' && '+at(toY)+' && '+focus));
  if(touch){
    await click('#top .menu');
    await checkShared('menu',await waitFor("!!document.querySelector('#top .menu[aria-expanded=true]') && !!document.querySelector('#modal[open] .main-links a[aria-current=page][href$=\"/docs/\"]') && "+fits));
    await click('#modal[open] .main-links a[href$="/node/"]');
  }else{
    await click('#top .nav a.node-nav');
  }
  await checkShared('nav-node',await waitFor(currentRoute(base+'node/')+" && !document.querySelector('#modal[open]') && !!document.querySelector('#top .node-nav[aria-current=page]') && "+focus));
  const terms='.site-links a[href$="/terms/"]';
  const alert="#nav-retry[role=alert]";
  mode='offline';
  await click(terms);
  await checkShared('retry-offer',await waitFor(pathIs(base+'node/')+" && document.querySelectorAll('#nav-retry[role=alert] button').length===2 && document.querySelector('#nav-retry button')?.textContent==="+JSON.stringify(lang==='en'?'Retry':'重试')+' && '+fits));
  await click(alert+' button:last-child');
  await checkShared('retry-close',await js(pathIs(base+'node/')+" && !document.querySelector('#nav-retry')"));
  await click(terms);
  await waitFor("!!document.querySelector('#nav-retry button')");
  mode='ok';
  await click(alert+' button:first-child');
  await checkShared('retry-recover',await waitFor(currentRoute(base+'terms/')+" && !!document.querySelector('.policy-reader .doc') && !document.querySelector('#nav-retry') && "+focus));
  await click('.site-links a[href$="/privacy/"]');
  await checkShared('privacy',await waitFor(currentRoute(base+'privacy/')+" && !!document.querySelector('.policy-reader .doc a[href$=\"/contact/\"]') && "+fits));
  await click('.policy-reader .doc a[href$="/contact/"]');
  await checkShared('contact',await waitFor(currentRoute(base+'contact/')+" && !!document.querySelector('address a[href^=\"mailto:\"]') && !!document.querySelector('address a[href^=\"tel:\"]') && "+fits));
  await js("document.querySelector('.skip-content')?.focus()");
  await click('.skip-content');
  await checkShared('skip',await waitFor(focus+" && location.hash==='#body'"));
  await checkShared('read-only',api.every(x=>x.startsWith('GET ')));
  await checkShared('404',await go('/404.html','.missing .recovery') && await js("document.querySelector('meta[name=robots]')?.content==='noindex' && [...document.querySelectorAll('.recovery a')].map(a=>a.pathname).join(',')==='/,/zh-cn/' && "+fits));
  await click('.missing summary');
  await checkShared('404-locales',await js("document.querySelectorAll('.missing details[open] a[lang]').length>=18 && !!document.querySelector('.missing details a[dir=rtl]') && "+fits));
  await evidence(k+'404-locales','missing','展开语言入口','.missing summary');
  if(width===320){
    await checkShared('amber',await go(base+'contact/?theme=amber','#tube #tint') && await js("document.documentElement.dataset.color==='amber'"));
    await click('.site-links a[href*="/privacy/"]');
    await checkShared('amber-route',await waitFor(pathIs(base+'privacy/')+" && location.search==='?theme=amber' && document.documentElement.dataset.color==='amber' && !!document.querySelector('#tube #tint')"));
    await send('Emulation.setScriptExecutionDisabled',{value:true});
    try{
      for(const [name,route,selector] of [
        ['contact',base+'contact/','.policy-reader address a[href^="mailto:"]'],
        ['terms',base+'terms/','.site-links a[href="'+base+'privacy/"]'],
        ['docs',docs,'.api-guide .doc-stream pre code'],
        ['console',base+'console/','.no-script a[href="'+base+'login/"]'],
        ['404','/404.html','.missing .recovery a[href="'+base+'"]']
      ]){
        await send('Page.navigate',{url:origin+route});
        let found=false;
        for(let i=0;i<20&&!found;i++){
          await wait(90);
          const {root}=await send('DOM.getDocument',{depth:0});
          if(root.documentURL!==origin+route)continue;
          const {nodeId}=await send('DOM.querySelector',{nodeId:root.nodeId,selector}).catch(()=>({nodeId:0}));
          found=nodeId>0;
        }
        await checkShared('noscript-'+name,found);
      }
    }finally{
      await send('Emulation.setScriptExecutionDisabled',{value:false});
    }
  }
  mode='ok';
}

}catch(e){await check(k+'shared-exception',false,String(e).slice(0,90));await send('Emulation.setScriptExecutionDisabled',{value:false})}
  }else{
  for(const slug of pages){
   const spec=metadata.pages[slug];
   const route=slug==='missing'?'/404.html':base+spec.route;
   mode='ok';
   let ready=await go(route,spec.selector);
   if(ready&&spec.route.startsWith('console/'))ready=await until("!document.querySelector('.signed-out') && !!document.querySelector('.dash:not(#dash)')",18);
   if(ready&&['docs','chat'].includes(slug))ready=await until("!!document.querySelector('.doc select.selectmodel option')",18);
   await js('document.fonts.ready.then(()=>true)');await wait(180);
   if(await js("!!document.querySelector('#key-once') || [...document.querySelectorAll('input[type=password]')].some(x=>x.value)"))throw Error('Unexpected sensitive screen');
   const measure=await js(`(()=>{
    const b=document.getElementById('body')||document.scrollingElement;
    b.scrollTo({top:0,behavior:'instant'});
    return {w:innerWidth,h:innerHeight,lang:document.documentElement.lang,route:location.pathname,
     overflow:document.documentElement.scrollWidth-innerWidth,mainOverflow:b.scrollWidth-b.clientWidth,
     max:b.scrollHeight-b.clientHeight,visible:b.clientHeight,
     metricY:document.querySelector('.dash .stats b')?.getBoundingClientRect().top,
     sendBottom:document.querySelector('.dash #play-send')?.getBoundingClientRect().bottom};
   })()`);
   const files=[],name=slug+'/'+k+stage;
   fs.mkdirSync(output+'/'+slug,{recursive:true});
   for(let i=0;i<24;i++){
    const y=Math.min(measure.max,i*Math.max(130,measure.visible-55));
    await js("(document.getElementById('body')||document.scrollingElement).scrollTo({top:"+y+",behavior:'instant'})");
    await wait(105);
    const scrollTop=await js("(document.getElementById('body')||document.scrollingElement).scrollTop");
    const file=name+'-'+String(i+1).padStart(2,'0')+'.png';
    const png=Buffer.from((await send('Page.captureScreenshot',{format:'png',fromSurface:true})).data,'base64');
    if(png.readUInt32BE(16)!==width||png.readUInt32BE(20)!==height)throw Error('Screenshot dimensions');
    fs.writeFileSync(output+'/'+file,png);
    files.push({path:file,scrollTop,sha256:createHash('sha256').update(png).digest('hex')});
    if(y>=measure.max)break;
   }
   const good=ready && !errors.length && measure.route===route && (slug==='missing'||measure.lang.toLowerCase().startsWith(lang))
    && (stage==='before'||(measure.w===width&&measure.overflow<=1&&measure.mainOverflow<=1)) && Math.abs(files.at(-1).scrollTop-measure.max)<2 && api.every(v=>v.startsWith('GET '));
   fs.writeFileSync(output+'/'+name+'.json',JSON.stringify({version:version.product,stage,slug,lang,width,height,ready,good,measure,files,api,errors:errors.length},null,2));
   console.log(good?'OK':'FAIL',name,files.length,good?'':JSON.stringify({measure,ready,api,errors:errors.length}));
   if(!good)process.exitCode=1;
  }
  }
 }
 if(stage==='flows'){if(errors.length)await check('runtime-final',false,errors.length);fs.writeFileSync(output+'/complete.json',JSON.stringify({done:true,total:tests.length,states:stateShots.length}))}
 console.log('Assertions',tests.length,tests.filter(x=>x.ok).length,'passed');
 if(tests.some(x=>!x.ok))process.exitCode=1;
} finally {ws?.close();p.kill();server.close();server.closeAllConnections()}
