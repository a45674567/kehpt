'use strict';
const $ = id => document.getElementById(id);
const statusText = text => $('status').textContent = text;
let collection, item, region, parentNote, drag, active;
let reviewId;
const scoped=path=>reviewId ? path+'?review='+encodeURIComponent(reviewId) : path;
async function api(path, data) {
  const res = await fetch(scoped(path), data === undefined ? {} : {
    method:'POST', headers:{'Content-Type':'application/json','X-Kehpt':'1'}, body:JSON.stringify(data)
  });
  if (res.status===413) throw new Error('File or invitation size limit reached. Remove the file or ask the sender.');
  if (res.status===422 && (data?.mention || data?.attachment)) {
    const detail=(await res.json()).detail;
    if (detail==='Mention unavailable for this comment') throw new Error('That handle cannot receive this comment. Check the handle and access.');
    throw new Error('Check the comment, time range, handle and file. Use a simple filename with one extension.');
  }
  if (res.status===412) throw new Error('Approval blocked. Ask the sender to verify the original and preview.');
  if (res.status===409) throw new Error('Feedback changed. Refresh and try again.');
  if (res.status===403) {
    $('layout').hidden=true;
    $('login').hidden=false;
    unload();
    item=collection=reviewId=null;
    $('leave').hidden=true;
    $('version').textContent='Private review';
    $('brand').textContent='Kehpt';
    $('notes').replaceChildren();
    $('decision').textContent='';
    $('inboxTitle').textContent='';
    $('mentionList').replaceChildren();
    $('inbox').open=false;
    $('reference').replaceChildren();
    $('asset').replaceChildren();
    for (const link of ['original','download']) $(link).removeAttribute('href');
    reset();
    throw new Error('Access unavailable. Check the invitation or contact the sender.');
  }
  if (!res.ok) throw new Error('Could not complete this action. Check the time range and comment.');
  return res.json();
}
function run(task) { return async event => {
  if (event) event.preventDefault();
  try { statusText(''); await task(event); } catch(e) {statusText(e.message);}
};}
// The current revision drives elapsed time. The reference never drives feedback.
const movie=$('movie'), follower=$('referenceMovie');
let waiting=false;
const paired=()=>!$('side').hidden && !follower.hidden;
function clearMedia(video) {
  video.pause();
  video.removeAttribute('src');
  video.load();
}
function unload() {
  clearMedia(movie);
  clearMedia(follower);
  for(const id of ['still','referenceStill','wave']) $(id).removeAttribute('src');
}
function compare() {
  const slot=$('reference').selectedIndex-1;
  const enabled=slot>=0;
  $('panes').classList.toggle('paired',enabled);
  $('currentLabel').hidden=$('side').hidden=$('help').hidden=!enabled;
  clearMedia(follower);
  $('referenceStill').removeAttribute('src');
  if (!enabled) return;
  const video=item.mode==='video';
  $('otherRev').textContent=item.references[slot].slice(-10);
  follower.hidden=!video;
  $('referenceStill').hidden=video;
  $('help').textContent='Loading reference…';
  const src=scoped('/reference/'+item.id+'/'+slot);
  if(video) follower.src=src;
  else $('referenceStill').src=src;
}
function failedReference(){
  if (!$('side').hidden) $('help').textContent='Reference unavailable. Check access with the sender.';
}
$('referenceStill').onerror=follower.onerror=failedReference;
$('referenceStill').onload=()=>{$('help').textContent='Marks and feedback apply to the current image only.';};
function align(force=false) {
  if (!paired() || follower.readyState<1 || follower.error) return;
  const ended=movie.currentTime>=follower.duration;
  const target=Math.min(movie.currentTime,follower.duration);
  // Correct drift without repeatedly seeking through a slow decoder.
  const slip=Math.abs(follower.currentTime-target);
  if ((force && slip>0.001) || (!follower.seeking && slip>0.08)) follower.currentTime=target;
  follower.playbackRate=movie.playbackRate;
  const hint=ended?'Reference ended. Showing its last frame.':
    'Use the current video to play or seek. The reference is muted.';
  if ($('help').textContent!==hint) $('help').textContent=hint;
  if (ended || waiting || movie.paused || movie.seeking || movie.ended) follower.pause();
  else if (follower.paused) follower.play().catch(e=>{
    if(e.name!=='AbortError') failedReference();
  });
}
movie.onwaiting=()=>{waiting=true;follower.pause();};
movie.onplaying=()=>{waiting=false;align(true);};
for (const event of ['pause','seeking','seeked','ratechange','ended']) {
  movie.addEventListener(event,()=>align(true));
}
movie.ontimeupdate=()=>align();
follower.onloadedmetadata=()=>align(true);
$('reference').onchange=compare;

