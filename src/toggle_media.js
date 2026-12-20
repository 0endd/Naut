// Toggle playback for media inside a tab without switching to it.
(()=>{
 const lastKey=Symbol.for('naut.lastMedia')
 const collect=win=>{
  const out=[]
  try{
   out.push(...win.document.querySelectorAll('video,audio'))
   for(let i=0;i<win.frames.length;i++)out.push(...collect(win.frames[i]))
  }catch{}
  return out
 }
 const items=collect(window)
 const active=items.filter(m=>!m.paused&&!m.ended&&m.readyState>=2)
 const yt=document.querySelector('#movie_player')
 const ytmBtn=document.querySelector('ytmusic-player-bar #play-pause-button,ytmusic-player-bar .play-pause-button')
 const spotBtn=document.querySelector('[data-testid="control-button-playpause"]')
 const wantPause=WANT_PAUSE
  ||active.length>0
  ||(yt&&typeof yt.getPlayerState==='function'&&yt.getPlayerState()===1)
  ||(spotBtn&&/pause/i.test(spotBtn.getAttribute('aria-label')||''))
 if(wantPause){
  if(spotBtn){spotBtn.click();return 'paused'}
  if(ytmBtn&&active.length){ytmBtn.click();return 'paused'}
  if(yt&&typeof yt.pauseVideo==='function'&&typeof yt.getPlayerState==='function'&&yt.getPlayerState()===1){
   yt.pauseVideo()
   return 'paused'
  }
  if(active.length){
   const primary=active.slice().sort((a,b)=>(b.clientWidth*b.clientHeight)-(a.clientWidth*a.clientHeight))[0]
   window[lastKey]=primary
   for(const m of active){try{m.pause()}catch{}}
   return 'paused'
  }
  if(ytmBtn){ytmBtn.click();return 'paused'}
  return 'paused'
 }
 if(spotBtn){spotBtn.click();return 'playing'}
 if(ytmBtn){ytmBtn.click();return 'playing'}
 if(yt&&typeof yt.playVideo==='function'){yt.playVideo();return 'playing'}
 const saved=window[lastKey]
 const target=(saved&&saved.isConnected&&(saved.currentSrc||saved.srcObject))?saved
  :items.filter(m=>m.currentSrc||m.srcObject).sort((a,b)=>(b.clientWidth*b.clientHeight)-(a.clientWidth*a.clientHeight))[0]
 if(target){
  window[lastKey]=target
  try{target.play()?.catch?.(()=>{})}catch{}
  return 'playing'
 }
 return 'none'
})()
