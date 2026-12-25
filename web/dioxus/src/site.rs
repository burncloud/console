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
  const modal=document.getElementById('modal');
  if(modal&&!modal.open)modal.showModal();
  modal?.querySelector('.pophead button')?.addEventListener('click',()=>modal.close());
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
  document.querySelectorAll('.codebar .tabs').forEach(tabs=>{
    const snippet=tabs.closest('.snippet');
    tabs.querySelectorAll('button').forEach((button,index)=>{
      button.addEventListener('click',()=>{
        tabs.querySelectorAll('button').forEach(item=>item.setAttribute('aria-pressed',String(item===button)));
        snippet?.querySelectorAll('pre[data-sample]').forEach(pre=>{
          pre.hidden=pre.dataset.sample!==String(index);
        });
      });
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
    status.textContent=text('reload');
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
function tariff(offer){
  const box=document.createElement('div');
  box.className='tariff';
  [['input','uncached'],['cached_input','cached'],['output','output']].forEach(([key,label])=>{
    const span=document.createElement('span');
    span.append(document.createTextNode((text(label)||label)+' '));
    const value=document.createElement('b');
    value.dir='ltr';
    value.textContent=rate(offer,key);
    span.append(value);
    box.append(span);
  });
  return box;
}
function fillPricing(page,offers){
  page.id='pricing-page';
  page.replaceChildren();
  const heading=document.createElement('div');
  heading.className='heading';
  heading.innerHTML='<h1></h1>';
  heading.querySelector('h1').textContent=document.querySelector('h1')?.textContent||text('rate');
  const table=document.createElement('table');
  table.className='price-table rates';
  table.innerHTML='<thead><tr><th></th><th></th><th></th><th></th></tr></thead><tbody></tbody>';
  const heads=table.querySelectorAll('th');
  [text('model'),text('uncached'),text('cached'),text('output')].forEach((label,i)=>{heads[i].textContent=label});
  offers.forEach((offer,index)=>{
    const row=document.createElement('tr');
    if(index===0)row.className='active';
    const name=document.createElement('td');
    name.innerHTML='<button dir="ltr"></button>';
    name.querySelector('button').textContent=offer.id;
    row.append(name);
    [['input','uncached'],['cached_input','cached'],['output','output']].forEach(([key,label])=>{
      const cell=document.createElement('td');
      cell.innerHTML='<span class="rate-label" aria-hidden="true"></span><bdi dir="ltr"></bdi>';
      cell.querySelector('.rate-label').textContent=text(label);
      cell.querySelector('bdi').textContent=rate(offer,key);
      row.append(cell);
    });
    table.querySelector('tbody').append(row);
  });
  const note=document.createElement('p');
  note.className='subtext';
  note.textContent=text('disclaimer');
  const title=document.createElement('h2');
  title.textContent=text('rate');
  const scroll=document.createElement('div');
  scroll.className='price-scroll';
  scroll.append(table);
  page.append(heading,note,title,scroll);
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
    fillPricing(page,offers);
    return;
  }
  if(route.startsWith('models/'))return;
  const cards=document.createElement('div');
  cards.className='cards';
  cards.id='results';
  offers.forEach(offer=>{
    const article=document.createElement('article');
    article.className='model-card';
    article.innerHTML='<div class="card-title"><h2 dir="ltr"></h2></div><div class="card-acts"></div>';
    article.querySelector('h2').textContent=offer.id;
    article.insertBefore(tariff(offer),article.querySelector('.card-acts'));
    const trial=document.createElement('a');
    trial.className='outline';
    trial.href=localePath('console/play')+'?model='+encodeURIComponent(offer.id);
    trial.textContent=text('trial');
    article.querySelector('.card-acts').append(trial);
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
  document.querySelector('.signed-out')?.setAttribute('hidden','');
  const page=document.getElementById('console-app');
  if(!page)return;
  page.hidden=false;
  page.querySelector('#console-user').textContent=user.username||'';
  page.querySelector('#logout').onclick=async()=>{
    await api('/console/v1/session','DELETE',{},user.csrf);
    location.assign(localePath('login'));
  };
  if(route==='console/keys'){
    const keys=await api('/console/v1/keys?page=0');
    const list=page.querySelector('#key-list');
    page.querySelector('#create-key').onclick=async()=>{
      const issued=await api('/console/v1/keys','POST',{},user.csrf);
      const secret=issued.data?.plaintext||issued.data?.key;
      if(secret){
        const box=document.createElement('div');
        box.className='prompt';
        box.innerHTML='<p></p><code dir="ltr"></code>';
        box.querySelector('p').textContent=text('create');
        box.querySelector('code').textContent=secret;
        list.prepend(box);
      }
    };
    (keys.data?.keys||[]).forEach(item=>{
      const row=document.createElement('div');
      row.className='table-head key-actions';
      row.innerHTML='<details><summary></summary><code dir="ltr"></code></details>';
      row.querySelector('summary').textContent=(item.prefix||'')+'… · '+(item.status||'');
      row.querySelector('code').textContent=item.key_id||'';
      list.append(row);
    });
    return;
  }
  if(route==='console/profile'){
    const pref=await api('/console/v1/settings/customer-type');
    page.querySelector('#console-account').textContent=user.account||'';
    const box=page.querySelector('#pref-list');
    const names=[box.dataset.cheap,box.dataset.stable,box.dataset.quality];
    ['cheapest','stable','quality'].forEach((choice,index)=>{
      const button=document.createElement('button');
      button.type='button';
      button.textContent=names[index]||choice;
      button.setAttribute('aria-pressed',String(pref.data?.customer_type===choice));
      button.onclick=async()=>{
        await api('/console/v1/settings/customer-type','PUT',{customer_type:choice},user.csrf);
        location.reload();
      };
      box.append(button);
    });
    return;
  }
  if(route==='console/play'){
    const catalogReply=await api('/console/v1/catalog');
    const offers=parseCatalog(catalogReply.data);
    const select=document.createElement('select');
    select.className='selectmodel';
    select.id='model';
    offers.forEach(offer=>{
      const option=document.createElement('option');
      option.value=offer.id;
      option.textContent=offer.id;
      select.append(option);
    });
    const chosen=new URL(location.href).searchParams.get('model');
    if(chosen)select.value=chosen;
    page.querySelector('#play-model')?.append(select);
    const funds=await api('/console/v1/balance');
    if(funds.data?.available!=null)page.querySelector('#play-funds').textContent=text('funds')+' · '+money(funds.data.available);
    page.querySelector('#play-send').onclick=async()=>{
      const key=page.querySelector('#play-key');
      const prompt=page.querySelector('#play-prompt').value;
      if(!page.querySelector('#billable').checked||!key.value||!prompt.trim()||!select.value)return;
      const reply=await api('/console/v1/play','POST',{key:key.value,model:select.value,prompt,max_tokens:256},user.csrf);
      key.value='';
      page.querySelector('#play-answer').textContent=reply.data?.answer||text('error');
    };
    return;
  }
  const now=Date.now();
  const since=now-7*86400000;
  const [balance,usage,ledger]=await Promise.all([
    api('/console/v1/balance'),
    api('/console/v1/usage?since='+since+'&until='+now),
    api('/console/v1/ledger?since='+since+'&until='+now+'&limit=50')
  ]);
  if(balance.data?.available!=null)page.querySelector('#stat-funds').textContent=money(balance.data.available);
  if(balance.data?.held!=null)page.querySelector('#stat-held').textContent=money(balance.data.held);
  if(usage.data?.amount!=null)page.querySelector('#stat-spend').textContent=money(usage.data.amount);
  (ledger.data?.entries||[]).forEach(item=>{
    const details=document.createElement('details');
    details.innerHTML='<summary><bdi></bdi><bdi></bdi></summary><code dir="ltr"></code>';
    details.querySelector('summary bdi').textContent=(item.kind||'')+' · '+(item.model||'—');
    details.querySelectorAll('summary bdi')[1].textContent=money(item.amount||0);
    details.querySelector('code').textContent=String(item.reference||'');
    page.querySelector('#ledger')?.append(details);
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
        assert!(SCRIPT.contains("fillPricing"));
        assert!(SCRIPT.contains("data-sample"));
        assert!(SCRIPT.contains("console-app"));
        assert!(SCRIPT.contains("text('uncached')"));
    }
}
