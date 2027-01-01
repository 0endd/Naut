// Only manage silent, looping feed clips and inline YouTube previews. Native
// autoplay already sleeps in WebView2, but script-started clips can run for hours.
;(()=>{
 if(window!==window.top||!window.IntersectionObserver)return
 const paused=new WeakMap(),interacted=new WeakSet(),small=new WeakSet()
 const youtube=/^(?:(?:www|m)\.)?youtube\.com$/.test(location.hostname)
 if(location.hostname==='music.youtube.com'||location.hostname==='open.spotify.com')return
 const ytPreview='ytd-video-preview,ytd-moving-thumbnail-renderer,yt-video-preview-view-model,#inline-preview-player,#video-preview'
 // Keep the first screen eager. Chromium decides when to fetch later
 // thumbnails, so fast scrolling needs no per-card visibility callbacks.
 if(youtube&&'loading' in HTMLImageElement.prototype){
  let current,timer,watch=false
  const selector='yt-thumbnail-view-model img,ytd-thumbnail img,.ytThumbnailViewModelImage img,yt-avatar-shape img,yt-img-shadow#avatar img'
  const mediaSelector=selector+',:is('+ytPreview+') video'
  const pending=new Set()
  let frame=0
  function retryCards(){
   frame=0
   const grid=current?.deref()
   if(!grid?.isConnected){pending.clear();return}
   for(const ref of pending){
    const node=ref.deref()
    if(grid&&node?.parentElement===grid)prepare(node,false)
   }
   pending.clear()
  }
  function prepare(card,retry=true){
   if(card.localName!=='ytd-rich-item-renderer'&&
      !(watch&&card.matches('ytd-compact-video-renderer,yt-lockup-view-model')))return
   // One scoped pass per card. Leave playing videos, explicit preload
   // policies and the first screen under the site's control.
   const thumbs=card.querySelectorAll(watch?selector:mediaSelector)
   // A renderer can be inserted one task before its thumbnail. Check once
   // at the next paint instead of observing every change inside the card.
   // A hidden tab can go a long time without an animation frame.
   if(retry&&pending.size<256&&(!thumbs.length||thumbs[0] instanceof HTMLVideoElement)){
    pending.add(new WeakRef(card))
    if(!frame)frame=requestAnimationFrame(retryCards)
   }
   for(const img of thumbs){
    if(img instanceof HTMLVideoElement){
     if(img.paused&&img.muted&&!img.controls&&!img.autoplay&&!img.srcObject&&
        !img.hasAttribute('preload')&&img.readyState===0&&!interacted.has(img))img.preload='none'
     continue
    }
    if(img.hasAttribute('loading')||img.fetchPriority==='high'||img.complete&&img.naturalWidth)continue
    img.loading='lazy'
    if(!img.hasAttribute('fetchpriority'))img.fetchPriority='low'
    if(!img.hasAttribute('decoding'))img.decoding='async'
   }
  }
  const changes=new MutationObserver(records=>{
   const grid=records[0].target
   if(!grid.isConnected||grid.childElementCount<=12)return
   // A feed often adds a batch of cards at once. Only the initial twelve
   // need a position check, regardless of how far the user has scrolled.
   const eager=new Set()
   for(let i=0;i<12;i++)eager.add(grid.children[i])
   for(const record of records)for(const card of record.addedNodes){
    if(card.nodeType===1&&card.parentNode===grid&&!eager.has(card))prepare(card)
   }
  })
  function bind(retries=0){
   clearTimeout(timer)
   const feed=location.pathname==='/'||/^\/feed(?:\/|$)/.test(location.pathname)||
    /^\/(?:@[^/]+|(?:channel|c|user)\/[^/]+)\/(?:videos|streams)\/?$/.test(location.pathname)
   // On watch pages only consider the recommendation list. Never
   // observe the player, its overlays, live chat or comment threads.
   watch=location.pathname==='/watch'
   let next=feed?document.querySelector('ytd-browse:not([hidden]) ytd-rich-grid-renderer > #contents'):null
   if(watch){
    const list=document.querySelector('ytd-watch-flexy:not([hidden]) #related ytd-watch-next-secondary-results-renderer #items')
    next=list?.querySelector(':scope > ytd-item-section-renderer > #contents')||list
   }
   if((feed||watch)&&!next&&retries)timer=setTimeout(()=>bind(retries-1),400)
   if(next&&next===current?.deref())return
   changes.disconnect()
   pending.clear()
   // Avoid pinning a removed results tree during in-page navigation.
   current=next&&new WeakRef(next)
   if(!next)return
   changes.observe(next,{childList:true})
   for(let i=12;i<next.children.length;i++)prepare(next.children[i])
  }
  const refresh=()=>bind(4)
  document.addEventListener('yt-navigate-finish',refresh)
  window.addEventListener('pageshow',refresh)
  if(document.readyState==='loading')document.addEventListener('DOMContentLoaded',refresh,{once:true})
  else refresh()
 }
 function preview(v){
  return v.muted&&!v.controls&&!v.srcObject&&!v.mediaKeys&&!v.ended&&
   !interacted.has(v)&&v!==document.pictureInPictureElement&&!document.fullscreenElement&&
   (youtube?!!v.closest(ytPreview):
    v.loop&&v.playsInline&&v.duration>0&&v.duration<=60)
 }
 let observer
 function pausePreview(v){
  if(v.paused||(!youtube&&!small.has(v))||!preview(v))return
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
   if(!v.isConnected){observer.unobserve(v);paused.delete(v);watching.delete(v);continue}
   const old=paused.get(v)
   if(!preview(v)){
    paused.delete(v);watching.delete(v);observer.unobserve(v)
    continue
   }
   const {width,height}=entry.boundingClientRect
   if(width>0&&width<=480&&height>0&&height<=340)small.add(v)
   else small.delete(v)
   if(entry.isIntersecting&&!document.hidden&&(!youtube||width>0&&height>0)){
    if(!old)continue
    paused.delete(v)
    if(v.paused&&v.currentSrc===old.src&&Math.abs(v.currentTime-old.time)<.25&&
       (!youtube||v.closest(ytPreview)?.matches(':hover')))v.play().catch(()=>{})
   }else pausePreview(v)
  }
 }
 const options={capture:true,passive:true}
 // A clip can request playback while buffering. Start observing before
 // its first decoded frame when metadata is already available. Recheck at
 // playing for clips whose duration was unknown when play was requested.
 const watching=new WeakSet()
 function observeClip(e){
  const v=e.target
  if(!(v instanceof HTMLVideoElement)||v.paused||!preview(v))return
  if(watching.has(v)&&!paused.has(v))return
  observer??=new IntersectionObserver(visibility,{rootMargin:youtube?'0px':'64px 0px'})
  watching.add(v)
  paused.delete(v)
  observer.unobserve(v)
  observer.observe(v)
  if(document.hidden&&youtube)pausePreview(v)
 }
 document.addEventListener('play',observeClip,options)
 document.addEventListener('playing',observeClip,options)
 for(const event of ['pause','emptied','volumechange','pointerdown','enterpictureinpicture']){
  document.addEventListener(event,e=>{
   const v=e.target
   if(!(v instanceof HTMLVideoElement))return
   if(event==='pointerdown'||event==='enterpictureinpicture')interacted.add(v)
   if(!observer||event==='pause'&&paused.has(v)||event==='volumechange'&&v.muted)return
   paused.delete(v)
   small.delete(v)
   watching.delete(v)
   observer.unobserve(v)
  },options)
 }
})()
