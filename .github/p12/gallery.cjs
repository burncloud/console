'use strict';
const fs = require('node:fs');
const path = require('node:path');
const {createHash} = require('node:crypto');
const root = path.resolve('report');
fs.mkdirSync(root, {recursive: true});
function read(file) {
  try { return JSON.parse(fs.readFileSync(path.join(root, file), 'utf8')) }
  catch { return null }
}
const manifest = read('meta.json');
const meta = manifest || {base:'',pages:{}};
const pages = Object.keys(meta.pages || {});
const labels = {before:'改版前',after:'独立 PR',integrated:'八项集成'};
const widths = [1440,390,320], languages = ['zh-cn','en'];
const versions = new Set();
const issues = [];
const missing = [];
const totals = () => ({expected:0,pairs:0,good:0,afterGood:0,integrated:0,integratedGood:0,png:0,beforePng:0,afterPng:0,integratedPng:0});
const summary = {...totals(),base:meta.base,byPage:{},missing,issues};
if (!manifest) missing.push('meta.json');
const esc = v => String(v ?? '').replace(/[&<>"']/g, c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const short = value => esc(String(value || '').slice(0,8));
const numeric = v => Number.isFinite(v) ? Math.round(v) : null;
const pill = (ok,label) => '<span class="pill '+(ok?'yes':'review')+'">'+esc(label)+'</span>';
function shots(name, stage, dims, count) {
  const file = name+stage+'.json', data=read(file);
  const list = [];
  let intact = true;
  if(!data || !Array.isArray(data.files) || data.files.length===0){
    missing.push(file);
    return {available:false,ok:false,n:0,stage,html:'<p class="unavailable">未采集此状态</p>',stats:'',file:''};
  }
  if(data.version)versions.add(data.version);
  for(const f of data.files){
    const src = String(f.path || '').replace(/^(\.\/)?report\//,'');
    if(!/^[a-zA-Z0-9_./-]+\.png$/.test(src) || src.startsWith('/') || src.split('/').includes('..')){
      issues.push({file,reason:'invalid path'}); intact=false;continue;
    }
    let png;
    try{png=fs.readFileSync(path.join(root,src))}
    catch{missing.push(src);intact=false;continue}
    if(!png.length || png.toString('hex',0,8)!=='89504e470d0a1a0a' || png.length<24){
      issues.push({file:src,reason:'invalid PNG'});intact=false;continue;
    }
    if(!f.sha256 || createHash('sha256').update(png).digest('hex')!==String(f.sha256).toLowerCase()){
      issues.push({file:src,reason:'sha256 mismatch'});intact=false;
    }
    list.push({src,x:png.readUInt32BE(16),y:png.readUInt32BE(20),offset:numeric(f.scrollTop)});
  }
  count.png += list.length;
  count[stage+'Png'] += list.length;
  const m = data.measure || {};
  const stats = [];
  const max = Math.max(0,numeric(m.overflow) ?? 0,numeric(m.mainOverflow) ?? 0);
  if(numeric(m.overflow)!==null || numeric(m.mainOverflow)!==null)stats.push('横向溢出 '+max+' px');
  if(numeric(m.metricY)!==null)stats.push('首项指标距顶部 '+numeric(m.metricY)+' px');
  if(numeric(m.sendBottom)!==null)stats.push('发送按钮下沿 '+numeric(m.sendBottom)+' px');
  if(!data.good)issues.push({file,reason:'capture check',measure:{overflow:m.overflow,mainOverflow:m.mainOverflow,metricY:m.metricY,sendBottom:m.sendBottom}});
  const html=list.map(({src,x,y,offset},i)=>{
    const stamp=(i+1)+' / '+list.length;
    const note=offset===null ? '' : ' · 滚动 '+offset+' px';
    const caption=labels[stage]+' · '+dims+' · '+stamp+note;
    return '<figure><figcaption><span>'+stamp+note+'</span><a href="'+src+'" target="_blank" rel="noopener">原图 ↗</a></figcaption><a class="shot" href="'+src+'" data-caption="'+esc(caption)+'" target="_blank" rel="noopener"><img src="'+src+'" width="'+x+'" height="'+y+'" loading="lazy" decoding="async" alt="'+esc(caption)+'"></a></figure>';
  }).join('');
  return {available:!!list.length,ok:!!data.good&&intact&&!!list.length,stage,html:html||'<p class="unavailable">缺少原图</p>',stats:stats.join(' · '),file,n:list.length};
}
function state(s){return pill(s.ok, s.ok?'已核对':s.available?'待检查':'未采集')}
function column(s,sha){
  const link=s.file?'<a class="code" title="查看原始测量记录" target="_blank" rel="noopener" href="'+esc(s.file)+'">'+short(sha)+' ↗</a>':'';
  return '<article class="card '+s.stage+'"><div class="tag"><h3>'+labels[s.stage]+'</h3>'+link+state(s)+'</div><div class="measures">'+esc(s.stats)+'</div>'+s.html+'</article>';
}
function routeText(slug,lang,route) {
  if(slug==='missing')return '/404.html';
  return (lang==='en'?'/':'/zh-cn/')+String(route||'').replace(/^\/+/,'');
}
const extras=read('states.json')||[];
summary.interactivePng=extras.length;
for(const x of extras){
 if(!/^states\/[a-z0-9-]+\.png$/.test(x.path)||createHash('sha256').update(fs.readFileSync(path.join(root,x.path))).digest('hex')!==x.sha256)throw Error('state digest');
}
function interactions(slug,prefix) {
 return extras.filter(x=>x.slug===slug&&x.key.startsWith(prefix)).map(x=>'<details class="integrated"><summary>查看交互　'+esc(x.title)+'</summary><div class="strip"><figure><a class="shot" href="'+esc(x.path)+'" data-caption="'+esc(x.title)+'"><img loading="lazy" src="'+esc(x.path)+'" alt="'+esc(x.title)+'"></a></figure></div></details>').join('');
}
let rows='', options='';
for(const slug of pages){
  const info=meta.pages[slug];
  const count=totals();
  options+='<option value="'+esc(slug)+'">'+esc(info.id)+'　'+esc(info.title)+'</option>';
  const pr=String(info.pr||'').replace(/^#/,'');
  const link=/^\d+$/.test(pr)?'<a class="pr" target="_blank" rel="noopener" href="https://github.com/burncloud/console/pull/'+pr+'">PR #'+pr+' ↗</a>':'';
  for(const lang of languages)for(const width of widths){
    const name=slug+'/'+lang+'-'+width+'-';
    const detail=read(name+'after.json')||read(name+'before.json')||{};
    const height=detail.height||({1440:900,390:844,320:640})[width];
    const dims=width+' × '+height;
    const loc=slug==='missing'?'双语 404 · '+(lang==='zh-cn'?'中文环境':'英文环境'):(lang==='en'?'English':'简体中文');
    const title=info.title+' · '+loc+' · '+dims;
    const a=shots(name,'before',title,count),b=shots(name,'after',title,count),c=shots(name,'integrated',title,count);
    count.expected++;
    if(a.available&&b.available) count.pairs++;
    if(a.ok&&b.ok) count.good++;
    if(b.ok) count.afterGood++;
    if(c.available) count.integrated++;
    if(c.ok) count.integratedGood++;
    rows+='<section data-slug="'+esc(slug)+'" data-lang="'+lang+'" data-width="'+width+'" data-state="'+(a.ok&&b.ok&&c.ok?'ok':'review')+'">'+
      '<div class="section-head"><div class="eyeline"><span class="id">'+(Number(info.id)<10?'P1':'P2')+' / '+esc(info.id)+'</span><span>'+loc+'</span><span>'+esc(dims)+' px</span></div>'+
      '<div class="titles"><h2>'+esc(info.title)+'</h2>'+link+'</div><code>'+esc(routeText(slug,lang,info.route))+'</code></div>'+
      '<div class="columns">'+column(a,meta.base)+column(b,info.sha)+'</div>'+
      '<details class="integrated"><summary>查看八项集成后的页面 <small>'+c.n+' 张</small>'+state(c)+'</summary><div class="measures">'+esc(c.stats)+'</div>'+c.html+'</details>'+interactions(slug,lang+'-'+width+'-')+'</section>';
  }
  summary.byPage[slug]={...count,id:info.id,pr:info.pr,sha:info.sha};
  for(const key in count)summary[key]+=count[key];
}
summary.versions=[...versions];
summary.count=summary.pairs;
summary.verified=summary.good===summary.expected&&summary.integratedGood===summary.expected&&summary.expected>0&&!issues.length&&!missing.length;
const card=(name,total,of='')=>'<div><div class="kpi">'+total+(of?'<small> / '+of+'</small>':'')+'</div>'+name+'</div>';

const html = '<!DOCTYPE html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><meta name="color-scheme" content="light"><title>BurnCloud · P1 / P2 视觉复核</title><style>'+String.raw`
:root{--ink:#101d32;--muted:#52617b;--line:#d8e1ed;--blue:#1657be;--surface:#fff;--sky:#dcecff;color:var(--ink);background:#f3f6fa;font:16px/1.65 system-ui,-apple-system,"Segoe UI","PingFang SC","Microsoft YaHei",sans-serif;font-variant-numeric:tabular-nums}
*{box-sizing:border-box}body,h1,h2,h3,figure,p{margin:0}a{color:var(--blue);text-decoration:none}a:hover{text-decoration:underline}
button,select{font:inherit;min-height:44px;border:1px solid #b4c1d3;color:var(--ink);padding:6px 12px;border-radius:9px;background:white;cursor:pointer}
button:hover,select:hover{color:var(--blue);border-color:var(--blue)}
:focus-visible{outline:3px solid #1b76ef;outline-offset:3px}
main,.inside{width:min(100% - 56px,1900px);margin:auto}
header{color:#fff;background:#0b1629;border-top:4px solid #ffaf45}
.inside{padding:30px 0}
.headrow,.eyeline,.titles,.tag,figcaption,.actions,.toolrow,.view-controls,.grow,.kpi{display:flex;gap:12px;align-items:center;flex-wrap:wrap}
.headrow{justify-content:space-between;margin-bottom:22px;font-size:.875rem;color:#c9dbf7}
.brand{color:#fff;letter-spacing:.12em;font-weight:720}.brand b{color:#ffb454}
.overline{font-size:.85rem;letter-spacing:.14em;color:#9ac1ff}
.hero{display:grid;grid-template-columns:minmax(0,1fr) minmax(525px,1fr);gap:40px;align-items:center}
h1{font-size:clamp(28px,2.5vw,46px);font-weight:690;line-height:1.25;margin:6px 0 10px}
.hero p{font-size:.94rem;color:#c9d7ec;max-width:66ch}
.metrics{display:grid;grid-template-columns:repeat(4,minmax(0,1fr));font-size:.875rem;color:#c0d2ee;gap:12px}
.metrics>div{padding-inline-start:16px;border-inline-start:1px solid #30405a}
.kpi{font-size:clamp(23px,2.1vw,36px);line-height:1.3;font-weight:680;color:#fff;gap:4px;align-items:baseline;white-space:nowrap;margin-bottom:6px}
.kpi small{font-size:1rem;font-weight:500;color:#abc1e0}
.context{margin:18px 0 10px;line-height:1.7;font-size:.9rem;color:var(--muted)}
.context p+p{margin-top:4px}
nav{position:sticky;top:0;z-index:2;padding-block:10px;background:#f3f6faf7}
.toolrow{border:1px solid var(--line);padding:12px 14px;border-radius:14px;background:#fff;box-shadow:0 4px 20px #15294609}
.toolrow label{display:grid;gap:4px;color:var(--muted);font-size:.81rem}
.toolrow select{min-width:100px;font-size:.95rem;max-width:100%;padding-inline-end:16px}
.actions{margin-inline-start:auto;align-self:end;gap:10px;font-size:.91rem}
.actions button{font-size:.89rem}
output{color:var(--muted);min-width:6em}
section{padding-block:18px 36px;border-bottom:1px solid var(--line)}
section[data-width="390"],section[data-width="320"]{max-width:1050px;margin-inline:auto}
.section-head{margin:0 0 16px}
h2{font-size:clamp(21px,2vw,30px);line-height:1.38;margin:8px 0 3px}
.eyeline,.section-head code,figcaption,.measures,.code{font-size:.86rem;color:var(--muted)}
.eyeline{gap:16px}.eyeline span+span{border-inline-start:1px solid #c9d4e4;padding-inline-start:14px}
.id{font-weight:650;color:var(--blue)}
.pr{font-size:.88rem;font-weight:650;display:inline-flex;min-height:44px;align-items:center}
code,.code{font-family:ui-monospace,Consolas,monospace;overflow-wrap:anywhere}
.columns{display:grid;grid-template-columns:1fr 1fr;gap:18px;align-items:start}
.card,.integrated{background:var(--surface);border:1px solid var(--line);border-radius:15px;padding:14px 18px;min-width:0;box-shadow:0 5px 16px #0c203005}
.after{border-top:3px solid #2974dc;padding-top:12px}.after h3{color:var(--blue)}
.tag{gap:10px;min-height:40px}
h3{font-size:1.06rem}
.pill{display:inline-flex;align-items:center;border-radius:6px;padding:3px 9px;font-size:.8rem;font-weight:580;margin-inline-start:auto;white-space:nowrap}
.yes{background:#e3f6ef;color:#106344}.review{background:#fff1d7;color:#8b4708}
.measures{min-height:1.6em;overflow-wrap:anywhere}
figcaption{justify-content:space-between;gap:4px}
figcaption a{display:flex;align-items:center;min-height:44px}
figure+figure{margin-top:10px;border-top:1px solid var(--line)}
figure{padding-bottom:6px}
.shot{display:block;cursor:zoom-in;width:fit-content;max-width:100%;margin:auto}
img{display:block;max-width:100%;height:auto;border-radius:8px;box-shadow:0 0 0 1px #19345f12}
.integrated{margin-top:14px;padding-block:6px}
summary{cursor:pointer;line-height:2;min-height:44px;padding-block:6px;font-weight:610}
summary small{font-weight:400;color:var(--muted);margin-inline:10px}
.integrated figure,.integrated .measures{max-width:1440px;margin-inline:auto}
.integrated[open] summary{margin-bottom:10px}
.unavailable{padding:30px 8px;color:#8b4708}
footer{padding-block:24px 42px;color:var(--muted);font-size:.88rem;overflow-wrap:anywhere}
dialog{padding:0;border:0;border-radius:12px;width:calc(100vw - 32px);max-width:1800px;color:#fff;background:#101d32}
dialog::backdrop{background:#08132ae8}
.view-controls{padding:12px 16px;font-size:.9rem}
.view-controls span{flex:1;min-width:8rem}.view-controls a{color:white;min-height:44px;display:flex;align-items:center}
#frame{width:100%;max-height:74vh;overflow:auto;text-align:center;background:#192843;padding:10px}
#frame img{width:auto;max-width:none;margin:auto}#frame.fit img{max-width:100%;max-height:70vh;object-fit:contain}
@media(max-width:1120px){.hero{grid-template-columns:1fr;gap:18px}.metrics{max-width:640px}.toolrow{gap:8px}.actions{margin-inline-start:0}}
@media(max-width:950px){nav{position:static}main,.inside{width:calc(100% - 28px)}.card,.integrated{padding:12px}.columns{gap:10px}.toolrow{align-items:end;display:grid;grid-template-columns:repeat(2,minmax(0,1fr))}.actions{grid-column:1/-1;justify-content:space-between}.toolrow select{width:100%;min-width:0}}
@media(max-width:680px){.columns{grid-template-columns:minmax(0,1fr)}.metrics{grid-template-columns:repeat(2,minmax(0,1fr))}.inside{padding-block:18px}.headrow{margin-bottom:12px}.toolrow{padding:10px}.toolrow select{font-size:1rem;padding-inline:6px}.actions{gap:4px}.actions button{padding-inline:9px}.eyeline{gap:8px}.eyeline span+span{padding-inline-start:8px}.view-controls{padding:8px;gap:8px}.view-controls span{flex-basis:100%}}
@media print{nav,dialog{display:none}.card,.integrated{box-shadow:none}header{color:#111;background:#fff}figure{break-inside:avoid}}
`+'</style><body>'+
'<header><div class="inside"><div class="headrow"><span class="brand"><b>◆</b> BURNCLOUD</span><span>基线 <code>'+short(meta.base)+'</code>　·　'+esc(summary.versions.join(' / ')||'Chrome')+'</span></div>'+
'<div class="hero"><div><div class="overline">P1　/　P2　·　页面复核</div><h1>控制台与开发者文档</h1><p>对照主干与各个独立 PR 的浏览器渲染结果。展开每组下方的集成页面，检查八项改动组合后的效果。</p></div><div class="metrics">'+
card('页面',pages.length)+card('前后对照',summary.pairs,summary.expected)+card('集成检查通过',summary.integratedGood,summary.expected)+card('PNG 原图',summary.png+summary.interactivePng)+'</div></div></div></header>'+
'<main><div class="context"><p>浏览器使用固定测试日期、模拟身份和合成数据。金额、密钥和授权状态仅供界面复核，实际计费与权限效果需单独验证。手机尺寸为 Chrome 触控模拟，404 使用同一双语页面。</p>'+
'<p>点击图片放大，或打开原图。长页面按实际滚动位置分段，末段可能有重叠。标记“已核对”表示截图检查通过且原图摘要一致。<a href="summary.json">查看核对记录 ↗</a>　<a href="results.json">交互断言 ↗</a></p></div>'+
'<nav aria-label="筛选对照图"><div class="toolrow">'+
'<label>页面<select id="page" data-filter="slug"><option value="all">全部页面</option>'+options+'</select></label>'+
'<label>语言<select data-filter="lang"><option value="zh-cn">简体中文</option><option value="en">English</option><option value="all">中英文</option></select></label>'+
'<label>视口宽度<select data-filter="width"><option value="1440">1440 px</option><option value="390">390 px</option><option value="320">320 px</option><option value="all">全部宽度</option></select></label>'+
'<label>截图状态<select data-filter="state"><option value="all">所有状态</option><option value="review">待检查</option><option value="ok">已核对</option></select></label>'+
'<div class="actions"><output id="total" aria-live="polite"></output><button id="previous">上一页</button><button id="next">下一页</button></div></div></nav>'+
'<noscript>脚本已关闭，所有页面均按顺序显示。可直接点击截图查看原图。</noscript>'+
'<p id="nothing" hidden>没有符合当前筛选条件的截图组。</p>'+rows+
'<footer>基线版本 <code>'+esc(meta.base)+'</code>　·　<a href="meta.json">全部提交记录</a>　·　<a href="#">回到顶部 ↑</a></footer></main>'+
'<dialog aria-label="原图查看器"><div class="view-controls"><span id="caption"></span><a id="original" target="_blank" rel="noopener">原图 ↗</a><button id="zoom">原始像素</button><button id="close">关闭</button></div><div id="frame" class="fit"><img id="focused" alt=""></div></dialog><script>'+
`const $=id=>document.getElementById(id);
const selections=[...document.querySelectorAll('[data-filter]')],groups=[...document.querySelectorAll('section[data-slug]')];
const page=$('page');
if(page.options.length>1)page.selectedIndex=1;
function apply(){
  let n=0;
  for(const row of groups){
    row.hidden=selections.some(s=>s.value!=='all'&&row.dataset[s.dataset.filter]!==s.value);
    if(!row.hidden)n++;
  }
  $('total').textContent='显示 '+n+' 组';
  $('nothing').hidden=n!==0;
  if(document.querySelector('nav').getBoundingClientRect().top<1)document.querySelector('nav').scrollIntoView({block:'start'});
}
for(const x of selections)x.addEventListener('change',apply);
function turn(step){
  const size=page.options.length-1;
  if(!size)return;
  const current=page.selectedIndex;
  page.selectedIndex=current?(current-1+step+size)%size+1:(step===1?1:size);
  apply();
}
$('previous').onclick=()=>turn(-1);$('next').onclick=()=>turn(1);apply();
const dialog=document.querySelector('dialog');
if(dialog.showModal){
  const frame=$('frame');
  document.addEventListener('click',e=>{
    const link=e.target.closest('.shot');
    if(!link||e.ctrlKey||e.metaKey||e.altKey||e.shiftKey)return;
    e.preventDefault();
    $('focused').src=link.href;$('focused').alt=link.dataset.caption;
    $('caption').textContent=link.dataset.caption;$('original').href=link.href;
    frame.classList.add('fit');$('zoom').textContent='原始像素';
    dialog.showModal();frame.scrollTo(0,0);
  });
  $('close').onclick=()=>dialog.close();
  $('zoom').onclick=()=>{$('zoom').textContent=frame.classList.toggle('fit')?'原始像素':'适应窗口'};
  dialog.addEventListener('click',e=>{if(e.target===dialog)dialog.close()});
}
`+'</script></body></html>';
fs.writeFileSync(path.join(root,'index.html'),html);
fs.writeFileSync(path.join(root,'summary.json'),JSON.stringify(summary,null,2)+'\n');
console.log('P1/P2 gallery',JSON.stringify({expected:summary.expected,pairs:summary.pairs,good:summary.good,integratedGood:summary.integratedGood,png:summary.png,missing:missing.length,issues:issues.length}));
