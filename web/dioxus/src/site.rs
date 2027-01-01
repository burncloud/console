//! Browser entry for the SSR site. WebAssembly starts once; later pages reuse it.
pub(crate) const SCRIPT: &str = r#"
import init,{navigate,paint_world,paint_signal} from '/pkg/burn.js';
let frame=0,animation=0,last=-1,observed,ready=false,visit=0;
function scan(duration,fan=false){
  cancelAnimationFrame(animation);
  if(matchMedia('(prefers-reduced-motion: reduce)').matches)return;
  const start=performance.now();
  const animate=now=>{
    const t=Math.min(1,Math.max(0,(now-start)/duration));
    paint_signal(t,fan);
    if(t<1)animation=requestAnimationFrame(animate);
  };
  animation=requestAnimationFrame(animate);
}
const resize=new ResizeObserver(()=>{if(last>=0)paint_world(last)});
function redraw(route){
  cancelAnimationFrame(frame);
  frame=requestAnimationFrame(()=>{
    const canvas=document.getElementById('world');
    if(!canvas)return;
    if(canvas!==observed){resize.disconnect();resize.observe(canvas);observed=canvas}
    const index=Number(route);
    paint_world(index);
    if(last!==index){
      const inset=canvas.hasAttribute('data-inset');
      scan(inset?1150:(last<0?1750:720),!inset&&last<0);
      last=index;
    }
  });
}
function day(offset){
  const date=new Date();
  date.setDate(date.getDate()-offset);
  return [date.getFullYear(),String(date.getMonth()+1).padStart(2,'0'),String(date.getDate()).padStart(2,'0')].join('-');
}
function copyMeta(doc){
  document.title=doc.title;
  const keep=node=>node.matches('title,meta[name],meta[property],link[rel=canonical],link[rel=alternate],script[type="application/ld+json"]');
  document.head.querySelectorAll('title,meta[name],meta[property],link[rel=canonical],link[rel=alternate],script[type="application/ld+json"]').forEach(node=>node.remove());
  doc.head.querySelectorAll('title,meta[name],meta[property],link[rel=canonical],link[rel=alternate],script[type="application/ld+json"]').forEach(node=>{
    if(keep(node))document.head.append(node.cloneNode(true));
  });
  for(const name of ['lang','dir','data-code','data-city','data-geo','data-long','data-script']){
    const value=doc.documentElement.getAttribute(name);
    if(value==null)document.documentElement.removeAttribute(name);
    else document.documentElement.setAttribute(name,value);
  }
}
let restoring=false;
function rememberScroll(){
  if(restoring)return;
  const y=document.getElementById('body')?.scrollTop||0;
  if(history.state?.readY!==y)history.replaceState({...history.state,readY:y},'');
}
let scrollTimer;
document.addEventListener('scroll',e=>{
  if(e.target.id!=='body'||restoring)return;
  clearTimeout(scrollTimer);
  scrollTimer=setTimeout(rememberScroll,160);
},true);
function positionPage(ticket,y){
  const end=performance.now()+1800;
  const stop=()=>{if(ticket===visit)restoring=false};
  restoring=true;
  for(const type of ['wheel','touchstart','keydown'])window.addEventListener(type,stop,{once:true,passive:true});
  let focused=false;
  function place(){
    const body=document.getElementById('body');
    if(ticket!==visit||!restoring||!body){
      for(const type of ['wheel','touchstart','keydown'])window.removeEventListener(type,stop);
      return;
    }
    if(!focused){body.focus({preventScroll:true});focused=true}
    body.scrollTop=y;
    if(Math.abs(body.scrollTop-y)<1||performance.now()>=end)stop();
    requestAnimationFrame(place);
  }
  requestAnimationFrame(()=>requestAnimationFrame(place));
}
function pageError(target,push){
  const zh=document.documentElement.dataset.code==='zh-cn';
  const banner=document.createElement('div');
  banner.id='nav-retry';
  banner.setAttribute('role','alert');
  banner.textContent=zh?'页面加载失败，请检查网络。':'Page unavailable. Check your connection.';
  const retry=document.createElement('button');
  retry.textContent=zh?'重试':'Retry';
  retry.onclick=()=>openPage(target.href,push);
  const close=document.createElement('button');
  close.textContent=zh?'关闭':'Close';
  close.onclick=()=>banner.remove();
  banner.append(retry,close);
  (document.querySelector('dialog[open]')||document.body).append(banner);
}
async function openPage(url,push){
  const target=new URL(url,location.href);
  if(!ready||target.origin!==location.origin){location.assign(target.href);return}
  document.getElementById('nav-retry')?.remove();
  clearTimeout(scrollTimer);
  restoring=false;
  const ticket=++visit;
  const y=push?0:history.state?.readY||0;
  let doc;
  try{
    const reply=await fetch(target.href,{credentials:'same-origin',headers:{Accept:'text/html'}});
    if(ticket!==visit)return;
    if(!reply.ok){
      if(reply.status>=500)throw new Error('unavailable');
      location.assign(target.href);return
    }
    doc=new DOMParser().parseFromString(await reply.text(),'text/html');
  }catch{
    if(ticket!==visit)return;
    if(!push){location.replace(target.href);return}
    pageError(target,push);
    return;
  }
  if(ticket!==visit)return;
  const next=doc.getElementById('main');
  const main=document.getElementById('main');
  if(!next||!main){location.assign(target.href);return}
  copyMeta(doc);
  document.querySelector('.customer-menu[open]')?.removeAttribute('open');
  // Section-specific SSR rules also apply after in-page navigation.
  document.head.querySelectorAll('style[data-section]').forEach(node=>node.remove());
  doc.head.querySelectorAll('style[data-section]').forEach(node=>document.head.append(node.cloneNode(true)));
  document.body.dataset.page=doc.body.dataset.page;
  main.dataset.region=next.dataset.region||'0';
  main.dataset.route=next.dataset.route||'';
  if(push){rememberScroll();history.pushState({spa:true,readY:0},'',target.href)}
  last=-1;
  navigate(Number(main.dataset.region||0),main.dataset.route||'');
  positionPage(ticket,y);
}
function localTarget(anchor){
  if(!anchor||anchor.classList.contains('skip-content')||anchor.target&&anchor.target!=='_self'||anchor.hasAttribute('download'))return null;
  const url=new URL(anchor.href,location.href);
  if(url.origin!==location.origin||url.protocol!==location.protocol)return null;
  if(url.pathname.startsWith('/downloads/')||url.pathname.startsWith('/console/v1')||url.pathname.startsWith('/ops/v1')||url.pathname.startsWith('/pkg/'))return null;
  return url;
}
document.addEventListener('click',event=>{
  if(event.defaultPrevented||event.button!==0||event.metaKey||event.ctrlKey||event.shiftKey||event.altKey)return;
  const anchor=event.target.closest?.('a[href]');
  const url=localTarget(anchor);
  if(!url)return;
  if(new URL(location.href).searchParams.get('theme')==='amber')url.searchParams.set('theme','amber');
  if(url.pathname===location.pathname&&url.search===location.search&&url.hash)return;
  if(url.pathname!==location.pathname&&url.hash)return;
  event.preventDefault();
  openPage(url.href,true);
});
window.addEventListener('popstate',()=>openPage(location.href,false));
window.burnBridge=(action,value)=>{
  switch(action){
    case 'modal':{
      const dialog=document.getElementById('modal');
      if(dialog&&!dialog.open)dialog.showModal();
      break
    }
    case 'appearance':return appearance.set(appearance.read());
    case 'theme':storage.set('appearance',value);appearance.set(value);break;
    case 'auto':storage.set('language','');openPage(localPath(browserRegion(),value),true);break;
    case 'language':if(regions.includes(value))storage.set('language',value);break;
    case 'redraw':redraw(value);break;
    case 'scan':scan(1100);break;
    case 'go':if(/^\/(?!\/)/.test(value))openPage(value,true);break;
    case 'load':return storage.get('preview');
    case 'store':storage.set('preview',value);break;
    case 'clear':storage.set('preview','');break;
    case 'now':return String(Date.now());
    case 'id':return crypto.randomUUID();
    case 'offset':return String(-new Date().getTimezoneOffset());
    case 'day':return day(Number(value));
    case 'filter':{
      const date=new URL(location.href).searchParams.get('day');
      return /^\d{4}-\d{2}-\d{2}$/.test(date)?date:'';
    }
    case 'filter-date':{
      const url=new URL(location.href);
      if(value)url.searchParams.set('day',value);else url.searchParams.delete('day');
      history.replaceState(null,'',url);
      break
    }
    case 'email':return document.getElementById('email')?.reportValidity()?'ok':'';
    case 'otp':return String(100000+crypto.getRandomValues(new Uint32Array(1))[0]%900000);
    case 'copy':{
      if(!navigator.clipboard?.writeText)return '';
      navigator.clipboard.writeText(value).catch(()=>window.prompt('Copy',value));
      return 'ok'
    }
    case 'csv':{
      const a=document.createElement('a');
      a.href=URL.createObjectURL(new Blob(['\ufeff',value],{type:'text/csv;charset=utf-8'}));
      a.download='BurnCloud-'+day(0)+'.csv';a.click();setTimeout(()=>URL.revokeObjectURL(a.href),2500);break
    }
  }
  return ''
};
window.addEventListener('pageshow',event=>{if(event.persisted)location.reload()});
window.addEventListener('keydown',event=>{
  if(event.ctrlKey||event.metaKey||event.altKey||document.querySelector('dialog[open]'))return;
  const slot=['F1','F2','F3','F4'].indexOf(event.key);
  if(slot>=0){event.preventDefault();openPage(localPath(document.documentElement.dataset.code||'en',['','models','pricing','docs'][slot]),true);return}
  if(event.key==='/'&&!/INPUT|TEXTAREA|SELECT/.test(event.target.tagName)){
    const input=document.querySelector('#command,#search');
    if(input){event.preventDefault();input.focus();input.select()}
  }
});
window.addEventListener('resize',()=>{if(last>=0)redraw(last)});
// Let the mounted Dioxus handler own the single POST. Keep the native SSR fallback.
document.addEventListener('submit',event=>{
  if(ready && event.target.matches('#customer-auth #auth'))event.preventDefault();
},true);
await init();
ready=true;
"#;

#[cfg(test)]
mod tests {
    use super::SCRIPT;

    #[test]
    fn page_recovery_is_limited_to_navigation() {
        for marker in [
            "history.state?.readY",
            "document.getElementById('body')",
            "pageError(target,push)",
            "ticket!==visit",
            "anchor.hasAttribute('download')",
        ] {
            assert!(SCRIPT.contains(marker));
        }
        let read = SCRIPT.split_once("async function openPage").unwrap().1;
        let read = read.split_once("function localTarget").unwrap().0;
        assert_eq!(read.matches("fetch(").count(), 1);
        assert!(!read.contains("POST"));
    }

    #[test]
    fn browser_script_starts_wasm_once_and_navigates_in_place() {
        for needle in [
            "/pkg/burn.js",
            "paint_world",
            "paint_signal",
            "navigate(",
            "pushState",
            "ticket!==visit",
            "application/ld+json",
            "1750",
        ] {
            assert!(SCRIPT.contains(needle), "{needle}");
        }
    }
}
