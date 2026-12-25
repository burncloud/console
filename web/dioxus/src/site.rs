//! Browser script for the static Dioxus site. Pages work without WebAssembly.
pub(crate) const SCRIPT: &str = r#"
const root=document.documentElement;
const main=document.getElementById('main');
const route=main?.dataset.route||'';
const text=(key)=>main?.dataset[key]||'';
const localePath=(slug)=>{const code=root.dataset.code||'en';const clean=String(slug||'').replace(/^\/+|\/+$/g,'');return '/'+(code==='en'?'':code+'/')+(clean?clean+'/':'')};
const money=(nanos)=>{const n=BigInt(nanos||0);const abs=n<0n?-n:n;let frac=(abs%1000000000n).toString().padStart(9,'0');while(frac.endsWith('0')&&frac.length>2)frac=frac.slice(0,-1);return (n<0n?'−':'')+'$'+(abs/1000000000n).toString()+'.'+frac};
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
function dialog(id,title,body){let node=document.getElementById(id);if(!node){node=document.createElement('dialog');node.id=id;node.innerHTML='<div class="pophead"><h2></h2><button type="button" aria-label="close">×</button></div><div class="popbody"></div>';document.body.append(node);node.querySelector('button').onclick=()=>node.close()}node.querySelector('h2').textContent=title;node.querySelector('.popbody').replaceChildren(body);if(!node.open)node.showModal()}
function menu(){const nav=document.createElement('nav');nav.className='menu-list main-links';document.querySelectorAll('#top .nav a, #top .login, #top .reg, #top .console-link').forEach(link=>nav.append(link.cloneNode(true)));dialog('site-menu',document.getElementById('locale')?.getAttribute('aria-label')||'BurnCloud',nav)}
function languages(){const modal=document.getElementById('modal');if(modal&&!modal.open)modal.showModal();modal?.querySelector('.pophead button')?.addEventListener('click',()=>modal.close())}
function theme(){const next=root.dataset.color==='day'?'false,false,false':'false,true,false';try{localStorage.setItem('bc26:appearance',next)}catch{}if(typeof appearance!=='undefined')appearance.set(next)}
function copyButtons(){document.querySelectorAll('.baseurl button, .codebar button, .account-id button').forEach(button=>button.addEventListener('click',async()=>{const value=button.closest('.baseurl,.snippet,.account-id,.model-id')?.querySelector('code,pre')?.textContent||'';try{await navigator.clipboard.writeText(value);button.textContent=text('copied')||button.textContent}catch{window.prompt(text('copy')||'Copy',value)}}))}
function docsTabs(){document.querySelectorAll('.codebar .tabs').forEach(tabs=>{const snippet=tabs.closest('.snippet');tabs.querySelectorAll('button').forEach((button,index)=>button.addEventListener('click',()=>{tabs.querySelectorAll('button').forEach(item=>item.setAttribute('aria-pressed',String(item===button)));snippet?.querySelectorAll('pre[data-sample]').forEach(pre=>{pre.hidden=pre.dataset.sample!==String(index)})}))})}
function parseCatalog(data){
  const map=new Map();
  for(const row of Array.isArray(data?.prices)?data.prices:[]){
    if(!row||typeof row.model!=='string')continue;
    map.set(row.model,[...(map.get(row.model)||[]),row]);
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
  if(!offers.length){status.textContent=text('available');if(trial)trial.disabled=true;return}
  const select=document.createElement('select');
  select.className='selectmodel';select.id='model';select.dir='ltr';
  const chosen=new URL(location.href).searchParams.get('model');
  offers.forEach(offer=>select.append(new Option(offer.id,offer.id,false,offer.id===chosen)));
  status.replaceWith(select);
  if(trial){trial.disabled=false;trial.onclick=()=>{location.assign(localePath('console/play')+'?model='+encodeURIComponent(select.value))}}
  document.querySelectorAll('.try .step').forEach((button,index)=>{
    button.onclick=()=>{select.selectedIndex=(select.selectedIndex+(index?1:offers.length-1))%offers.length};
  });
}
function tariff(offer){
  const box=document.createElement('div');
  box.className='tariff';
  [['input','uncached'],['cached_input','cached'],['output','output']].forEach(([key,label])=>{
    box.insertAdjacentHTML('beforeend','<span></span>');
    box.lastElementChild.append((text(label)||label)+' ');
    box.lastElementChild.insertAdjacentHTML('beforeend','<b dir="ltr"></b>');
    box.lastElementChild.querySelector('b').textContent=rate(offer,key);
  });
  return box;
}
function quantity(value){
  return /^\d{1,10}$/.test(value)&&Number(value)<=1000000000?Number(value):null;
}
function estimate(offer,counts){
  const totals=offer.tiers.map(tier=>{
    const sum=counts[0]*Number(tier.input)+counts[1]*Number(tier.cached_input)+counts[2]*Number(tier.output);
    return Math.ceil(sum/1000000);
  }).filter(n=>Number.isFinite(n));
  if(!totals.length)return '—';
  const low=Math.min(...totals),high=Math.max(...totals);
  return low===high?money(low):money(low)+' – '+money(high);
}
function refreshEstimate(page,offers){
  const select=page.querySelector('select.selectmodel');
  const inputs=[...page.querySelectorAll('input.qty')];
  const output=page.querySelector('#estimate');
  const offer=offers.find(item=>item.id===select?.value)||offers[0];
  const counts=inputs.map(input=>quantity(input.value));
  if(!offer||counts.some(n=>n===null)){if(output)output.textContent='—';return}
  if(output)output.textContent=estimate(offer,counts);
}
function fillPricing(page,offers){
  const heading=page.querySelector('.heading');
  heading.querySelector('h1').textContent=text('pricing');
  page.replaceChildren(heading);
  page.insertAdjacentHTML('beforeend','<div class="estimator quote"><div class="calcSelect"><label></label><select class="selectmodel" dir="ltr"></select></div></div><p class="subtext"></p><h2></h2><div class="price-scroll"><table class="price-table rates"><thead><tr><th></th><th></th><th></th><th></th></tr></thead><tbody></tbody></table></div>');
  const estimator=page.querySelector('.estimator');
  estimator.querySelector('label').textContent=text('model');
  const select=estimator.querySelector('select');
  offers.forEach(offer=>select.append(new Option(offer.id,offer.id)));
  [['uncached','1000000'],['cached','0'],['output','250000']].forEach(([label,value])=>{
    estimator.insertAdjacentHTML('beforeend','<label></label>');
    const wrap=estimator.lastElementChild;
    wrap.append((text(label)||label)+' · Token');
    wrap.insertAdjacentHTML('beforeend','<input class="qty" inputmode="numeric" maxlength="10" dir="ltr">');
    wrap.querySelector('input').value=value;
  });
  estimator.insertAdjacentHTML('beforeend','<div class="estimate"><small></small><output id="estimate" dir="ltr"></output></div>');
  estimator.querySelector('small').textContent=(text('estimate')||'')+' / USD';
  page.querySelector('.subtext').textContent=text('disclaimer');
  page.querySelector('h2').textContent=text('rate');
  [text('model'),text('uncached'),text('cached'),text('output')].forEach((label,i)=>{page.querySelectorAll('th')[i].textContent=label});
  offers.forEach((offer,index)=>{
    const row=page.querySelector('tbody').insertRow();
    if(index===0)row.className='active';
    row.insertAdjacentHTML('beforeend','<td><button dir="ltr"></button></td>');
    row.querySelector('button').textContent=offer.id;
    row.querySelector('button').onclick=()=>{select.value=offer.id;refreshEstimate(page,offers)};
    [['input','uncached'],['cached_input','cached'],['output','output']].forEach(([key,label])=>{
      row.insertAdjacentHTML('beforeend','<td><span class="rate-label" aria-hidden="true"></span><bdi dir="ltr"></bdi></td>');
      row.lastElementChild.querySelector('.rate-label').textContent=text(label);
      row.lastElementChild.querySelector('bdi').textContent=rate(offer,key);
    });
  });
  const sync=()=>refreshEstimate(page,offers);
  select.addEventListener('change',sync);
  estimator.querySelectorAll('input.qty').forEach(input=>input.addEventListener('input',sync));
  sync();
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
  cards.className='cards';cards.id='results';
  offers.forEach(offer=>{
    const article=document.createElement('article');
    article.className='model-card';
    article.innerHTML='<div class="card-title"><h2 dir="ltr"></h2></div><div class="card-acts"><a class="outline"></a></div>';
    article.querySelector('h2').textContent=offer.id;
    article.insertBefore(tariff(offer),article.querySelector('.card-acts'));
    const trial=article.querySelector('a');
    trial.href=localePath('console/play')+'?model='+encodeURIComponent(offer.id);
    trial.textContent=text('trial');
    cards.append(article);
  });
  page.querySelector('#catalog-status')?.replaceWith(cards);
  page.querySelector('.subtext')?.remove();
}
async function markSession(){
  if(route==='ops')return;
  const features=await api('/console/v1/features');
  if(features.data?.signed){
    document.querySelectorAll('#top .login, #top .reg').forEach(node=>{
      if(node.classList.contains('login')){node.href=localePath('console/profile');node.textContent=text('settings')||node.textContent}
      else node.remove();
    });
    root.dataset.auth='in';
  }else root.dataset.auth='out';
}
async function catalog(){
  await markSession();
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
function statusLabel(status){return status==='active'?text('enabled'):status==='disabled'?text('disabled'):status==='revoked'?text('revoked'):status||''}
function when(ms){return ms?new Date(Number(ms)).toLocaleString():''}
function pager(node,prev,next){if(!node)return;node.replaceChildren();[['←',prev],['→',next]].forEach(([label,fn])=>{if(!fn)return;const button=document.createElement('button');button.className='outline';button.type='button';button.textContent=label;button.onclick=fn;node.append(button)})}
function note(list,message,secret){list.insertAdjacentHTML('afterbegin',secret?'<div class="prompt"><p></p><code dir="ltr"></code></div>':'<p role="alert"></p>');list.firstElementChild.querySelector('p')?list.firstElementChild.querySelector('p').textContent=message:list.firstElementChild.textContent=message;if(secret)list.firstElementChild.querySelector('code').textContent=secret}
async function loadKeys(user,pageNo){
  const page=document.getElementById('console-app'),list=page.querySelector('#key-list'),confirm=page.querySelector('#key-confirm');
  const keys=await api('/console/v1/keys?page='+pageNo);
  list.replaceChildren();confirm.hidden=true;
  if(!keys.ok){list.textContent=text('error');return}
  (keys.data?.keys||[]).forEach(item=>{
    list.insertAdjacentHTML('beforeend','<div class="table-head key-actions"><details><summary></summary><code dir="ltr"></code><p></p></details></div>');
    const row=list.lastElementChild;
    row.querySelector('summary').textContent=(item.prefix||'')+'… · '+statusLabel(item.status);
    row.querySelector('code').textContent=item.key_id||'';
    row.querySelector('p').textContent=when(item.created_at);
    if(item.status!=='active')return;
    [[true,text('disable')],[false,text('revoke')]].forEach(([disable,title])=>{
      const button=document.createElement('button');button.className='link';button.type='button';button.textContent=title;
      button.onclick=()=>{
        confirm.hidden=false;confirm.replaceChildren();
        confirm.insertAdjacentHTML('beforeend','<h2></h2><label dir="ltr"><input maxlength="8" autocomplete="off"></label><div class="actions"><button class="primary" type="button"></button><button class="outline" type="button"></button></div>');
        confirm.querySelector('h2').textContent=title;confirm.querySelector('label').prepend((item.prefix||'')+' → ');
        const input=confirm.querySelector('input'),go=confirm.querySelector('.primary');
        go.textContent=text('confirm');go.disabled=true;confirm.querySelector('.outline').textContent=text('close');
        confirm.querySelector('.outline').onclick=()=>{confirm.hidden=true};
        input.oninput=()=>{go.disabled=input.value!==item.prefix};
        go.onclick=async()=>{if(input.value!==item.prefix)return;const reply=await api('/console/v1/keys/'+(disable?'disable':'revoke'),'POST',{key_id:item.key_id,prefix:item.prefix},user.csrf);if(!reply.ok){note(list,text('error'));return}await loadKeys(user,pageNo)};
      };
      row.append(button);
    });
  });
  pager(page.querySelector('#key-pager'),pageNo>0?()=>loadKeys(user,pageNo-1):null,keys.data?.has_next?()=>loadKeys(user,pageNo+1):null);
}
async function issueKey(user){
  const list=document.querySelector('#key-list'),features=await api('/console/v1/features');
  let issued;
  if(features.data?.identity_v2){
    const operation=crypto.randomUUID();
    issued=await api('/console/v2/keys','POST',{operation},user.csrf);
    if(!issued.ok||!(issued.data?.plaintext||issued.data?.key)){
      const receipt=await api('/console/v2/keys/receipt','POST',{operation},user.csrf);
      await loadKeys(user,0);
      note(list,receipt.data?.key_id?text('receipt'):text('error'),receipt.data?.key_id||'');
      list.firstElementChild.id='receipt';
      return;
    }
  }else issued=await api('/console/v1/keys','POST',{},user.csrf);
  const secret=issued.data?.plaintext||issued.data?.key;
  if(!secret){note(list,text('error'));return}
  note(list,text('create'),secret);
}
async function loadLedger(page,since,until,cursor,stack){
  const ledger=await api('/console/v1/ledger?since='+since+'&until='+until+'&limit=50'+(cursor?'&cursor='+encodeURIComponent(cursor):''));
  const box=page.querySelector('#ledger');box.replaceChildren();
  if(!ledger.ok){box.textContent=text('error');return}
  (ledger.data?.entries||[]).forEach(item=>{
    box.insertAdjacentHTML('beforeend','<details><summary><bdi></bdi><bdi></bdi></summary><code dir="ltr"></code></details>');
    const details=box.lastElementChild;
    details.querySelector('summary bdi').textContent=(item.kind||'')+' · '+(item.model||'—');
    details.querySelectorAll('summary bdi')[1].textContent=money(item.amount||0);
    details.querySelector('code').textContent=(when(item.at)?when(item.at)+' · ':'')+String(item.reference||'');
    [['uncached',item.input_tokens],['cached',item.cached_input_tokens],['output',item.output_tokens]].forEach(([label,count])=>{if(count==null)return;details.insertAdjacentHTML('beforeend','<p></p>');details.lastElementChild.textContent=text(label)+' · '+count});
  });
  const next=ledger.data?.next_cursor;
  pager(page.querySelector('#ledger-pager'),stack.length?()=>{const prev=stack.pop();loadLedger(page,since,until,prev,stack)}:null,next?()=>{stack.push(cursor||'');loadLedger(page,since,until,next,stack)}:null);
}
async function loadConsole(user){
  document.querySelector('.signed-out')?.setAttribute('hidden','');
  const page=document.getElementById('console-app');
  if(!page)return;
  page.hidden=false;
  page.querySelector('#console-user').textContent=user.username||'';
  page.querySelector('#logout').onclick=async()=>{await api('/console/v1/session','DELETE',{},user.csrf);location.assign(localePath('login'))};
  if(route==='console/keys'){
    page.querySelector('#create-key').onclick=()=>issueKey(user);
    await loadKeys(user,0);
    return;
  }
  if(route==='console/profile'){
    const pref=await api('/console/v1/settings/customer-type');
    page.querySelector('#console-account').textContent=user.account||'';
    const box=page.querySelector('#pref-list');
    const names=[box.dataset.cheap,box.dataset.stable,box.dataset.quality];
    ['cheapest','stable','quality'].forEach((choice,index)=>{
      box.insertAdjacentHTML('beforeend','<button type="button"></button>');
      const button=box.lastElementChild;
      button.textContent=names[index]||choice;
      button.setAttribute('aria-pressed',String(pref.data?.customer_type===choice));
      button.onclick=async()=>{await api('/console/v1/settings/customer-type','PUT',{customer_type:choice},user.csrf);location.reload()};
    });
    return;
  }
  if(route==='console/play'){
    const select=document.createElement('select');
    select.className='selectmodel';select.id='model';
    parseCatalog((await api('/console/v1/catalog')).data).forEach(offer=>select.append(new Option(offer.id,offer.id)));
    const chosen=new URL(location.href).searchParams.get('model');
    if(chosen)select.value=chosen;
    page.querySelector('#play-model')?.append(select);
    const funds=await api('/console/v1/balance');
    if(funds.data?.available!=null)page.querySelector('#play-funds').textContent=text('funds')+' · '+money(funds.data.available);
    const status=page.querySelector('#play-status');
    page.querySelector('#play-send').onclick=async()=>{
      const key=page.querySelector('#play-key');
      const prompt=page.querySelector('#play-prompt').value;
      if(!page.querySelector('#billable').checked){status.textContent=text('charge');return}
      if(!key.value){status.textContent=text('key');return}
      if(!select.value){status.textContent=text('model');return}
      if(!prompt.trim()){status.textContent=text('message');return}
      status.textContent='';
      const reply=await api('/console/v1/play','POST',{key:key.value,model:select.value,prompt,max_tokens:256},user.csrf);
      key.value='';
      page.querySelector('#billable').checked=false;
      page.querySelector('#play-answer').textContent=reply.data?.answer||text('error');
      if(!reply.ok)status.textContent=text('error');
    };
    return;
  }
  const now=Date.now(),since=now-7*86400000;
  const [balance,usage]=await Promise.all([api('/console/v1/balance'),api('/console/v1/usage?since='+since+'&until='+now)]);
  if(balance.data?.available!=null)page.querySelector('#stat-funds').textContent=money(balance.data.available);
  if(balance.data?.held!=null)page.querySelector('#stat-held').textContent=money(balance.data.held);
  if(usage.data?.amount!=null)page.querySelector('#stat-spend').textContent=money(usage.data.amount);
  await loadLedger(page,since,now,'',[]);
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
        for needle in ["/console/v1/catalog","/console/v1/session","credentials:'same-origin'","fillPricing","data-sample","console-app","text('uncached')","markSession","estimator quote","refreshEstimate","/console/v2/keys","text('charge')","disable':'revoke","next_cursor"] {
            assert!(SCRIPT.contains(needle), "{needle}");
        }
        assert!(!SCRIPT.contains("wasm") && !SCRIPT.contains("/pkg/"));
    }
}
