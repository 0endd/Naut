// Only manage silent, looping feed clips and inline YouTube previews. Native
// autoplay already sleeps in WebView2, but script-started clips can run for hours.
;(()=>{
 if(window!==window.top||!window.IntersectionObserver)return
 const paused=new WeakMap(),interacted=new WeakSet()
 const youtube=/(^|\.)youtube\.com$/.test(location.hostname)
 function preview(v){
  return v.muted&&!v.controls&&!v.srcObject&&!v.mediaKeys&&!v.ended&&
   !interacted.has(v)&&v!==document.pictureInPictureElement&&!document.fullscreenElement&&
   (youtube?!!v.closest('ytd-video-preview,ytd-moving-thumbnail-renderer,yt-video-preview-view-model'):
    v.loop&&v.playsInline&&v.duration>0&&v.duration<=60)
 }
 let observer
 function visibility(entries){
  for(const entry of entries){
   const v=entry.target
   if(!v.isConnected){observer.unobserve(v);paused.delete(v);continue}
   const old=paused.get(v)
   if(!preview(v)){
    paused.delete(v);observer.unobserve(v)
    continue
   }
   if(entry.isIntersecting){
    if(!old)continue
    paused.delete(v)
    if(v.paused&&v.currentSrc===old.src&&Math.abs(v.currentTime-old.time)<.25&&
       (!youtube||v.closest(':hover')))v.play().catch(()=>{})
   }else if(!v.paused&&entry.boundingClientRect.width>0&&entry.boundingClientRect.width<=480&&
     entry.boundingClientRect.height>0&&entry.boundingClientRect.height<=340){
    paused.set(v,{time:v.currentTime,src:v.currentSrc})
    v.pause()
   }
  }
 }
 const options={capture:true,passive:true}
 document.addEventListener('playing',e=>{
  const v=e.target
  if(!(v instanceof HTMLVideoElement)||!preview(v))return
  observer??=new IntersectionObserver(visibility,{rootMargin:'64px 0px'})
  paused.delete(v)
  observer.unobserve(v)
  observer.observe(v)
 },options)
 for(const event of ['pause','emptied','volumechange','pointerdown','enterpictureinpicture']){
  document.addEventListener(event,e=>{
   const v=e.target
   if(!(v instanceof HTMLVideoElement))return
   if(event==='pointerdown'||event==='enterpictureinpicture')interacted.add(v)
   if(!observer||event==='pause'&&paused.has(v)||event==='volumechange'&&v.muted)return
   paused.delete(v)
   observer.unobserve(v)
  },options)
 }
})()
