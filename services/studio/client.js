'use strict';
const $ = id => document.getElementById(id);
const statusText = text => $('status').textContent = text;
let collection, item, region, parentNote, drag, active;
async function api(path, data) {
  const res = await fetch(path, data === undefined ? {} : {
    method:'POST', headers:{'Content-Type':'application/json','X-Kehpt':'1'}, body:JSON.stringify(data)
  });
  if (res.status===403) {
    $('layout').hidden=true;
    $('login').hidden=false;
    $('movie').pause();
    throw new Error('Access unavailable. Check the invitation or contact the sender.');
  }
  if (!res.ok) throw new Error('Could not complete this action. Check the time range and comment.');
  return res.json();
}
function run(task) { return async event => {
  if (event) event.preventDefault();
  try { statusText(''); await task(event); } catch(e) {statusText(e.message);}
};}
function area(box) {
  $('rect').hidden=!box;
  region=box;
  if (box) ['left','top','width','height'].forEach((p,i)=>$('rect').style[p]=box[i]*100+'%');
}
function reset() {
  parentNote=null;
  $('replying').textContent='';
  $('internal').disabled=false;
  $('compose').reset();
  $('drawing').hidden=true;
  $('mark').textContent='Mark an area';
  area(null);
}
function seek(note) {
  if (item.mode==='video') $('movie').currentTime=note.start_ms/1000;
  $('start').value=note.start_ms/1000;
  $('end').value=note.end_ms/1000;
  area(JSON.parse(note.region));
}
async function refresh() {
  const target=item;
  const entries=await api('/notes/'+target.id);
  if (target!==item) return;
  $('notes').replaceChildren();
  if (!entries.length) $('notes').textContent='No feedback on this revision yet.';
  entries.forEach((entry,i)=>{
    const article=document.createElement('article');
    article.classList.toggle('private',!!entry.internal);
    article.classList.toggle('reply',!!entry.parent);
    const button=document.createElement('button');
    button.textContent='#'+(i+1)+' · '+(entry.start_ms/1000).toFixed(3)+' s · '+entry.kind+(entry.internal?' · internal':'');
    button.onclick=()=>seek(entry);
    const p=document.createElement('p');
    p.textContent=(entry.parent?'↳ #'+(entries.findIndex(t=>t.id===entry.parent)+1)+'  ':'')+entry.body;
    article.append(button,p);
    if (collection.role!=='viewer') {
      const reply=document.createElement('button');
      reply.textContent='Reply';
      reply.onclick=()=>{
        reset();seek(entry);parentNote=entry.id;
        $('replying').textContent='Reply to #'+(i+1);
        $('internal').checked=!!entry.internal;
        $('internal').disabled=true;
        $('body').focus();
      };
      article.append(reply);
    }
    $('notes').append(article);
  });
}
async function show() {
  reset();
  const index=$('asset').selectedIndex;
  item=collection.items[index];
  $('prev').disabled=index===0;
  $('next').disabled=index===collection.items.length-1;
  const video=item.mode==='video', prefix='/media/'+item.id+'/';
  $('movie').pause();
  $('movie').hidden=$('times').hidden=!video;
  $('still').hidden=video;
  $('movie').removeAttribute('src');
  $('movie').load();
  if (video) $('movie').src=prefix+'video'; else $('still').src=prefix+'poster';
  $('wave').hidden=!item.wave;
  if (item.wave) $('wave').src=prefix+'wave';
  $('original').hidden=!collection.original;
  $('download').hidden=!(video && collection.proxy);
  $('original').href=prefix+'original';
  $('download').href=prefix+'download';
  $('notes').replaceChildren();
  await refresh();
}
async function enter() {
  collection=await api('/collection');
  $('brand').textContent=collection.title;
  $('version').textContent='Revision '+collection.revision.slice(-10)+' · '+collection.role;
  $('asset').replaceChildren(...collection.items.map(i=>new Option(i.name,i.id)));
  $('compose').hidden=collection.role==='viewer';
  $('approve').hidden=$('changes').hidden=!['approver','staff'].includes(collection.role);
  $('internalLabel').hidden=collection.role!=='staff';
  $('login').reset();
  $('login').hidden=true;
  $('layout').hidden=$('leave').hidden=false;
  await show();
}
$('login').onsubmit=run(async()=>{
  await api('/session',{token:$('token').value,password:$('password').value});
  await enter();
});
$('leave').onclick=run(async()=>{await api('/logout',{});location.replace('/');});
$('asset').onchange=run(show);
$('next').onclick=run(()=>{$('asset').selectedIndex++;return show();});
$('prev').onclick=run(()=>{$('asset').selectedIndex--;return show();});
$('refresh').onclick=run(refresh);
$('cancel').onclick=reset;
$('now').onclick=()=>{$('start').value=$('end').value=$('movie').currentTime.toFixed(3);};
$('compose').onsubmit=run(async e=>{
  if (active) return;
  const target=item;
  active=true;
  try {
    await api('/notes/'+target.id,{id:crypto.randomUUID().replaceAll('-',''),kind:e.submitter?.value||'comment',
      body:$('body').value,region:region||null,internal:$('internal').checked,parent:parentNote,
      start_ms:Math.round(1000*Number($('start').value)),end_ms:Math.round(1000*Number($('end').value))});
    if (target===item){reset();await refresh();statusText('Saved to this revision.');}
  } finally {active=false;}
});
$('mark').onclick=()=>{
  $('movie').pause();
  if (item.mode==='video') $('now').click();
  $('drawing').hidden=!$('drawing').hidden;
  $('mark').textContent=$('drawing').hidden?'Mark an area':'Cancel marking';
};
$('clear').onclick=()=>area(null);
function point(e) {
  const r=$('drawing').getBoundingClientRect();
  return [(e.clientX-r.left)/r.width,(e.clientY-r.top)/r.height].map(x=>Math.min(1,Math.max(x,0)));
}
$('drawing').onpointerdown=e=>{drag=point(e);e.target.setPointerCapture(e.pointerId);};
$('drawing').onpointermove=e=>{
  if (!drag) return;
  const [x,y]=point(e);
  area([Math.min(x,drag[0]),Math.min(y,drag[1]),Math.abs(x-drag[0]),Math.abs(y-drag[1])]);
};
$('drawing').onpointerup=()=>{
  drag=null;
  if (region && (!region[2]||!region[3])) area(null);
  $('drawing').hidden=true;
  $('mark').textContent='Mark an area';
};
if (location.hash) {
  $('token').value=location.hash.slice(1);
  history.replaceState(null,'','/');
} else { enter().catch(()=>{}); }