function area(box) {
  $('rect').hidden=!box;
  region=box;
  if (box) ['left','top','width','height'].forEach((p,i)=>$('rect').style[p]=box[i]*100+'%');
}
function reset() {
  drag=null;
  parentNote=null;
  $('replying').textContent='';
  $('internal').disabled=false;
  $('compose').reset();
  $('extras').open=false;
  updateExtras();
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
function updateExtras() {
  const name=$('mention').value.trim(), file=$('file').files[0];
  $('removeFile').hidden=!file;
  const choices=[name,file?.name].filter(Boolean);
  $('extrasLabel').textContent=choices.length?choices.join(' · '):
    collection?.attachments?'Mention or attach a file':'Mention someone';
}
$('mention').oninput=$('file').onchange=updateExtras;
$('removeFile').onclick=()=>{$('file').value='';updateExtras();$('file').focus();};
function encodeFile(file) {
  if (!file.size || file.size>2*1024*1024) throw new Error('Choose a non-empty file up to 2 MiB.');
  return new Promise((resolve,reject)=>{
    const reader=new FileReader();
    reader.onload=()=>resolve({name:file.name,data:reader.result.split(',')[1]});
    reader.onerror=()=>reject(new Error('Could not read that file. Choose it again.'));
    reader.readAsDataURL(file);
  });
}
function inbox(messages) {
  $('inbox').hidden=!collection.handle;
  $('mentionList').replaceChildren();
  if (!collection.handle) return;
  $('inboxTitle').textContent='@'+collection.handle+' · Mentions ('+messages.length+')';
  if (!messages.length) $('mentionList').textContent='No mentions yet. Choose Refresh to check.';
  for (const m of messages) {
    const index=collection.items.findIndex(i=>i.id===m.fid);
    if (index<0) continue;
    const jump=document.createElement('button');
    jump.textContent=collection.items[index].name+' · '+(m.start_ms/1000).toFixed(3)+' s';
    jump.onclick=run(async()=>{
      if ($('body').value || $('file').files.length || $('mention').value || parentNote) {
        throw new Error('Post or reset your draft before jumping to a mention.');
      }
      $('inbox').open=false;
      if (item.id!==m.fid) {
        $('asset').selectedIndex=index;
        await show();
      } else await refresh();
      const target=$('event-'+m.id);
      if (target) {target.click();target.focus();}
    });
    $('mentionList').append(jump);
  }
}
async function refresh() {
  const target=item;
  const [entries,messages]=await Promise.all([
    api('/notes/'+target.id),collection.handle?api('/mentions'):[]
  ]);
  if (target!==item) return;
  inbox(messages);
  $('notes').replaceChildren();
  if (!entries.length) $('notes').textContent='No feedback on this revision yet.';
  const latest=entries.filter(n=>!n.internal && ['approve','changes'].includes(n.kind)).at(-1);
  const verdict=latest ? (latest.kind==='approve'?'Approved':'Changes requested') : 'Awaiting decision';
  $('decision').textContent=verdict+' · '+item.name+' · '+collection.revision.slice(-10);
  const closed=new Set();
  for(const entry of entries){
    if(entry.kind==='resolve') closed.add(entry.parent);
    if(entry.kind==='reopen') closed.delete(entry.parent);
  }
  const numbers=new Map(entries.map((n,i)=>[n.id,i+1]));
  entries.forEach((entry,i)=>{
    const article=document.createElement('article');
    article.classList.toggle('private',!!entry.internal);
    article.classList.toggle('reply',!!entry.parent);
    article.classList.toggle('resolved',closed.has(entry.id));
    const button=document.createElement('button');
    button.textContent='#'+(i+1)+' · '+(entry.start_ms/1000).toFixed(3)+' s · '+entry.kind+(entry.internal?' · internal':'')+(closed.has(entry.id)?' · resolved':'');
    button.id='event-'+entry.id;
    button.onclick=()=>seek(entry);
    if (entry.mentioned) {
      article.classList.add('mentioned');
      const tag=document.createElement('strong');
      tag.textContent='Mentioned you';
      article.append(tag);
    }
    const activity=['resolve','reopen','reaction'].includes(entry.kind);
    if (activity) {
      article.classList.add('activity');
      button.textContent='#'+(i+1)+' · '+entry.body+' on #'+numbers.get(entry.parent)+(entry.internal?' · internal':'');
    }
    const p=document.createElement('p');
    p.textContent=(entry.parent?'Reply to #'+numbers.get(entry.parent)+' · ':'')+entry.body;
    article.append(button);
    if (!activity && p.textContent) article.append(p);
    if (entry.attachment) {
      const link=document.createElement('a');
      link.href=scoped('/attachments/'+target.id+'/'+entry.id);
      link.textContent='Download '+entry.attachment.name+' · '+Math.ceil(entry.attachment.bytes/1024)+' KiB';
      link.title='SHA-256 '+entry.attachment.sha256;
      article.append(link);
    }
    if (collection.role!=='viewer' && !activity) {
      const controls=document.createElement('div');
      controls.className='controls';
      const reply=document.createElement('button');
      reply.textContent='Reply';
      reply.onclick=()=>{
        reset();seek(entry);parentNote=entry.id;
        $('replying').textContent='Reply to #'+(i+1);
        $('internal').checked=!!entry.internal;
        $('internal').disabled=true;
        $('body').focus();
      };
      controls.append(reply);
      function action(label,kind) {
        const btn=document.createElement('button');
        btn.textContent=label;
        btn.setAttribute('aria-label',label+' on comment '+(i+1));
        btn.onclick=run(async()=>{
          btn.disabled=true;
          try {
            await api('/notes/'+target.id,{id:crypto.randomUUID().replaceAll('-',''),kind,
              parent:entry.id,internal:!!entry.internal,body:label,start_ms:entry.start_ms,end_ms:entry.end_ms});
            if (target===item) {
              await refresh();
              $('notes').focus({preventScroll:true});
              statusText('Updated comment '+(i+1)+'.');
            }
          } finally {btn.disabled=false;}
        });
        controls.append(btn);
      }
      if (entry.kind==='comment') {
        action('Agree','reaction');
        if (!entry.parent && ['approver','staff'].includes(collection.role)) {
          if (closed.has(entry.id)) action('Reopen','reopen');
          else action('Resolve','resolve');
        }
      }
      article.append(controls);
    }
    $('notes').append(article);
  });
}
async function show() {
  reset();
  const index=$('asset').selectedIndex;
  item=collection.items[index];
  $('prev').hidden=$('next').hidden=collection.items.length===1;
  $('asset').hidden=collection.items.length===1;
  $('prev').disabled=index===0;
  $('next').disabled=index===collection.items.length-1;
  const video=item.mode==='video', prefix='/media/'+item.id+'/';
  waiting=false;
  $('reference').replaceChildren(new Option('Off',''), ...item.references.map((rev,i)=>
    new Option((i+1)+' · '+rev.slice(-10), String(i))));
  $('compare').hidden=!item.references.length;
  $('currentRev').textContent=collection.revision.slice(-10);
  compare();
  clearMedia(movie);
  $('movie').hidden=$('times').hidden=!video;
  $('still').hidden=video;
  if (video) $('movie').src=scoped(prefix+'video'); else $('still').src=scoped(prefix+'poster');
  $('wave').hidden=!item.wave;
  if (item.wave) $('wave').src=scoped(prefix+'wave');
  $('original').hidden=!collection.original;
  $('download').hidden=!(video && collection.proxy);
  $('original').href=scoped(prefix+'original');
  $('download').href=scoped(prefix+'download');
  $('notes').replaceChildren();
  $('decision').textContent='';
  await refresh();
}
async function enter() {
  collection=await api('/collection');
  reviewId=collection.review;
  $('brand').textContent=collection.title;
  $('version').textContent='Revision '+collection.revision.slice(-10)+' · '+collection.role;
  $('asset').replaceChildren(...collection.items.map(i=>new Option(i.name,i.id)));
  $('compose').hidden=collection.role==='viewer';
  $('approve').hidden=$('changes').hidden=!['approver','staff'].includes(collection.role);
  $('internalLabel').hidden=collection.role!=='staff';
  $('attach').hidden=!collection.attachments;
  $('login').reset();
  $('login').hidden=true;
  $('layout').hidden=$('leave').hidden=false;
  await show();
}
$('login').onsubmit=run(async()=>{
  reviewId=(await api('/session',{token:$('token').value,password:$('password').value})).review;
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
  const file=$('file').files[0], mention=$('mention').value.trim() || null;
  const kind=e.submitter?.value||'comment';
  const event={id:crypto.randomUUID().replaceAll('-',''),kind,mention,
    body:$('body').value,region:region||null,internal:$('internal').checked,parent:parentNote,
    start_ms:Math.round(1000*Number($('start').value)),end_ms:Math.round(1000*Number($('end').value))};
  try {
    if (kind!=='comment' && (file || mention)) throw new Error('Post the comment with its mention or file before recording a decision.');
    if (kind==='comment' && !event.body.trim()) throw new Error('Enter a comment.');
    if (kind==='approve') statusText('Checking the original and preview…');
    if (file) {
      statusText('Attaching file…');
      event.attachment=await encodeFile(file);
      if (item!==target || $('file').files[0]!==file) return;
    }
    await api('/notes/'+target.id,event);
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
// Following a second invitation on the same page changes only the fragment.
window.addEventListener('hashchange',()=>{if(location.hash) location.reload();});
if (location.hash) {
  $('token').value=location.hash.slice(1);
  history.replaceState(null,'','/');
} else { enter().catch(()=>{}); }
