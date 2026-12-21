// Only manage silent, looping feed clips and inline YouTube previews. Native
// autoplay already sleeps in WebView2, but script-started clips can run for hours.
;(()=>{
 if(window!==window.top||!window.IntersectionObserver)return
 const paused=new WeakMap(),interacted=new WeakSet(),small=new WeakSet()
 const youtube=/(^|\.)youtube\.com$/.test(location.hostname)
 function preview(v){
  return v.muted&&!v.controls&&!v.srcObject&&!v.mediaKeys&&!v.ended&&
   !interacted.has(v)&&v!==document.pictureInPictureElement&&!document.fullscreenElement&&
   (youtube?!!v.closest('ytd-video-preview,ytd-moving-thumbnail-renderer,yt-video-preview-view-model'):
    v.loop&&v.playsInline&&v.duration>0&&v.duration<=60)
 }
 let observer
 function pausePreview(v){
  if(v.paused||!small.has(v)||!preview(v))return
  paused.set(v,{time:v.currentTime,src:v.currentSrc})
  v.pause()
 }
 // IntersectionObserver may keep the same viewport when a WebView is
 // hidden. Recheck only previews we paused once the tab becomes visible.
 document.addEventListener('visibilitychange',()=>{
  if(!observer)return
  for(const v of document.getElementsByTagName('video')){
   if(document.hidden)pausePreview(v)
   else if(paused.has(v)){
    observer.unobserve(v)
    observer.observe(v)
   }
  }
 })
 function visibility(entries){
  for(const entry of entries){
   const v=entry.target
   if(!v.isConnected){observer.unobserve(v);paused.delete(v);continue}
   const old=paused.get(v)
   if(!preview(v)){
    paused.delete(v);observer.unobserve(v)
    continue
   }
   const {width,height}=entry.boundingClientRect
   if(width>0&&width<=480&&height>0&&height<=340)small.add(v)
   else small.delete(v)
   if(entry.isIntersecting&&!document.hidden){
    if(!old)continue
    paused.delete(v)
    if(v.paused&&v.currentSrc===old.src&&Math.abs(v.currentTime-old.time)<.25&&
       (!youtube||v.closest(':hover')))v.play().catch(()=>{})
   }else pausePreview(v)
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
   small.delete(v)
   observer.unobserve(v)
  },options)
 }
})()
