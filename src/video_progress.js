// Track and restore playback position for long-form videos across top frames and iframes.
;(()=>{
 const MARK=Symbol.for('naut.vpInstalled')
 if(window[MARK])return
 window[MARK]=true
 const isTop=window===window.top
 const MIN_DURATION=60
 let childKey=''
 let childUrl=''
 let childProg=null
 let pendingSeek=null
 let seekToken=0
 let lastActivity=-Infinity
 let lastReport=-Infinity
 let readyNotified=false

 function ytUrlId(){
  try{
   const h=location.hostname.toLowerCase()
   if(h==='youtu.be')return location.pathname.replace(/^\/+/,'').split('/')[0]||null
   if(h==='youtube.com'||h.endsWith('.youtube.com')){
    if(location.pathname==='/watch')return new URLSearchParams(location.search).get('v')||null
   }
  }catch{}
  return null
 }
 function pageKey(){
  const yt=ytUrlId()
  if(yt)return 'yt:'+yt
  try{
   const u=new URL(location.href)
   const q=[...u.searchParams]
    .filter(([k])=>!/^(t|time_continue|start|seek|timestamp|utm_.*|fbclid|gclid|si)$/i.test(k))
    .sort()
    .map(([k,v])=>k+'='+v)
    .join('&')
   return u.origin+u.pathname+(q?'?'+q:'')+(u.hash.startsWith('#/')?u.hash:'')
  }catch{return location.href}
 }
 function isYouTubeAd(){
  try{
   return !!document.querySelector('.html5-video-player.ad-showing,.html5-video-player.ad-interrupting')
  }catch{return false}
 }
 function collectShadowVideos(root,out){
  // A feed can contain thousands of elements. Avoid a full node list for
  // each shadow tree when checking progress on tab switches.
  const walk=document.createTreeWalker(root,NodeFilter.SHOW_ELEMENT)
  for(let el=walk.nextNode();el;el=walk.nextNode()){
   const shadow=el.shadowRoot
   if(!shadow)continue
   for(const v of shadow.querySelectorAll('video'))out.push(v)
   collectShadowVideos(shadow,out)
  }
 }
 function collectVideos(doc,out){
  if(!doc)return
  try{
   for(const v of doc.querySelectorAll('video'))out.push(v)
  }catch{}
  try{
   for(const f of doc.querySelectorAll('iframe')){
    try{
     if(f.contentDocument)collectVideos(f.contentDocument,out)
    }catch{}
   }
  }catch{}
  if(!out.length)collectShadowVideos(doc,out)
 }
 function readLocal(){
  // Never store a scrolling YouTube preview as playback progress for the feed.
  if((location.hostname==='www.youtube.com'||location.hostname==='m.youtube.com')&&
    (location.pathname==='/'||['feed','results','shorts'].includes(location.pathname.split('/')[1])))return null
  if(isYouTubeAd())return null
  const wantYt=ytUrlId()
  let ytPlayer=null
  if(wantYt){
   try{
    const p=document.getElementById('movie_player')
    if(p&&typeof p.getCurrentTime==='function'&&typeof p.getDuration==='function'){
     const vid=p.getVideoData?.()?.video_id
     if(vid&&vid!==wantYt)return null
     const d=Number(p.getDuration()),t=Number(p.getCurrentTime())
     const v=p.querySelector?.('video')||null
     if(Number.isFinite(d)&&d>=MIN_DURATION&&Number.isFinite(t)&&t>=0){
      return {t,d,ended:!!(v&&v.ended)||p.getPlayerState?.()===0,video:v,yt:p}
     }
     ytPlayer=p
    }
   }catch{}
  }
  const videos=[]
  collectVideos(document,videos)
  let best=null,bestScore=-1
  for(const v of videos){
   if(!v||v.readyState<1)continue
   const d=v.duration,t=v.currentTime
   if(!Number.isFinite(d)||d<MIN_DURATION||!Number.isFinite(t)||t<0)continue
   if(v.loop&&v.muted)continue
   let area=0
   try{
    const r=v.getBoundingClientRect()
    if(r.width>=120&&r.height>=80)area=r.width*r.height
   }catch{}
   const playing=!v.paused&&!v.ended
   if(!playing&&area===0&&videos.length>1)continue
   const score=(playing?1e12:0)+area+d
   if(score>bestScore){
    bestScore=score
    best={t,d,ended:!!v.ended,video:v,yt:ytPlayer}
   }
  }
  return best
 }
 function broadcastToIframes(msg){
  try{
   for(const f of document.querySelectorAll('iframe')){
    try{f.contentWindow?.postMessage(msg,'*')}catch{}
   }
  }catch{}
 }
 function signalActivity(){
  const now=performance.now()
  if(now-lastActivity<8000)return
  lastActivity=now
  if(isTop)window.ipc?.postMessage('naut-video-active')
  else window.top.postMessage({__nautVp:'active'},'*')
 }
 function reportToTop(force){
  const now=performance.now()
  if(!force&&now-lastReport<2500)return
  lastReport=now
  const info=readLocal()
  if(!info)return
  try{
   window.top.postMessage({__nautVp:'prog',t:info.t,d:info.d,ended:info.ended},'*')
  }catch{}
 }
 function markResumed(token){
  if(!pendingSeek||pendingSeek.token!==token)return
  pendingSeek.done=true
  if(!isTop){
   try{window.top.postMessage({__nautVp:'resumed',token},'*')}catch{}
  }
 }
 function tryApplySeek(){
  const p=pendingSeek
  if(!p||p.done)return
  if(isTop&&p.key!==pageKey()){pendingSeek=null;return}
  const info=readLocal()
  if(!info)return
  if(p.t>=info.d-5){markResumed(p.token);return}
  if(p.appliedAt>0){
   // If an HLS/DASH/MSE player resets currentTime near 0 when playback starts, re-apply once.
   if(!p.rechecked&&info.t<3&&Date.now()-p.appliedAt<5000){
    p.rechecked=true
    try{
     if(info.yt&&typeof info.yt.seekTo==='function')info.yt.seekTo(p.t,true)
     else if(info.video)info.video.currentTime=p.t
    }catch{}
    markResumed(p.token)
    return
   }
   if(Math.abs(info.t-p.t)<=5||Date.now()-p.appliedAt>=2500){
    markResumed(p.token)
   }
   return
  }
  // Respect sites that already resumed themselves past the intro.
  if(info.t>=15||Math.abs(info.t-p.t)<=3){
   markResumed(p.token)
   return
  }
  p.appliedAt=Date.now()
  // Store only the seek position and token. A site can replace the entire
  // player during navigation and retries already find the current player.
  try{
   if(info.yt&&typeof info.yt.seekTo==='function')info.yt.seekTo(p.t,true)
   else if(info.video)info.video.currentTime=p.t
  }catch{}
  const tok=p.token
  setTimeout(()=>{
   if(!pendingSeek||pendingSeek.token!==tok||pendingSeek.done)return
   const cur=readLocal()
   if(!cur)return
   if(cur.t<3&&!pendingSeek.rechecked){
    pendingSeek.rechecked=true
    try{
     if(cur.yt&&typeof cur.yt.seekTo==='function')cur.yt.seekTo(pendingSeek.t,true)
     else if(cur.video)cur.video.currentTime=pendingSeek.t
    }catch{}
   }
   markResumed(tok)
  },900)
 }

 document.addEventListener('loadedmetadata',e=>{
  if(!(e.target instanceof HTMLVideoElement))return
  if(!isTop&&!readyNotified){
   readyNotified=true
   try{window.top.postMessage({__nautVp:'ready'},'*')}catch{}
  }
  tryApplySeek()
 },{capture:true,passive:true})
 document.addEventListener('durationchange',e=>{
  if(e.target instanceof HTMLVideoElement)tryApplySeek()
 },{capture:true,passive:true})
 document.addEventListener('canplay',e=>{
  if(e.target instanceof HTMLVideoElement)tryApplySeek()
 },{capture:true,passive:true})
 function trackPlayback(e){
  const video=e.target
  if(!(video instanceof HTMLVideoElement)||video.paused||video.ended||video.muted&&video.loop)return
  signalActivity()
  if(!isTop)reportToTop(false)
 }
 document.addEventListener('playing',e=>{
  if(e.target instanceof HTMLVideoElement)tryApplySeek()
  trackPlayback(e)
 },{capture:true,passive:true})
 document.addEventListener('timeupdate',trackPlayback,{capture:true,passive:true})
 document.addEventListener('seeking',e=>{
  if(!(e.target instanceof HTMLVideoElement))return
  if(pendingSeek&&pendingSeek.appliedAt>0&&Date.now()-pendingSeek.appliedAt>1200){
   if(Math.abs(e.target.currentTime-pendingSeek.t)>5&&e.target.currentTime>3){
    markResumed(pendingSeek.token)
   }
  }
 },{capture:true,passive:true})

 if(!isTop){
  for(const ev of ['pause','seeked','ended']){
   document.addEventListener(ev,e=>{
    if(e.target instanceof HTMLVideoElement)reportToTop(true)
   },{capture:true,passive:true})
  }
  window.addEventListener('pagehide',()=>reportToTop(true),{passive:true})
  window.addEventListener('message',e=>{
   const d=e.data
   if(!d||typeof d!=='object')return
   if(d.__nautVp==='ping'){
    reportToTop(true)
    broadcastToIframes({__nautVp:'ping'})
   }else if(d.__nautVp==='seek'&&typeof d.t==='number'&&Number.isFinite(d.t)&&d.t>=3&&typeof d.token==='number'){
    pendingSeek={t:d.t,token:d.token,done:false,rechecked:false,appliedAt:0}
    tryApplySeek()
    broadcastToIframes({__nautVp:'seek',t:d.t,token:d.token})
   }
  })
  try{window.top.postMessage({__nautVp:'ready'},'*')}catch{}
  return
 }

 childKey=pageKey()
 childUrl=location.href

 window.addEventListener('message',e=>{
  const d=e.data
  if(e.source===window||!d||typeof d!=='object')return
  if(d.__nautVp==='active'){signalActivity();return}
  if(!['prog','ready','resumed'].includes(d.__nautVp))return
  const key=pageKey()
  if(key!==childKey){childKey=key;childUrl=location.href;childProg=null}
  if(d.__nautVp==='prog'&&typeof d.t==='number'&&Number.isFinite(d.t)&&d.t>=0&&typeof d.d==='number'&&Number.isFinite(d.d)&&d.d>=MIN_DURATION){
   childProg={t:d.t,d:d.d,ended:!!d.ended,at:Date.now()}
   childUrl=location.href
  }else if(d.__nautVp==='ready'){
   if(pendingSeek&&!pendingSeek.done&&pendingSeek.key===key&&e.source&&e.source!==window){
    try{e.source.postMessage({__nautVp:'seek',t:pendingSeek.t,token:pendingSeek.token},'*')}catch{}
   }
  }else if(d.__nautVp==='resumed'&&typeof d.token==='number'){
   if(pendingSeek&&pendingSeek.token===d.token)pendingSeek.done=true
  }
 })

 Object.defineProperty(window,Symbol.for('naut.vpRead'),{value:()=>{
  const key=pageKey()
  if(key!==childKey){childKey=key;childUrl=location.href;childProg=null}
  const local=readLocal()
  if(local)return {t:local.t,d:local.d,ended:local.ended,url:location.href}
  if(childProg)return {t:childProg.t,d:childProg.d,ended:childProg.ended,url:childUrl||location.href}
  return null
 }})
 Object.defineProperty(window,Symbol.for('naut.vpResume'),{value:(target)=>{
  if(typeof target!=='number'||!Number.isFinite(target)||target<3)return
  const key=pageKey()
  seekToken++
  const tok=seekToken
  pendingSeek={t:target,key,token:tok,done:false,rechecked:false,appliedAt:0}
  tryApplySeek()
  broadcastToIframes({__nautVp:'seek',t:target,token:tok})
  setTimeout(()=>{
   if(pendingSeek&&pendingSeek.token===tok&&!pendingSeek.done&&pageKey()===key){
    tryApplySeek()
    broadcastToIframes({__nautVp:'seek',t:target,token:tok})
   }
  },1200)
 }})
})()
