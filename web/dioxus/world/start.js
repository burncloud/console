import init,{paint_world,paint_signal} from '/pkg/burn.js';
// Browser scheduling and capability adapters. All drawing and components live in Rust.
let frame=0, animation=0,last=-1,observed;
function scan(duration,fan=false){
 cancelAnimationFrame(animation);
 if(matchMedia('(prefers-reduced-motion: reduce)').matches)return;
 const start=performance.now();
 const animate=now=>{
    const t=Math.min(1,Math.max(0,(now-start)/duration));
    paint_signal(t,fan);
    if(t<1)animation=requestAnimationFrame(animate)
 };
 animation=requestAnimationFrame(animate)
}
const resize=new ResizeObserver(()=>{if(last>=0)paint_world(last)});
function redraw(route){
  cancelAnimationFrame(frame);
  frame=requestAnimationFrame(()=>{
    const dialog=document.getElementById('modal');
    if(dialog&&!dialog.open)dialog.showModal();
    const canvas=document.getElementById('world');
    if(!canvas)return;
    if(canvas!==observed){resize.disconnect();resize.observe(canvas);observed=canvas}
    const index=Number(route);
    paint_world(index);
    if(last!==index){scan(last<0?1750:720,last<0);last=index}
  })
}
function day(offset){
 const date=new Date();
 date.setDate(date.getDate()-offset);
 return [date.getFullYear(),String(date.getMonth()+1).padStart(2,'0'),String(date.getDate()).padStart(2,'0')].join('-')
}
window.burnBridge=(action,value)=>{
 switch(action){
   case 'appearance':return appearance.set(appearance.read());
   case 'theme':storage.set('appearance',value);appearance.set(value);break;
   case 'auto':storage.set('language','');location.assign(localPath(browserRegion(),value));break;
   case 'language':if(regions.includes(value))storage.set('language',value);break;
   case 'redraw':redraw(value);break;
   case 'scan':scan(1100);break;
   case 'go':if(/^\/(?!\/)/.test(value))location.assign(value);break;
   case 'replace':if(/^\/(?!\/)/.test(value))location.replace(value);break;
   case 'load':return storage.get('preview');
   case 'store':storage.set('preview',value);break;
   case 'clear':storage.set('preview','');break;
   case 'now':return String(Date.now());
   case 'id':return crypto.randomUUID();
   case 'offset':return String(-new Date().getTimezoneOffset());
   case 'day':return day(Number(value));
   case 'filter':{
     const date=new URL(location.href).searchParams.get('day');
     return /^\d{4}-\d{2}-\d{2}$/.test(date)?date:''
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
     navigator.clipboard.writeText(value).catch(()=>window.prompt('Copy',value));return 'ok'
   }
   case 'csv':{
     const a=document.createElement('a');
     a.href=URL.createObjectURL(new Blob(['\ufeff',value],{type:'text/csv;charset=utf-8'}));
     a.download='BurnCloud-'+day(0)+'.csv';a.click();setTimeout(()=>URL.revokeObjectURL(a.href),2500);break
   }
 }
 return ''
};
window.addEventListener('pageshow',e=>{if(e.persisted)location.reload()});
window.addEventListener('keydown',e=>{
 if(e.ctrlKey||e.metaKey||e.altKey||document.querySelector('dialog[open]'))return;
 const f=['F1','F2','F3','F4'].indexOf(e.key);
 if(f>=0){e.preventDefault();location.assign(localPath(locale,['','models','pricing','docs'][f]));return}
 if(e.key==='/'&&!/INPUT|TEXTAREA|SELECT/.test(e.target.tagName)){
    const input=document.querySelector('#command,#search');if(input){e.preventDefault();input.focus();input.select()}
 }
});
window.addEventListener('resize',()=>{if(last>=0)redraw(last)});
try{await init()}catch(error){
 if(document.documentElement.dataset.auth==='pending')document.documentElement.dataset.auth='out';
 throw error;
}
