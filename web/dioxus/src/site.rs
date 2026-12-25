//! Browser script for the static Dioxus site. Pages work without WebAssembly.
pub(crate) const SCRIPT: &str = r#"
const root=document.documentElement;
const main=document.getElementById('main');
const route=main?.dataset.route||'';
const text=(key)=>main?.dataset[key]||'';
const localePath=(slug)=>{
  const code=root.dataset.code||'en';
  const clean=String(slug||'').replace(/^\/+|\/+$/g,'');
  return '/'+(code==='en'?'':code+'/')+(clean?clean+'/':'');
};
const money=(nanos)=>{
  const n=BigInt(nanos||0);
  const sign=n<0n?'−':'';
  const abs=n<0n?-n:n;
  const whole=abs/1000000000n;
  let frac=(abs%1000000000n).toString().padStart(9,'0');
  while(frac.endsWith('0')&&frac.length>2)frac=frac.slice(0,-1);
  return sign+'$'+whole.toString()+'.'+frac;
};
async function api(path,method='GET',body,csrf){
  const headers={};
  if(body!==undefined)headers['Content-Type']='application/json';
  if(csrf)headers['X-Console-CSRF']=csrf;
  const reply=await fetch(path,{method,credentials:'same-origin',cache:'no-store',headers,body:body===undefined?undefined:JSON.stringify(body)});
  const raw=await reply.text();
  let data=null;
  try{data=raw?JSON.parse(raw):null}catch{data=null}
  return {ok:reply.ok,status:reply.status,data,raw};
}
function dialog(id,title,body){
  let node=document.getElementById(id);
  if(!node){
    node=document.createElement('dialog');
    node.id=id;
    node.innerHTML='<div class="pophead"><h2></h2><button type="button" aria-label="close">×</button></div><div class="popbody"></div>';
    document.body.append(node);
    node.querySelector('button').onclick=()=>node.close();
  }
  node.querySelector('h2').textContent=title;
  node.querySelector('.popbody').replaceChildren(body);
  if(!node.open)node.showModal();
}
function menu(){
  const nav=document.createElement('nav');
  nav.className='menu-list main-links';
  document.querySelectorAll('#top .nav a, #top .login, #top .reg, #top .console-link').forEach(link=>{
    const a=link.cloneNode(true);
    nav.append(a);
  });
  dialog('site-menu',document.getElementById('locale')?.getAttribute('aria-label')||'BurnCloud',nav);
}
function languages(){
  const nav=document.createElement('nav');
  nav.className='menu-list regions';
  document.querySelectorAll('link[rel=alternate][hreflang]').forEach(link=>{
    if(link.hreflang==='x-default')return;
    const a=document.createElement('a');
    a.href=new URL(link.href).pathname;
    a.hreflang=link.hreflang;
    a.lang=link.hreflang;
    a.innerHTML='<strong>'+link.hreflang+'</strong>';
    if(link.hreflang===root.lang)a.setAttribute('aria-current','page');
    a.onclick=()=>{try{localStorage.setItem('bc26:language',(link.hreflang.split('-')[0]==='zh'?(link.hreflang.toLowerCase().includes('tw')||link.hreflang.toLowerCase().includes('hant')?'zh-tw':'zh-cn'):link.hreflang.split('-')[0].toLowerCase()))}catch{}};
    nav.append(a);
  });
  dialog('site-locale',document.getElementById('locale')?.textContent||'Language',nav);
}
function theme(){
  const next=root.dataset.color==='day'?'false,false,false':'false,true,false';
  try{localStorage.setItem('bc26:appearance',next)}catch{}
  if(typeof appearance!=='undefined')appearance.set(next);
}
function copyButtons(){
  document.querySelectorAll('.baseurl button, .codebar button, .account-id button').forEach(button=>{
    button.addEventListener('click',async()=>{
      const host=button.closest('.baseurl,.snippet,.account-id,.model-id');
      const value=host?.querySelector('code,pre')?.textContent||'';
      try{await navigator.clipboard.writeText(value);button.textContent=text('copied')||button.textContent}catch{window.prompt(text('copy')||'Copy',value)}
    });
  });
}
function docsTabs(){
  document.querySelectorAll('.codebar .tabs button').forEach(button=>{
    button.addEventListener('click',()=>{
      button.parentElement.querySelectorAll('button').forEach(item=>item.setAttribute('aria-pressed',String(item===button)));
    });
  });
}
function parseCatalog(data){
  const rows=Array.isArray(data?.prices)?data.prices:[];
  const map=new Map();
  for(const row of rows){
    if(!row||typeof row.model!=='string')continue;
    const list=map.get(row.model)||[];
    list.push(row);
    map.set(row.model,list);
  }
  return [...map.entries()].map(([id,tiers])=>({id,tiers}));
}
function rate(offer,key){
  const values=offer.tiers.map(row=>Number(row[key])).filter(n=>Number.isFinite(n)&&n>0);
  if(!values.length)return '—';
  const low=Math.min(...values),high=Math.max(...values);
  return low===high?money(low):money(low)+' – '+money(high);
}
function fillHome(offers){
  const status=document.getElementById('catalog-status');
  const trial=document.querySelector('.try .primary');
  if(!status)return;
  if(!offers.length){
    status.textContent=text('available');
    if(trial)trial.disabled=true;
    return;
  }
  const select=document.createElement('select');
  select.className='selectmodel';
  select.id='model';
  select.dir='ltr';
  const chosen=new URL(location.href).searchParams.get('model');
  offers.forEach(offer=>{
    const option=document.createElement('option');
    option.value=offer.id;
    option.textContent=offer.id;
    if(offer.id===chosen)option.selected=true;
    select.append(option);
  });
  status.replaceWith(select);
  if(trial){
    trial.disabled=false;
    trial.onclick=()=>{location.assign(localePath('console/play')+'?model='+encodeURIComponent(select.value))};
  }
  document.querySelectorAll('.try .step').forEach((button,index)=>{
    button.onclick=()=>{
      const next=(select.selectedIndex+(index?1:offers.length-1))%offers.length;
      select.selectedIndex=next;
    };
  });
}
function fillMarket(offers){
  const page=document.getElementById('catalog-page')||document.querySelector('section.page');
  if(!page||!route.startsWith('models')&&route!=='pricing')return;
  if(!offers.length){
    const status=document.getElementById('catalog-status');
    if(status)status.textContent=text('available');
    return;
  }
  if(route==='pricing'){
    page.querySelector('#catalog-status')?.remove();
    return;
  }
  if(route.startsWith('models/'))return;
  const cards=document.createElement('div');
  cards.className='cards';
  cards.id='results';
  offers.forEach(offer=>{
    const article=document.createElement('article');
    article.className='model-card';
    article.innerHTML='<div class="card-title"><h2 dir="ltr"></h2></div><div class="tariff"></div><div class="card-acts"></div>';
    article.querySelector('h2').textContent=offer.id;
    const tariff=article.querySelector('.tariff');
    [['input','uncached'],['cached_input','cached'],['output','output']].forEach(([key])=>{
      const span=document.createElement('span');
      span.innerHTML='<b dir="ltr"></b>';
      span.querySelector('b').textContent=rate(offer,key);
      tariff.append(span);
    });
    const acts=article.querySelector('.card-acts');
    const trial=document.createElement('a');
    trial.className='outline';
    trial.href=localePath('console/play')+'?model='+encodeURIComponent(offer.id);
    trial.textContent=text('trial')||'Try';
    acts.append(trial);
    cards.append(article);
  });
  page.querySelector('#catalog-status')?.replaceWith(cards);
  page.querySelector('.subtext')?.remove();
}
async function catalog(){
  if(route.startsWith('console')||route==='login'||route==='register'||route==='ops')return;
  const reply=await api('/console/v1/catalog');
  const offers=reply.ok?parseCatalog(reply.data):[];
  if(!reply.ok){
    const status=document.getElementById('catalog-status');
    if(status)status.textContent=text('reload');
    return;
  }
  if(!route)fillHome(offers);
  fillMarket(offers);
  const features=await api('/console/v1/features');
  if(features.data?.signed){
    document.querySelectorAll('#top .login, #top .reg').forEach(node=>{
      if(node.classList.contains('login')){node.href=localePath('console/profile');node.textContent=document.querySelector('#top .console-link')?.textContent||node.textContent}
      else node.remove();
    });
    root.dataset.auth='in';
  }else root.dataset.auth='out';
}
function hint(message,error){
  const node=document.getElementById('hint');
  if(!node)return;
  node.textContent=message;
  node.classList.toggle('auth-error',Boolean(error));
  node.setAttribute('role',error?'alert':'status');
}
async function submitAuth(form,ops){
  const username=form.querySelector('#username')?.value||'';
  const password=form.querySelector('#password');
  const secret=password?.value||'';
  if(password)password.value='';
  const signup=!ops&&route==='register';
  let path=ops?'/ops/v1/session':(signup?'/console/v1/register':'/console/v1/session');
  let body={username,password:secret};
  if(signup){
    const features=await api('/console/v1/features');
    if(features.data?.identity_v2){
      path='/console/v2/register';
      body.operation=crypto.randomUUID();
    }
  }
  const reply=await api(path,'POST',body,'login');
  if(reply.ok){
    location.assign(ops?localePath('ops'):localePath('console'));
    return;
  }
  if(reply.status===409)hint(text('taken'),true);
  else if(reply.status===401||reply.status===403)hint(text('signin'),true);
  else if(reply.status===429)hint(text('retry'),true);
  else hint(text('error'),true);
}
async function session(){
  const reply=await api(route==='ops'?'/ops/v1/session':'/console/v1/session');
  return reply.ok?reply.data:null;
}
function signedOut(){
  return document.querySelector('.signed-out');
}
async function loadConsole(user){
  const page=document.querySelector('section.page');
  if(!page)return;
  page.classList.remove('signed-out','pending');
  page.innerHTML='<div class="heading"><h1></h1></div><div class="banner"><bdi class="customer-name"></bdi><span role="status"></span><button class="link" type="button" id="logout"></button></div><div class="pane"><nav class="side"></nav><div class="dash" id="dash"></div></div>';
  page.querySelector('h1').textContent=document.querySelector('#top .console-link')?.textContent||'Console';
  page.querySelector('.customer-name').textContent=user.username||'';
  page.querySelector('#logout').textContent=text('logout');
  const side=page.querySelector('.side');
  ['console','console/play','console/usage','console/keys','console/profile'].forEach(slug=>{
    const a=document.createElement('a');
    a.href=localePath(slug);
    a.textContent=slug==='console'?(document.querySelector('#top .console-link')?.textContent||slug):slug.split('/').pop();
    if(slug===route)a.setAttribute('aria-current','page');
    side.append(a);
  });
  page.querySelector('#logout').onclick=async()=>{
    await api('/console/v1/session','DELETE',{},user.csrf);
    location.assign(localePath('login'));
  };
  const dash=page.querySelector('#dash');
  if(route==='console/keys'){
    const keys=await api('/console/v1/keys?page=0');
    const create=document.createElement('button');
    create.className='primary';
    create.textContent=text('register')? (document.querySelector('h1')?.textContent||'Create') : 'Create';
    create.onclick=async()=>{
      const issued=await api('/console/v1/keys','POST',{},user.csrf);
      const secret=issued.data?.plaintext||issued.data?.key;
      if(secret){
        const box=document.createElement('div');
        box.className='prompt';
        box.innerHTML='<p></p><code dir="ltr"></code>';
        box.querySelector('code').textContent=secret;
        dash.prepend(box);
      }
      loadConsole(user);
    };
    dash.append(create);
    (keys.data?.keys||[]).forEach(item=>{
      const row=document.createElement('div');
      row.className='table-head key-actions';
      row.innerHTML='<details><summary></summary><code dir="ltr"></code></details>';
      row.querySelector('summary').textContent=(item.prefix||'')+'… · '+(item.status||'');
      row.querySelector('code').textContent=item.key_id||'';
      dash.append(row);
    });
    return;
  }
  if(route==='console/profile'){
    const pref=await api('/console/v1/settings/customer-type');
    dash.innerHTML='<h2></h2><div class="model-id account-id"><code dir="ltr"></code></div><div class="tabs preferences"></div>';
    dash.querySelector('h2').textContent=document.querySelector('#top .console-link')?.textContent||'Settings';
    dash.querySelector('code').textContent=user.account||'';
    ['cheapest','stable','quality'].forEach(choice=>{
      const button=document.createElement('button');
      button.type='button';
      button.textContent=choice;
      button.setAttribute('aria-pressed',String(pref.data?.customer_type===choice));
      button.onclick=async()=>{
        await api('/console/v1/settings/customer-type','PUT',{customer_type:choice},user.csrf);
        loadConsole(user);
      };
      dash.querySelector('.preferences').append(button);
    });
    return;
  }
  if(route==='console/play'){
    const catalogReply=await api('/console/v1/catalog');
    const offers=parseCatalog(catalogReply.data);
    const model=new URL(location.href).searchParams.get('model')||offers[0]?.id||'';
    dash.innerHTML='<label>API key <input id="play-key" type="password" maxlength="97" autocomplete="off"></label><label>Prompt <textarea id="play-prompt" rows="4" maxlength="8192"></textarea></label><label><input id="billable" type="checkbox"> OK</label><button class="primary" id="play-send" type="button"></button><pre id="play-answer"></pre>';
    dash.querySelector('#play-send').textContent=text('trial')||'Send';
    dash.querySelector('#play-send').onclick=async()=>{
      const key=dash.querySelector('#play-key');
      const prompt=dash.querySelector('#play-prompt').value;
      if(!dash.querySelector('#billable').checked||!key.value||!prompt.trim()||!model)return;
      const reply=await api('/console/v1/play','POST',{key:key.value,model,prompt,max_tokens:256},user.csrf);
      key.value='';
      dash.querySelector('#play-answer').textContent=reply.data?.answer||text('error');
    };
    return;
  }
  const offset=-new Date().getTimezoneOffset();
  const now=Date.now();
  const since=now-7*86400000;
  const [balance,usage,ledger]=await Promise.all([
    api('/console/v1/balance'),
    api('/console/v1/usage?since='+since+'&until='+now),
    api('/console/v1/ledger?since='+since+'&until='+now+'&limit=50')
  ]);
  dash.innerHTML='<div class="stats"></div><div class="facts"></div><div class="records"></div>';
  const stats=dash.querySelector('.stats');
  [['available',balance.data?.available],['held',balance.data?.held],['spend',usage.data?.amount]].forEach(([label,value])=>{
    const cell=document.createElement('div');
    cell.innerHTML='<small></small><b dir="ltr"></b>';
    cell.querySelector('small').textContent=label;
    cell.querySelector('b').textContent=value==null?'—':money(value);
    stats.append(cell);
  });
  (ledger.data?.entries||ledger.data?.ledger||[]).forEach(item=>{
    const details=document.createElement('details');
    details.innerHTML='<summary><bdi></bdi><bdi></bdi></summary><code dir="ltr"></code>';
    details.querySelector('summary bdi').textContent=(item.kind||'')+' · '+(item.model||'—');
    details.querySelectorAll('summary bdi')[1].textContent=money(item.amount||0);
    details.querySelector('code').textContent=String(item.reference||'');
    dash.querySelector('.records').append(details);
  });
}
async function bootConsole(){
  if(route==='login'||route==='register'){
    const user=await session();
    if(user){location.replace(localePath('console'));return}
    const form=document.getElementById('auth');
    form?.addEventListener('submit',event=>{event.preventDefault();submitAuth(form,false)});
    return;
  }
  if(!route.startsWith('console'))return;
  const user=await session();
  if(!user)return;
  await loadConsole(user);
}
async function bootOps(){
  if(route!=='ops')return;
  const form=document.getElementById('auth');
  form?.addEventListener('submit',event=>{event.preventDefault();submitAuth(form,true)});
  const user=await api('/ops/v1/session');
  if(!user.ok)return;
  const access=await api('/ops/v1/access');
  const page=document.querySelector('section.page');
  if(!page)return;
  page.innerHTML='<div class="banner"><bdi></bdi><button class="link" type="button" id="logout"></button></div><div class="dash" id="dash"></div>';
  page.querySelector('bdi').textContent=(user.data?.username||'')+' · '+(access.data?.profile||'');
  page.querySelector('#logout').textContent=text('logout');
  page.querySelector('#logout').onclick=async()=>{
    await api('/ops/v1/session','DELETE',{},user.data?.csrf);
    location.reload();
  };
  const stats=await api('/ops/v1/stats?days=1&page=0');
  page.querySelector('#dash').textContent=stats.ok?JSON.stringify(stats.data):text('error');
}
document.getElementById('tint')?.addEventListener('click',theme);
document.getElementById('locale')?.addEventListener('click',languages);
document.querySelector('#top .menu')?.addEventListener('click',menu);
copyButtons();
docsTabs();
catalog();
bootConsole();
bootOps();
window.burnBridge=()=>'';
"#;

#[cfg(test)]
mod tests {
    use super::SCRIPT;

    #[test]
    fn browser_script_never_loads_wasm() {
        assert!(!SCRIPT.contains("wasm"));
        assert!(!SCRIPT.contains("/pkg/"));
        assert!(SCRIPT.contains("/console/v1/catalog"));
        assert!(SCRIPT.contains("/console/v1/session"));
        assert!(SCRIPT.contains("credentials:'same-origin'"));
    }
}
