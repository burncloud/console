/* Read browser preferences before paint. No geolocation, IP lookup or network call. */
const regions=['en','zh-cn','zh-tw','ja','ko','de','es','ar','fr','pt','ru','tr','pl','nl','it','vi','bg','fa'];
function matchLanguage(value){
  const tag=String(value||'').replaceAll('_','-').toLowerCase();
  const language=tag.split('-')[0];
  if(language==='zh')return /-(hant|tw|mo|hk)(-|$)/.test(tag)?'zh-tw':'zh-cn';
  return regions.includes(language)?language:null
}
function detectRegion(languages,zone){
  for(const lang of languages){const code=matchLanguage(lang);if(code)return code}
  return ({
    'Asia/Shanghai':'zh-cn','Asia/Taipei':'zh-tw','Asia/Hong_Kong':'zh-tw','Asia/Tokyo':'ja',
    'Asia/Seoul':'ko','Europe/Berlin':'de','Europe/Madrid':'es','Asia/Riyadh':'ar','Europe/Paris':'fr',
    'America/Sao_Paulo':'pt','Europe/Lisbon':'pt','Europe/Moscow':'ru','Europe/Istanbul':'tr','Europe/Warsaw':'pl',
    'Europe/Amsterdam':'nl','Europe/Rome':'it','Asia/Ho_Chi_Minh':'vi','Asia/Saigon':'vi','Europe/Sofia':'bg','Asia/Tehran':'fa'
  })[zone]||'en'
}
const browserRegion=()=>detectRegion(navigator.languages?.length?navigator.languages:[navigator.language],Intl.DateTimeFormat().resolvedOptions().timeZone);
const storage={
  get(k){try{return localStorage.getItem('bc26:'+k)||''}catch{return ''}},
  set(k,v){try{if(v)localStorage.setItem('bc26:'+k,v);else localStorage.removeItem('bc26:'+k)}catch{}}
};
const rootEl=document.documentElement;
const locale=rootEl.dataset.code;
function localPath(id,path){
  const p=path.replace(/^\/+|\/+$/g,'').replace(/^docs\/start$/,'docs');
  return '/'+(id==='en'?'':id+'/')+(p?p+'/':'')
}
function resolveRegion(){
 const dest=new URL(location.href);
 const manual=matchLanguage(dest.searchParams.get('lang'));
 const pref=matchLanguage(storage.get('language'));
 const legacy=dest.hash.match(/^#\/([a-zA-Z0-9_./-]*)$/);
 const clean=dest.pathname.split('/').filter(Boolean);
 if(regions.includes(clean[0]))clean.shift();
 if(clean.at(-1)==='index.html')clean.pop();
 const route=legacy?legacy[1]:clean.join('/');
 if(route.includes('..'))return;
 const autoEntry=dest.pathname==='/'&&!legacy&&!dest.hash&&!document.referrer.startsWith(location.origin+'/');
 const target=manual||(autoEntry?(pref||browserRegion()):locale);
 if(manual)storage.set('language',manual);
 if(legacy)dest.hash='';
 if(dest.searchParams.has('lang'))dest.searchParams.delete('lang');
 dest.pathname=localPath(target,route);
 if(dest.href!==location.href)location.replace(dest.href);
}
resolveRegion();
if(/(^|\/)console(\/|$)/.test(location.pathname))rootEl.dataset.auth='pending';
window.addEventListener('hashchange',()=>{if(location.hash.startsWith('#/'))resolveRegion()});
const appearance={
  locale,
  get modern(){return rootEl.dataset.edition==='modern'},
  get color(){return rootEl.dataset.color},
  read(){
    let old={};
    try{old=JSON.parse(localStorage.getItem('burncloud:appearance:v1')||'{}')||{}}catch{}
    return storage.get('appearance')||[(old.edition==='phosphor'),old.modern==='day',old.phosphor==='green'].join(',')
  },
  set(opts){
    const [retro,light,green]=opts.split(',').map(s=>s==='true');
    rootEl.dataset.edition=retro?'phosphor':'modern';
    rootEl.dataset.color=retro?(green?'green':'amber'):(light?'day':'night');
    document.querySelector('meta[name="theme-color"]').content=({night:'#080e1c',day:'#f9fbff',amber:'#160f08',green:'#0b130f'})[this.color];
    return (retro?'p':'m')+(light?'d':'n')+(green?'g':'a')
  }
};
appearance.set(appearance.read());
