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
async function openPage(url,push){
  const target=new URL(url,location.href);
  if(!ready||target.origin!==location.origin){location.assign(target.href);return}
  const ticket=++visit;
  const reply=await fetch(target.href,{credentials:'same-origin',headers:{Accept:'text/html'}});
  if(ticket!==visit)return;
  if(!reply.ok){location.assign(target.href);return}
  const doc=new DOMParser().parseFromString(await reply.text(),'text/html');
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
  if(push)history.pushState({spa:true},'',target.href);
  last=-1;
  navigate(Number(main.dataset.region||0),main.dataset.route||'');
  scrollTo(0,0);
}
function localTarget(anchor){
  if(!anchor||anchor.target&&anchor.target!=='_self'||anchor.hasAttribute('download'))return null;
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
  if(!ready && new URL(location.href).searchParams.get('theme')==='amber')url.searchParams.set('theme','amber');
  if(url.pathname===location.pathname&&url.search===location.search&&url.hash)return;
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
