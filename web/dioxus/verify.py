"""Validate the complete site after generating the Dioxus pages. Run with Python 3 and lxml."""
from pathlib import Path
from lxml import html,etree
from urllib.parse import urlsplit
from collections import Counter
import re,json,os,sys
d=Path(__file__).resolve().parent/('preview-dist' if '--preview' in sys.argv else 'dist')
base=os.environ.get('PUBLIC_ORIGIN','https://www.burncloud.com').rstrip('/')
regions=json.loads((d.parent/'src/regions.json').read_text())
locales={tag:'' if code=='en' else code+'/' for code,tag,*_ in regions}
assert len(locales)==18
m=etree.parse(str(d/'sitemap.xml'))
urls={u[0].text:{x.get('hreflang'):x.get('href') for x in u[1:]} for u in m.getroot()}
assert len(urls)==len(m.getroot())
assert base+'/sitemap.xml' in (d/'robots.txt').read_text()
login=(d/'register/index.html').read_text()
assert ('id="password"' in login)==('--preview' not in sys.argv)
assert ('id="email"' in login)==('--preview' in sys.argv)
assert (d/'pkg/burn_bg.wasm').read_bytes()[:4]==b'\x00asm'
guide=(d/'llms.txt').read_text()
policies=('terms','privacy','contact')
for prefix in locales.values():
  for slug in policies:
    url=base+'/'+prefix+slug+'/'
    assert url in urls and '('+url+')' in guide,url
seen=set()
titles=Counter()
count=Counter()
for file in d.rglob('index.html'):
  tree=html.parse(str(file),html.HTMLParser(encoding='utf-8'))
  xp=tree.xpath
  tag=xp('/html/@lang')[0]
  rel=file.relative_to(d).as_posix()[:-10]
  redirect=xp('//meta[@http-equiv="refresh"]/@content')
  if redirect:
    target=redirect[0].split('url=')[1]
    assert (d/target.lstrip('/')/'index.html').is_file() and target!='/'+rel
    assert xp('//link[@rel="canonical"]/@href')==[base+target]
    count['aliases']+=1
    continue
  assert xp('/html/@dir')==['rtl' if tag in ('ar-SA','fa-IR') else 'ltr']
  if rel==locales[tag]:
    region=next(row for row in regions if row[1]==tag)
    assert xp('/html/@data-city')==[region[4]]
    assert xp('//canvas[@id="world"]/@data-origin')==[','.join(region[5:])]
  assert rel.startswith(locales[tag])
  route=rel[len(locales[tag]):]
  url=base+'/'+rel
  assert url not in seen
  seen.add(url)
  assert xp('//link[@rel="canonical"]/@href')==[url],file
  assert len(xp('//main//h1'))==1,file
  assert len(xp('//meta[@name="description"]/@content'))==1
  title=xp('//title/text()')[0]
  titles[(tag,title)]+=1
  links={e.get('hreflang'):e.get('href') for e in xp('//link[@rel="alternate"]')}
  expected={k:base+'/'+v+route for k,v in {**locales,'x-default':''}.items()}
  assert links==expected,(file,links)
  for href in xp('//a/@href|//script/@src|//img/@src|//link[@rel="stylesheet" or @rel="icon"]/@href'):
    if route=='contact/' and href in ('mailto:main@burncloud.com','tel:18825086801'):
      continue
    assert href.startswith('/') and '#' not in href and '?' not in href,(file,href)
    f=d/href.lstrip('/')
    assert (f/'index.html' if href.endswith('/') else f).is_file(),(file,href)
  if not route.startswith('console/') or xp('//header'):
    assert '/'+locales[tag]+'register/' in xp('//header//a/@href'),file
  if tag not in ('ja-JP','zh-CN','zh-Hant'):
    assert not any(re.search('[一-龥]',t) for t in xp('//header//text()|//main//text()|//main//@aria-label|//main//@placeholder|//title/text()|//meta/@content')),(file,'translation')
  if re.match('^(login|register|console)/',route):
    assert 'noindex' in xp('//meta[@name="robots"]/@content')[0]
    assert url not in urls
    count['noindex']+=1
  else:
    assert 'noindex' not in xp('//meta[@name="robots"]/@content')[0]
    assert urls[url]==expected
    for slug in policies:
      assert '/'+locales[tag]+slug+'/' in xp('//footer//nav//a/@href'),file
    if route=='contact/':
      assert all(t in xp('string(//main//address)') for t in ('BurnCloud Ltd.','main@burncloud.com','18825086801'))
      assert 'USDT' in xp('string(//main)')
    if route in ('models/','pricing/') and '--preview' not in sys.argv:
      assert xp('//*[@id="catalog-status"]/a/@href')==['/'+locales[tag]+'contact/'],file
    assert xp('//meta[@property="og:url"]/@content')==[url]
    for img in xp('//meta[@property="og:image"]/@content'):
      assert (d/urlsplit(img).path[1:]).is_file()
    graph=json.loads(xp('//script[@type="application/ld+json"]/text()')[0])['@graph']
    assert graph[2]['url']==url and graph[2]['inLanguage']==tag
    count['public']+=1
assert all(t in seen for t in urls.keys())
assert all(t in seen for group in urls.values() for t in group.values())
assert all(n==1 for n in titles.values()),[k for k,n in titles.items() if n>1]
assert len(seen)==504 and count['public']==378 and count['noindex']==126 and count['aliases']==46
print('Validated all',len(seen),'pages,',dict(count),len(seen)*19,'alternate links.')
