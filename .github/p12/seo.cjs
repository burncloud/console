const fs=require('node:fs'),assert=require('node:assert/strict'),path=require('node:path');
const [,,base,now]=process.argv;
function list(dir){return fs.readdirSync(dir,{recursive:true}).filter(k=>/(\.html$|sitemap\.xml$|robots\.txt$)/.test(k)).sort()}
const files=list(base);assert.deepEqual(list(now),files);
let html=0,alternates=0,csp=0;
const lines=data=>data.match(/<html\b[^>]*>|<meta\b[^>]*>|<title>[^<]*<\/title>|<link\b[^>]*>|<script\b[^>]*application\/ld\+json[^>]*>.*?<\/script>/gis);
for(const f of files){
 const a=fs.readFileSync(path.join(base,f),'utf8'),b=fs.readFileSync(path.join(now,f),'utf8');
 if(!f.endsWith('.html')){assert.equal(a,b,f);continue}
 if(f==='404.html' && b.includes('name="viewport"')){
  const viewport=lines(b).filter(x=>x.includes('name="viewport"'));
  assert.deepEqual(viewport,['<meta name="viewport" content="width=device-width,initial-scale=1"/>']);
  assert.ok(b.includes('name="robots" content="noindex"'));
  assert.deepEqual(lines(a),lines(b).filter(x=>!viewport.includes(x)),f);
 }else assert.deepEqual(lines(a),lines(b),f);html++;
 if(b.includes('Content-Security-Policy'))csp++;
 alternates+=(b.match(/<link\b[^>]*hreflang=/g)||[]).length;
 if(f==='node/index.html'||f==='zh-cn/node/index.html'){
  assert.ok(b.includes('id="node-unavailable"')&&!b.includes('/downloads/node/'));
  assert.ok(b.includes('docs/node/')&&!b.includes('id="catalog-status"'));
 }
 if(f==='index.html'||f==='zh-cn/index.html'){
  for(const l of ['node/','pricing/','docs/','models/','id="world"','world-svg'])assert.ok(b.includes(l),l)
 }
}
assert.ok(html>550 && alternates>1000 && csp>500);
console.log(JSON.stringify({html,alternates,csp,compare:'equal except optional 404 viewport'}));
