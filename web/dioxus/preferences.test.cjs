// Run with node --test preferences.test.cjs. Simulate bootstrap inputs without a browser.
const test=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs');
const vm=require('node:vm');
const script=readFileSync(__dirname+'/world/preferences.js','utf8');
const regions=JSON.parse(readFileSync(__dirname+'/src/regions.json','utf8'));
function visit(path,locale,languages,zone,pref='',referrer=''){
  const input=new URL(path,'https://example.org/');
  let destination=input,preference=pref;
  const dataset={code:locale};
  const ctx={
    URL,navigator:{languages},Intl:{DateTimeFormat:()=>({resolvedOptions:()=>({timeZone:zone})})},
    location:{href:input.href,origin:input.origin,replace:href=>{destination=new URL(href)}},
    localStorage:{
      getItem:key=>key==='bc26:language'?preference:'',
      setItem:(key,value)=>{if(key==='bc26:language')preference=value}
    },
    document:{referrer,documentElement:{dataset},querySelector:()=>({})},window:{addEventListener(){}}
  };
  vm.runInNewContext(script,ctx);
  return [destination.pathname+destination.search+destination.hash,preference,dataset.edition,dataset.color]
}
test('all language tags and unprefixed English',()=>{
  for(const [locale,tag] of regions){
    assert.equal(visit('/','en',[tag],'UTC')[0],locale==='en'?'/':'/'+locale+'/');
  }
});
test('manual language wins on entry, linked page never changes language',()=>{
  assert.equal(visit('/','en',['ja-JP'],'Asia/Tokyo','zh-cn')[0],'/zh-cn/');
  assert.equal(visit('/de/register/','de',['ja-JP'],'Asia/Tokyo','zh-cn')[0],'/de/register/');
  assert.equal(visit('/','en',['ja-JP'],'Asia/Tokyo','','https://example.org/models/')[0],'/');
  assert.deepEqual(visit('/','en',['ja-JP'],'Asia/Tokyo','en'),['/','en','modern','night']);
});
test('Chinese variants, ordered matches, zone and English fallback',()=>{
  for(const code of ['zh-HK','zh_MO','zh-TW','zh-Hant-HK'])assert.equal(visit('/','en',[code])[0],'/zh-tw/');
  for(const code of ['zh','zh-Hans','zh-SG','zh-CN'])assert.equal(visit('/','en',[code])[0],'/zh-cn/');
  assert.equal(visit('/','en',['xx','fr-CA','en'],'Europe/Warsaw')[0],'/fr/');
  assert.equal(visit('/','en',[],'Asia/Shanghai')[0],'/zh-cn/');
  assert.equal(visit('/','en',['xx'],'Europe/Warsaw')[0],'/pl/');
  assert.equal(visit('/','en',['xx'],'UTC')[0],'/');
});
test('legacy links retain page, query and language without external redirects',()=>{
  assert.deepEqual(visit('/?lang=zh&source=ref#/docs/models','en',['en']).slice(0,2),['/zh-cn/docs/models/?source=ref','zh-cn']);
  assert.equal(visit('/?lang=fa#/register','en',['en'])[0],'/fa/register/');
  assert.equal(visit('/?lang=en#/docs/start','en',['zh'])[0],'/docs/');
  assert.equal(visit('/#/../external','en',['en'])[0],'/#/../external');
});
test('console pages hide the signed-out prompt until the session check finishes',()=>{
  const pending=(path,locale)=>{
    const input=new URL(path,'https://example.org/');
    const dataset={code:locale};
    vm.runInNewContext(script,{
      URL,navigator:{languages:['en']},Intl:{DateTimeFormat:()=>({resolvedOptions:()=>({timeZone:'UTC'})})},
      location:{href:input.href,origin:input.origin,pathname:input.pathname,replace(){}},
      localStorage:{getItem:()=>'',setItem(){}},
      document:{referrer:'',documentElement:{dataset},querySelector:()=>({})},window:{addEventListener(){}}
    });
    return dataset.auth
  };
  assert.equal(pending('/console/','en'),'pending');
  assert.equal(pending('/zh-cn/console/','zh-cn'),'pending');
  assert.equal(pending('/zh-cn/console/keys/','zh-cn'),'pending');
  assert.equal(pending('/zh-cn/login/','zh-cn'),undefined);
  assert.equal(pending('/zh-cn/register/','zh-cn'),undefined);
  assert.equal(pending('/zh-cn/','zh-cn'),undefined);
});
