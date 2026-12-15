// Compare the browser's decoded SDR pixels with the same display LUT as the
// MP4 renderer. Keep the native player and its transport controls available.
let videoTable;
async function loadVideoTable(){
  const response=await fetch('/video-lut');
  if(!response.ok)throw Error('Video LUT unavailable');
  const table=new Uint8Array(await response.arrayBuffer());
  const n=Math.round(Math.cbrt(table.length/3));
  if(n<2||n>65||n*n*n*3!==table.length)throw Error('Invalid video LUT');
  const f=new Float32Array(256),base=new Uint8Array(256);
  for(let i=0;i<256;i++){
    const u=i*(n-1)/255;
    base[i]=Math.min(n-2,Math.floor(u));f[i]=u-base[i];
  }
  const row=3*n,plane=row*n;
  function slice(j,x,y){
    const a=table[j]+(table[j+3]-table[j])*x;
    j+=row;
    const b=table[j]+(table[j+3]-table[j])*x;
    return a+(b-a)*y;
  }
  return pixels=>{
    for(let i=0;i<pixels.length;i+=4){
      const r=pixels[i],g=pixels[i+1],b=pixels[i+2];
      const start=3*base[r]+row*base[g]+plane*base[b];
      const x=f[r],y=f[g],z=f[b];
      for(let j=0;j<3;j++){
        const a=slice(start+j,x,y);
        pixels[i+j]=a+(slice(start+j+plane,x,y)-a)*z;
      }
    }
  };
}
function linkVideoPreview(video){
  if(video.updateLut){video.updateLut();return}
  const preview=document.createElement('div'),surface=document.createElement('canvas'),label=document.createElement('small');
  preview.className='video-grade';preview.hidden=true;
  surface.setAttribute('aria-label','Graded video preview');
  surface.style.cssText='width:100%;display:block;border-radius:8px;background:var(--photo-well)';
  preview.append(label,surface);
  video.closest('.media').after(preview);
  const context=surface.getContext('2d',{willReadFrequently:true});
  let next=null,applyGrade,failed=false;
  function active(){return grade.getAttribute('aria-pressed')==='true'&&video.videoWidth&&video.readyState>=2}
  function paint(){
    if(!active()||!applyGrade||failed)return;
    try{
      const scale=Math.min(1,512/Math.max(video.videoWidth,video.videoHeight));
      const width=Math.max(1,Math.round(video.videoWidth*scale)),height=Math.max(1,Math.round(video.videoHeight*scale));
      if(surface.width!==width||surface.height!==height){surface.width=width;surface.height=height}
      context.drawImage(video,0,0,width,height);
      const frame=context.getImageData(0,0,width,height);
      applyGrade(frame.data);
      context.putImageData(frame,0,0);
      if(!video.paused&&!video.ended&&next===null){
        const render=()=>{next=null;paint()};
        next=video.requestVideoFrameCallback?video.requestVideoFrameCallback(render):requestAnimationFrame(render);
      }
    }catch{fail()}
  }
  function fail(){
    failed=true;surface.hidden=true;surface.style.display='none';
    label.textContent='This browser cannot preview the LUT on this video.';
  }
  video.updateLut=async()=>{
    preview.hidden=!active();
    if(preview.hidden||failed)return;
    label.textContent='Graded preview · original above';
    try{
      videoTable??=loadVideoTable();
      applyGrade=await videoTable;
      paint();
    }catch{fail()}
  };
  for(const event of ['loadeddata','playing','seeked','pause','ended','emptied'])video.addEventListener(event,video.updateLut);
  video.updateLut();
}
