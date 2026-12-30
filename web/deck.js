'use strict';
const $ = (selector, parent = document) => parent.querySelector(selector);
function el(tag, cls, content) {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  if (content != null) node.textContent = content;
  return node;
}
function icon(name) {
  const node = document.createElementNS('http://www.w3.org/2000/svg','svg');
  node.setAttribute('viewBox','0 0 24 24');
  node.setAttribute('class','ico');
  node.setAttribute('aria-hidden','true');
  node.innerHTML = Object.hasOwnProperty.call(icons,name) ? icons[name] : icons.Grid2x2;
  return node;
}
function img(src, cls) {
  const n = el('img', cls); n.alt = '';
  if (/^data:image\/(png|jpeg);base64,/.test(src)) n.src = src;
  return n;
}
let sceneId=0;
function scenery(sunset, color) {
  const n = document.createElementNS('http://www.w3.org/2000/svg','svg');
  const id = 'view'+(++sceneId);
  n.setAttribute('viewBox','0 0 340 200');
  n.setAttribute('preserveAspectRatio','xMidYMid slice');
  n.setAttribute('class','scene');
  const grad=(key,colors,radial=false)=>{
    const tag=radial?'radialGradient':'linearGradient';
    return '<'+tag+' id="'+id+key+'" '+(radial?'':'x2="0%" y2="100%"')+'>'+
      colors.map((c,i)=>'<stop offset="'+i/(colors.length-1)+'" stop-color="'+c+'"/>').join('')+'</'+tag+'>';
  };
  const path=(d,c)=>'<path fill="'+c+'" d="'+d+'"/>';
  const fill=k=>'url(#'+id+k+')';
  let seed=274;
  const rand=()=>{seed=seed*16807%2147483647;return seed/2147483647};
  const stars=Array.from({length:58},()=>'<circle fill="#fff" opacity="'+(.2+rand()*.6)+'" r="'+(.2+rand()*.7)+'" cx="'+rand()*340+'" cy="'+rand()*115+'"/>').join('');
  const c=/^#[\da-f]{6}$/i.test(color)?color:'#454284';
  let art='<defs>'+grad('a',sunset?[c,'#c87bb0','#ffb197','#ffdd9e']:[c,'#7379c4','#c0b9ee'])+grad('b',['#fffde5','#fff1db66','#ffffff00'],true)+grad('c',['#ffdbac','#cb83a2','#584886'])+'</defs><rect width="340" height="200" fill="'+fill('a')+'"/>'+stars;
  if (!sunset) {
    art+='<circle cx="266" cy="72" r="70" fill="'+fill('b')+'"/><circle cx="266" cy="72" r="15" fill="#fffdee"/>'+
      path('M0 154 Q42 128 90 143 T190 138 Q255 101 298 125 L340 140 V200 H0 Z','#575592')+
      path('M0 171 Q38 148 112 163 T213 157 T340 149 V200 H0 Z','#3a3a72')+
      path('M0 180 Q47 161 121 181 T235 178 T340 166 V200 H0 Z','#242952');
  } else {
    art+='<circle cx="203" cy="87" r="65" fill="'+fill('b')+'"/><circle cx="203" cy="87" r="26" fill="#fff0c3"/>'+
      path('M0 95 L45 70 L83 93 L108 85 L167 113 L189 110 L240 96 L307 62 L340 81 V146 H0 Z','#995885')+
      path('M0 78 L68 96 L100 112 L140 111 L187 125 L265 104 L292 82 L340 75 V142 H0 Z','#664478')+
      path('M0 103 L52 107 L119 128 L164 131 L232 128 L340 102 V146 H0 Z','#433266')+
      '<rect y="132" width="340" height="68" fill="'+fill('c')+'"/>';
    for (let i=0;i<55;i++) art+='<rect x="'+(185+rand()*30)+'" y="'+(132+rand()*55)+'" height=".9" width="'+(1+rand()*25)+'" opacity=".56" fill="#ffe5b4"/>';
    for (let j=0;j<2;j++) {
      art+='<g transform="'+(j?'translate(340 10) scale(-1 1)':'')+'">';
      art+=path('M0 136 L38 147 L107 159 L150 168 L77 176 L132 185 L195 200 H0Z','#201d42');
      for(let i=0;i<34;i++) {
        let x=rand()*114, y=142+x*.22, h=(.3+rand())*(130-x)*.82;
        art+='<g transform="translate('+x+' '+y+') scale('+h/100+')">'+path('M-3 4 L-2 -17 L-24 -11 L-12 -32 L-20 -28 L-9 -49 L-15 -45 L-6 -67 L-10 -62 L0 -100 L10 -62 L6 -66 L15 -45 L9 -49 L20 -28 L12 -32 L24 -11 L2 -17 L3 4Z','#201d42')+'</g>';
      }
      art+='</g>';
    }
    art+='<path d="M115 60 q6 -2 11 4 q5 -7 11 -6 M145 48 q5 -2 8 3 q3 -5 8 -4" fill="none" stroke="#412452" stroke-width="1.6"/>';
  }
  n.innerHTML=art;
  return n;
}
function place(node,t,box) {
  const {width,height}=box.getBoundingClientRect();
  const u=width/1000,v=height/600, gap=Number(box.dataset.gap)*Math.min(u,v);
  let scale=t.kind==='clock'||t.kind==='media'?[340,200]:t.kind==='tabs'?[330,120]:[110,120];
  const size=Math.min(t.w*u/scale[0],t.h*v/scale[1]);
  Object.assign(node.style,{left:t.x/10+'%',top:t.y/6+'%',width:t.w/10+'%',height:t.h/6+'%',fontSize:Math.max(4,size*14)+'px'});
  node.style.setProperty('--half',gap/2+'px');
  node.style.setProperty('--radius',Number(box.dataset.radius)*Math.min(u,v)+'px');
  node.style.setProperty('--tile',t.color);node.style.setProperty('--fg',t.tint);
}
// Files are addressed by hash so moving/resizing a widget never re-uploads it.
const mediaPattern=/^[a-f0-9]{64}\.(jpg|png|webp|gif|mp4|webm)$/;
const activeMedia=new Map();
async function mediaBlob(id){
  if(!mediaPattern.test(id))throw Error(I18n.t('media.badAddress'));
  const session=$('meta[name=session]');
  const res=await fetch('/api/media/'+id,{headers:session?{'X-StreamDroid':session.content}:{}});
  if(!res.ok)throw Error(I18n.t('media.fileLoadFailed'));
  return res.blob();
}
function releaseMedia(box,keep){
  box.querySelectorAll('video').forEach(v=>{v.onerror=null;v.pause();v.removeAttribute('src');v.load()});
  activeMedia.forEach((entry,id)=>{
    if(!keep.has(id)){
      if(entry.url)URL.revokeObjectURL(entry.url);
      activeMedia.delete(id);
    }
  });
}
async function renderMedia(f,t) {
  if(!t.image){f.append(scenery(true,t.color));return}
  if(!t.image.startsWith('asset:')){
    const picture=img(t.image,'cover');picture.style.objectFit=t.fit||'cover';f.append(picture);return;
  }
  const id=t.image.slice(6), video=/\.(mp4|webm)$/.test(id);
  const status=el('span','media-status',I18n.t('editor.loading'));
  f.append(status);
  let entry=activeMedia.get(id);
  if(!entry){
    entry={};activeMedia.set(id,entry);
    entry.ready=mediaBlob(id).then(blob=>{
      if(activeMedia.get(id)===entry)entry.url=URL.createObjectURL(blob);
    });
  }
  function fail(){
    if(!f.isConnected)return;
    status.textContent=video?I18n.t('media.videoPlayFailed'):I18n.t('media.mediaLoadFailed');
    status.hidden=false;
  }
  try{
    await entry.ready;
    if(!f.isConnected||!entry.url)return;
    const node=el(video?'video':'img','cover');
    node.style.objectFit=t.fit||'cover';
    node.onerror=()=>{node.remove();fail()};
    if(video){
      node.autoplay=true;node.loop=true;node.defaultMuted=true;node.muted=true;
      node.playsInline=true;node.disablePictureInPicture=true;
      node.onplaying=()=>status.hidden=true;
    }else{
      node.alt='';node.onload=()=>status.hidden=true;
    }
    f.append(node);node.src=entry.url;
    if(video)node.play().catch(fail);
  }catch{
    if(activeMedia.get(id)===entry)activeMedia.delete(id);
    fail();
  }
}
function renderDeck(box,deck,page,handlers={}) {
  releaseMedia(box,new Set(page.items.filter(t=>t.kind==='photo'&&t.image).map(t=>t.image.slice(6))));
  box.textContent='';box.style.backgroundColor=deck.bg;box.dataset.gap=deck.gap;box.dataset.radius=deck.radius;
  box.classList.toggle('editing',!!handlers.edit);
  const tiles=[];
  page.items.forEach(t=>{
    const node=el('div','tile'),f=el('div','face');
    node.dataset.id=t.id;node.dataset.kind=t.kind;node.append(f);
    node.setAttribute('aria-label',t.label||t.kind);
    if(t.kind==='clock'){
      const text=el('div','clock-copy');
      text.append(el('div','clock-date'),el('div','clock-time'));
      f.append(scenery(false,t.color),text);
    }else if(t.kind==='photo'){
      renderMedia(f,t);
    }else if(['cpu','gpu','ram'].includes(t.kind)){
      f.innerHTML='<svg viewBox="0 0 100 100" class="meter"><g transform="rotate(-90 50 50)"><circle cx="50" cy="50" r="44" opacity=".16"/><circle cx="50" cy="50" r="44" pathLength="100" stroke-dasharray="100" stroke-dashoffset="100"/></g></svg>';
      f.append(el('div','meter-label',t.label),el('div','meter-val','—'));
    }else if(t.kind==='tabs'){
      const strip=el('div','page-strip');
      deck.pages.forEach(p=>{
        const tab=el('button',p.id===page.id?'active':'',p.name);
        if(handlers.edit)tab.tabIndex=-1;
        tab.onclick=()=>handlers.page(p);
        strip.append(tab);
      });
      f.append(strip);
    }else if(t.kind==='media'){
      const song=el('div','song'),meta=el('div','metadata'),bar=el('div','transport');
      meta.append(el('div','song-title'),el('div','artist'));
      song.append(el('div','art'),meta);
      [['previous','SkipBack',I18n.t('media.previous')],['play_pause','Play',I18n.t('media.play_pause')],['next','SkipForward',I18n.t('media.next')]].forEach(([key,g,title])=>{
        const b=el('button');b.append(icon(g));b.setAttribute('aria-label',title);b.dataset.key=key;
        if(handlers.edit)b.tabIndex=-1;
        b.onclick=()=>handlers.press(t,key);bar.append(b);
      });
      f.append(song,bar);
    }else{
      f.append(t.image?img(t.image,'app-image'):icon(t.icon));
      if(t.label)f.append(el('span','tile-label',t.label));
      node.tabIndex=0;node.setAttribute('role','button');
      if(!handlers.edit){
        node.onclick=()=>handlers.press(t,'');
        node.onkeydown=e=>{if(['Enter',' '].includes(e.key)&&!e.repeat){e.preventDefault();node.click()}};
      }
    }
    box.append(node);tiles.push([node,t]);place(node,t,box);
    if(handlers.edit)handlers.edit(node,t);
  });
  box.reflow=()=>tiles.forEach(([node,t])=>place(node,t,box));
  if(!box.hasObserver){
    box.hasObserver=true;
    if(window.ResizeObserver)new ResizeObserver(()=>box.reflow()).observe(box);
    else window.addEventListener('resize',()=>box.reflow());
  }
  tickClock();updateStats(box,handlers.stats||{});
}
function tickClock(){
  const d=new Date();
  document.querySelectorAll('.clock-date').forEach(n=>n.textContent=I18n.formatDate(d));
  document.querySelectorAll('.clock-time').forEach(n=>n.textContent=String(d.getHours()).padStart(2,'0')+':'+String(d.getMinutes()).padStart(2,'0'));
}
setInterval(tickClock,1000);
function updateStats(box,stats){
  box.querySelectorAll('.meter').forEach(n=>{
    const v=stats[n.closest('.tile').dataset.kind];
    $('circle+circle',n).setAttribute('stroke-dashoffset',100-(v||0));
    $('.meter-val',n.parentNode).textContent=v==null?'—':v+'%';
  });
  box.querySelectorAll('.song').forEach(n=>{
    const s=stats.song||{},art=$('.art',n);
    $('.song-title',n).textContent=s.title||I18n.t('media.nothingPlaying');
    $('.artist',n).textContent=s.artist||I18n.t('media.windowsMedia');
    if(art.srcKey!==s.cover||!art.firstChild){art.srcKey=s.cover;art.textContent='';art.append(s.cover?img(s.cover,''):icon('Music'))}
    const b=$('[data-key=play_pause]',n.parentNode),name=s.playing?'Pause':'Play';
    if(b.dataset.icon!==name){b.dataset.icon=name;b.textContent='';b.append(icon(name))}
  });
}
