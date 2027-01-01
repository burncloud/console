//! Canvas globe painter for the static site. Same projection and night drawing as the old wasm painter.
pub(crate) const SCRIPT: &str = r"
const root=document.documentElement;
const canvas=document.getElementById('world');
if(canvas){
root.dataset.globe='pending';
const TAU=Math.PI*2;
const hubsFor=code=>{
  const asia=[[-0.13,51.51],[139.69,35.68],[77.21,28.61],[103.82,1.35],[55.27,25.20],[151.21,-33.87],[37.62,55.75],[126.98,37.57],[36.82,-1.29]];
  const east=[[151.21,-33.87],[126.98,37.57],[116.41,39.90],[103.82,1.35],[72.88,19.08],[100.5,13.76],[120.98,14.6],[105.83,21.03],[174.76,-36.85]];
  if(code==='en')return{center:[-81,26],hubs:[[-149.9,61.22],[-74.01,40.71],[-99.13,19.43],[-74.07,4.71],[-0.13,51.51],[-46.63,-23.55],[-21.94,64.15],[-17.45,14.69],[3.38,6.52]]};
  if(code==='zh-cn'||code==='zh-tw'||code==='vi'){const hubs=asia.slice();if(code==='vi')hubs[2]=[116.41,39.90];return{center:[99,29],hubs}}
  if(code==='ja'||code==='ko'){const hubs=east.slice();if(code==='ko')hubs[1]=[139.69,35.68];return{center:[119,23],hubs}}
  if(code==='pt')return{center:[-44,0],hubs:[[-122.42,37.77],[-74.01,40.71],[-99.13,19.43],[-74.07,4.71],[-0.13,51.51],[-70.66,-33.45],[-17.45,14.69],[3.38,6.52],[18.42,-33.93]]};
  if(code==='ar'||code==='fa')return{center:[64,22],hubs:[[-0.13,51.51],[139.69,35.68],[77.21,28.61],[103.82,1.35],[116.4,39.9],[18.42,-33.93],[37.62,55.75],[126.98,37.57],[36.82,-1.29]]};
  const hubs=[[-73.99,40.72],[-46.63,-23.55],[-17.45,14.69],[36.82,-1.29],[55.27,25.20],[77.21,28.61],[28.98,41.01],[24.94,60.17],[18.42,-33.93]];
  if(code==='tr')hubs[6]=[-0.13,51.51];
  return{center:[9,27],hubs};
};
function project(center,lon,lat){
  const east=Math.sin((lon-center[0])*Math.PI/180),depth=Math.cos((lon-center[0])*Math.PI/180);
  const north=Math.sin(lat*Math.PI/180),radius=Math.cos(lat*Math.PI/180);
  const sin=Math.sin(center[1]*Math.PI/180),cos=Math.cos(center[1]*Math.PI/180);
  const z=radius*depth;
  return{x:200*radius*east,y:200*(sin*z-cos*north),z:cos*z+sin*north};
}
function curve(map,hub,t){
  const a=project(map.center,map.origin[0],map.origin[1]),b=project(map.center,hub[0],hub[1]);
  const distance=Math.hypot(b.x-a.x,b.y-a.y);
  const cx=(a.x+b.x)/2+(b.x>a.x?0.17:-0.14)*distance;
  const cy=(a.y+b.y)/2-distance*(b.y>a.y?0.28:0.44);
  const u=1-t;
  return{x:u*u*a.x+2*u*t*cx+t*t*b.x,y:u*u*a.y+2*u*t*cy+t*t*b.y};
}
function random(seed){let value=seed;return()=>{value=value*16807%2147483647;return value/2147483647}}
function stops(gradient,list){list.forEach(([offset,color])=>gradient.addColorStop(offset,color));return gradient}
function circle(ctx,x,y,r){ctx.beginPath();ctx.arc(x,y,r,0,TAU)}
function halo(ctx,x,y,radius,color,opacity){
  const glow=ctx.createRadialGradient(x,y,0,x,y,radius);
  stops(glow,[[0,color+'ef'],[0.17,color+'94'],[0.48,color+'34'],[1,color+'00']]);
  circle(ctx,x,y,radius);ctx.save();ctx.globalAlpha*=opacity;ctx.fillStyle=glow;ctx.fill();ctx.restore();
}
function paths(map){
  const coast=new Path2D(),grid=new Path2D();
  COASTS.forEach(ring=>{
    let last=null;
    for(let i=0;i<ring.length;i+=2){
      const point=project(map.center,ring[i]/100,ring[i+1]/100);
      const angle=Math.atan2(point.y,point.x);
      let x=point.x,y=point.y;
      if(point.z<0){x=Math.cos(angle)*200;y=Math.sin(angle)*200}
      if(!last)coast.moveTo(x,y);
      else if(last.back&&point.z<0)coast.arc(0,0,200,last.angle,angle,Math.sin(angle-last.angle)<0);
      else coast.lineTo(x,y);
      last={back:point.z<0,angle};
    }
    coast.closePath();
  });
  [[false,-80,80,180],[true,-180,160,90]].forEach(([vertical,start,end,extent])=>{
    for(let index=start;index<=end;index+=20){
      let disconnected=true;
      for(let tick=-extent;tick<=extent;tick+=2){
        const point=vertical?project(map.center,index,tick):project(map.center,tick,index);
        if(point.z>=0){if(disconnected)grid.moveTo(point.x,point.y);else grid.lineTo(point.x,point.y)}
        disconnected=point.z<0;
      }
    }
  });
  return{coast,grid};
}
function orbit(ctx,tilt,radius,height,front){
  ctx.save();ctx.rotate(tilt);
  const light=stops(ctx.createLinearGradient(-radius,0,radius,0),[[0,'#4e81ff'],[0.20,'#95cdfc'],[0.38,'#76afff8c'],[0.59,'#919dff83'],[0.82,'#bdcaff'],[1,'#7e69ff']]);
  ctx.globalAlpha=front?0.83:0.36;
  const angle=Math.acos(Math.sqrt((40000-height*height)/(radius*radius-height*height)));
  ctx.beginPath();ctx.ellipse(0,0,radius,height,0,front?-angle:0,front?Math.PI+angle:TAU);
  ctx.strokeStyle=light;ctx.lineWidth=front?1.22:0.88;ctx.stroke();
  if(front){
    ctx.strokeStyle='#6da6ff28';ctx.lineWidth=5.8;ctx.stroke();
    [[2.91,2.9],[0.86,1.7],[0.16,2.6]].forEach(([phase,size])=>{
      const x=radius*Math.cos(phase),y=height*Math.sin(phase);
      halo(ctx,x,y,16,'#468aff',1);halo(ctx,x,y,8,'#99d9ff',1);
      circle(ctx,x,y,size);ctx.fillStyle='#fff';ctx.fill();
    });
  }
  ctx.restore();
}
function beacon(ctx,point,major){
  ctx.save();ctx.globalCompositeOperation='lighter';
  halo(ctx,point.x,point.y,major?30:16,'#2287ff',0.98);
  if(major){
    circle(ctx,point.x,point.y,10);ctx.strokeStyle='#e1f4ffad';ctx.lineWidth=1.13;ctx.stroke();
    circle(ctx,point.x,point.y,16);ctx.strokeStyle='#9fcaff4d';ctx.lineWidth=0.93;ctx.stroke();
    ctx.save();ctx.translate(point.x,point.y);ctx.scale(1,0.09);halo(ctx,0,0,28,'#8edaff',0.9);ctx.restore();
  }
  halo(ctx,point.x,point.y,major?11:6,'#69caff',0.7);
  circle(ctx,point.x,point.y,major?4.1:2.6);ctx.fillStyle='#f4ffff';ctx.fill();
  ctx.restore();
}
function tag(ctx,map,city,scale){
  const origin=project(map.center,map.origin[0],map.origin[1]);
  ctx.save();ctx.translate(origin.x,origin.y);ctx.scale(1/scale,1/scale);
  const size=scale>0.76?13:11;
  ctx.font='bold '+size+'px system-ui,BCWorld,sans-serif';
  const width=Math.ceil(ctx.measureText(city).width)+14,height=size+9;
  const dir=origin.x>0?-1:1;
  const dx=dir*(Math.min(scale*14,18)+width/2);
  const dy=city==='San Francisco'?-height*1.12:height*0.96;
  ctx.beginPath();ctx.moveTo(4*dir,4*Math.sign(dy));ctx.lineTo(dx*0.7,dy);ctx.strokeStyle='#bfe8ff';ctx.lineWidth=1;ctx.stroke();
  ctx.beginPath();ctx.roundRect(dx-width/2,dy-height/2,width,height,5);
  ctx.fillStyle='#081734ed';ctx.fill();ctx.strokeStyle='#bfe8ff9f';ctx.stroke();
  ctx.fillStyle='#bfe8ff';ctx.textAlign='center';ctx.textBaseline='middle';ctx.fillText(city,dx,dy+0.5);
  ctx.restore();
}
function waves(ctx,frame,day){
  const glow=ctx.createLinearGradient(0,0,frame.w,0);
  if(frame.compact)stops(glow,[[0,'#468cff91'],[0.46,'#597cff12'],[0.72,'#557eff55'],[1,'#947affbc']]);
  else stops(glow,[[0,'#427cff00'],[0.28,'#427cff00'],[0.5,'#318afe98'],[0.65,'#5998ff4d'],[0.83,'#607fff35'],[1,'#9677ffbf']]);
  ctx.save();ctx.strokeStyle=glow;ctx.lineWidth=frame.compact?0.55:0.74;
  for(let j=0;j<38;j++){
    const p=j/37;ctx.globalAlpha=(0.32+0.49*(1-p))*(day?0.89:1);ctx.beginPath();
    for(let n=0;n<=200;n++){
      const u=n/200,t=frame.compact?0.47+0.53*u:u,dip=Math.min(1,Math.abs(t-0.74)*6);
      const base=frame.compact?frame.cy+frame.radius*0.97:frame.h*0.933;
      const y=base+frame.h*((p-0.5)*0.1+dip*(0.1*Math.sin(t*16.5+p*2.8-1.28)-0.102+0.048*Math.sin(t*24-p*2.3+0.8)));
      ctx.lineTo(u*frame.w,y);
    }
    ctx.stroke();
  }
  ctx.restore();
}
function paint(){
  const w=canvas.clientWidth,h=canvas.clientHeight;
  if(w<1||h<1)return false;
  const geo=(root.dataset.geo||canvas.dataset.origin||'116.4074,39.9042').split(',');
  const map={...hubsFor(root.dataset.code||'zh-cn'),origin:[Number(geo[0]),Number(geo[1])]};
  const inset=canvas.hasAttribute('data-inset');
  const compact=inset||root.clientWidth<=1020,day=root.dataset.color==='day';
  const dpi=Math.min(2,Math.max(1,window.devicePixelRatio||1));
  canvas.width=Math.round(w*dpi);canvas.height=Math.round(h*dpi);
  const ctx=canvas.getContext('2d');
  ctx.setTransform(dpi,0,0,dpi,0,0);ctx.imageSmoothingEnabled=false;
  ctx.clearRect(0,0,w,h);
  const cx=compact?w*0.5:w*0.742,cy=compact?h*0.468:h*0.485;
  const radius=compact?Math.min(h*0.395,w*0.342):Math.min(w*0.18,h*0.408);
  const frame={w,h,cx,cy,radius,compact};
  let rnd=random(43864);
  for(let i=0;i<(compact?256:840);i++){
    const x=w*rnd(),y=h*rnd();
    if((!compact&&x/w<0.31)||Math.hypot(x-cx,y-cy)<radius)continue;
    const intensity=rnd()**4;
    const fade=compact?1:Math.min(1,(x/w-0.31)*3.8);
    ctx.globalAlpha=(0.16+0.8*intensity)*Math.min(fade,y/h*7,(1-y/h)*7);
    circle(ctx,x,y,0.28+0.89*intensity);ctx.fillStyle=day?'#4c71c8':'#a5c3ff';ctx.fill();
    if(intensity>0.94)halo(ctx,x,y,5,day?'#4279ff':'#8fcfff',0.46);
  }
  ctx.globalAlpha=1;
  ctx.save();ctx.translate(cx,cy);ctx.scale(radius/200,radius/200);
  const air=stops(ctx.createRadialGradient(0,0,199,0,0,289),[[0,day?'#387effad':'#4084ffd9'],[0.07,'#2664fc80'],[0.32,'#3460e633'],[1,'#4b79ff00']]);
  circle(ctx,0,0,289);ctx.fillStyle=air;ctx.fill();
  halo(ctx,-111,-140,181,'#399bff',0.62);halo(ctx,125,110,168,'#6c41ff',0.44);
  orbit(ctx,-0.29,270,62,false);orbit(ctx,0.39,245,39,false);
  const sea=stops(ctx.createRadialGradient(58,80,0,11,8,213),[[0,'#030c28'],[0.48,'#061a4a'],[0.79,'#0a2c68'],[0.94,'#0b4da4'],[1,'#61beff']]);
  circle(ctx,0,0,200);ctx.fillStyle=sea;ctx.fill();ctx.save();ctx.clip();
  halo(ctx,-96,-154,292,'#45adff',0.62);halo(ctx,162,112,196,'#6732f6',0.73);halo(ctx,24,179,192,'#2446f3',0.43);
  const drawn=paths(map);
  ctx.lineWidth=0.68;ctx.strokeStyle='#6ebcff42';ctx.stroke(drawn.grid);
  ctx.save();ctx.clip(drawn.coast);ctx.fillStyle='#58a5ff23';ctx.fillRect(-200,-200,400,400);
  const dots=stops(ctx.createLinearGradient(-94,-186,65,185),[[0,'#e9fbff'],[0.29,'#9ce3ff'],[0.66,'#518aff'],[0.87,'#919cff'],[1,'#c4d9ff']]);
  for(let lat=-1.56;lat<1.57;lat+=0.0176){
    const v=200*Math.sin(lat),k=Math.cos(lat);
    for(let lon=-1.56;lon<1.57;lon+=0.0176/Math.max(k,0.01)){
      const u=200*k*Math.sin(lon),depth=Math.cos(lon)*k,brightness=rnd();
      ctx.globalAlpha=0.67+0.33*brightness;
      circle(ctx,u,v,(0.87+0.51*brightness)*(0.64+0.36*depth));
      ctx.fillStyle=brightness>0.95?'#d3f3ff':dots;ctx.fill();
    }
  }
  ctx.restore();ctx.globalAlpha=1;
  ctx.lineWidth=0.7;ctx.strokeStyle='#99d6ff8c';ctx.stroke(drawn.coast);
  const haze=stops(ctx.createRadialGradient(0,0,143,0,0,200),[[0,'#5d92ff00'],[0.85,'#729fff33'],[0.96,'#85caff8f'],[1,'#bdedffde']]);
  circle(ctx,0,0,200);ctx.fillStyle=haze;ctx.fill();ctx.restore();
  const rim=stops(ctx.createLinearGradient(-93,-176,104,162),[[0,'#dcfaff'],[0.36,'#62bcff'],[0.73,'#516ffc'],[1,'#acaeff']]);
  ctx.strokeStyle=rim;ctx.lineWidth=1.65;ctx.stroke();
  ctx.save();ctx.globalCompositeOperation='lighter';
  halo(ctx,-105,-170,68,'#59cbff',0.82);halo(ctx,-105,-170,13,'#f1fcff',0.9);halo(ctx,131,150,41,'#634aff',0.73);
  ctx.restore();
  const active=Number(document.getElementById('model')?.selectedIndex||0)%9;
  map.hubs.forEach((hub,index)=>{
    ctx.beginPath();
    for(let k=0;k<=60;k++){const point=curve(map,hub,k/60);ctx.lineTo(point.x,point.y)}
    if(index===active){ctx.strokeStyle='#3f7bff45';ctx.lineWidth=9;ctx.stroke();ctx.strokeStyle='#40beffb0';ctx.lineWidth=4.2;ctx.stroke();ctx.strokeStyle='#f5ffff';ctx.lineWidth=1.9;ctx.stroke()}
    else{ctx.strokeStyle='#c1f6ffb5';ctx.lineWidth=1.02;ctx.stroke()}
  });
  orbit(ctx,-0.29,270,62,true);
  map.hubs.forEach((hub,index)=>beacon(ctx,project(map.center,hub[0],hub[1]),index===active));
  beacon(ctx,project(map.center,map.origin[0],map.origin[1]),true);
  tag(ctx,map,root.dataset.city||'北京',radius/200);
  ctx.restore();
  if(!inset)waves(ctx,frame,day);
  root.dataset.globe='ready';
  return true;
}
function boot(){if(!paint())requestAnimationFrame(boot)}
boot();
new ResizeObserver(()=>paint()).observe(canvas);
new MutationObserver(()=>paint()).observe(root,{attributes:true,attributeFilter:['data-color','data-city','data-code']});
document.addEventListener('change',event=>{if(event.target&&event.target.id==='model')paint()});
window.paintGlobe=paint;
}
";

#[cfg(test)]
mod tests {
    use super::SCRIPT;

    #[test]
    fn canvas_painter_keeps_the_old_globe_contract() {
        for needle in [
            "COASTS",
            "data-city",
            "北京",
            "roundRect",
            "#61beff",
            "paintGlobe",
        ] {
            assert!(SCRIPT.contains(needle), "{needle}");
        }
        assert!(!SCRIPT.contains("wasm") && !SCRIPT.contains("/pkg/"));
    }
}
