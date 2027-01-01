// Runs once after the user presses the media button or switches away from a playing video.
// The original element keeps its decoder and audio. Only a local video track goes to the new view.
(async()=>{
 const docked=PLAYER_DOCKED
 AUTO_VIDEO_FINDER
 const candidates=[...document.querySelectorAll('video,audio')].filter(m=>m.readyState>=1&&(m.currentSrc||m.srcObject))
 const rank=m=>(!m.paused&&!m.ended?100:0)+(m.muted?0:15)+(m.videoWidth?8:0)+Math.min(6,m.clientWidth/200)
 // Spotify can keep its audio element outside the document. In that case
 // use only the visible web player's transport, timing and range controls.
 function siteTransport(){
  // Spotify exposes timing and volume through several properties of the
  // same few controls. Reuse those elements while the site keeps them live.
  const controls=new Map()
  const find=id=>{
   const node=controls.get(id)?.deref()
   if(node?.isConnected&&node.ownerDocument===document&&node.dataset.testid===id)return node
   const next=document.querySelector('[data-testid="'+id+'"]')
   if(next)controls.set(id,new WeakRef(next))
   else controls.delete(id)
   return next
  }
  const playButton=()=>find('control-button-playpause')
  const parseClock=str=>str.trim().replace(/^[-−]/,'').split(':').reduce((n,t)=>n*60+(Number(t)||0),0)
  const readTime=id=>parseClock(find(id)?.textContent||'')
  const range=id=>find(id)?.querySelector('input[type=range]')||find(id)?.closest('div')?.parentElement?.querySelector('input[type=range]')
  const level=()=>range('volume-bar')||range('volume-bar-slider')
  const progress=()=>range('playback-progressbar')
  const progressBar=()=>find('progress-bar')||find('playback-progressbar')?.querySelector('[data-testid="progress-bar"],[role="slider"]')||find('playback-progressbar')
  function setValue(input,value){
   if(!input)return
   const min=Number(input.min||0),max=Number(input.max||100)
   Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(input,String(min+(max-min)*value))
   for(const type of ['input','change'])input.dispatchEvent(new Event(type,{bubbles:true}))
  }
  function clickBar(bar,fraction){
   if(!bar)return
   const r=bar.getBoundingClientRect()
   if(!r.width||!r.height)return
   const x=r.left+Math.max(1,Math.min(r.width-1,r.width*fraction)),y=r.top+r.height/2
   const opts={bubbles:true,cancelable:true,view:window,clientX:x,clientY:y,button:0,buttons:1}
   try{bar.dispatchEvent(new PointerEvent('pointerdown',{...opts,pointerId:1,pointerType:'mouse',isPrimary:true}))}catch{}
   bar.dispatchEvent(new MouseEvent('mousedown',opts))
   try{bar.dispatchEvent(new PointerEvent('pointerup',{...opts,buttons:0,pointerId:1,pointerType:'mouse',isPrimary:true}))}catch{}
   bar.dispatchEvent(new MouseEvent('mouseup',{...opts,buttons:0}))
   bar.dispatchEvent(new MouseEvent('click',{...opts,buttons:0}))
  }
  if(!playButton())return null
  return {
   get isConnected(){return !!playButton()},
   get paused(){return navigator.mediaSession?.playbackState==='paused'||/^play\b/i.test(playButton()?.ariaLabel||'')},
   get duration(){
    const raw=(find('playback-duration')?.textContent||'').trim()
    if(!raw)return 0
    return /^[-−]/.test(raw)?this.currentTime+parseClock(raw):parseClock(raw)
   },
   get currentTime(){return readTime('playback-position')},
   set currentTime(seconds){
    const dur=this.duration
    if(!dur)return
    const fraction=Math.max(0,Math.min(1,seconds/dur))
    setValue(progress(),fraction)
    clickBar(progressBar(),fraction)
   },
   get volume(){const input=level();return input?Number(input.value)/Number(input.max||100):1},
   set volume(value){setValue(level(),value)},
   get muted(){return !this.volume},
   set muted(value){if(value!==this.muted)find('volume-bar-toggle-mute-button')?.click()},
   get canSeek(){return !!(progress()||progressBar())},
   get canVolume(){return !!level()},
   play(){playButton()?.click();return Promise.resolve()},
   pause(){playButton()?.click()}
  }
 }
 const remote=docked?null:siteTransport()
 const media=docked?findAutoVideo():(candidates.sort((a,b)=>rank(b)-rank(a)).find(m=>!remote||(!m.paused&&!m.muted))||remote)
 if(!media)return 'empty'
 const isRemote=!!remote&&media===remote
 const music=!docked&&(!media.videoWidth||location.hostname==='music.youtube.com'||location.hostname==='open.spotify.com'||isRemote)
 if(!music&&media.mediaKeys)return 'unsupported'
 const w=window.open('about:blank','_blank','popup')
 if(!w)return 'unsupported'
 // The popup can exist one event loop turn before WebView2 attaches
 // its message channel. Never post a queue to the opener by mistake.
 const expires=performance.now()+2000
 while(!w.closed&&!w.chrome?.webview&&performance.now()<expires)
  await new Promise(resolve=>setTimeout(resolve,10))
 if(w.closed||!w.chrome?.webview)return 'unsupported'
 return await build(music)
 async function build(music){
 const d=w.document
 const send=action=>{if(!w.closed)w.chrome.webview.postMessage(action)}
 const paths={
  more:'M5 12h.01M12 12h.01M19 12h.01',
  shuffle:'M3 6h2c6 0 7 12 13 12h3m-3-3 3 3-3 3M3 18h2q3 0 5-4m4-5q2-3 4-3h3m-3-3 3 3-3 3',
  repeat:'M4 12V9q0-4 4-4h11m-3-3 3 3-3 3M20 12v3q0 4-4 4H5m3 3-3-3 3-3',
  mic:'M9 5a3 3 0 0 1 6 0v7a3 3 0 0 1-6 0ZM5 10v2a7 7 0 0 0 14 0v-2m-7 9v3',
  like:'M7 10H3v11h4Zm0 0 5-8q4 0 2 7h5q3 0 2 4l-2 6q-.5 2-3 2H7',
  dislike:'M7 14H3V3h4Zm0 0 5 8q4 0 2-7h5q3 0 2-4l-2-6q-.5-2-3-2H7',
  previous:'M5 5v14M19 5v14L8 12Z',next:'M19 5v14M5 5v14l11-7Z',
  play:'M7 4v16l13-8Z',pause:'M8 5v14M16 5v14',
  close:'M6 6l12 12M18 6 6 18',back:'M8 5 3 10l5 5M3 10h9a7 7 0 0 1 7 7',
  left:'M5 8V3M5 8h5M5 8a9 9 0 1 1-1 8',
  right:'M19 8V3m0 5h-5m5 0a9 9 0 1 0 1 8',
  sound:'M3 9h4l5-4v14l-5-4H3ZM16 9a4 4 0 0 1 0 6M19 6a8 8 0 0 1 0 12',
  muted:'M3 9h4l5-4v14l-5-4H3ZM16 9l6 6m0-6-6 6',
  music:'M9 17V5l11-2v12M9 9l11-2M9 17a3 2.5 0 1 1-6 0 3 2.5 0 0 1 6 0M20 15a3 2.5 0 1 1-6 0 3 2.5 0 0 1 6 0',
  detach:'M14 4h6v6M10 14 20 4M18 13v5a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h5',
  lock:'M6 10h12a1 1 0 0 1 1 1v9a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1v-9a1 1 0 0 1 1-1ZM8 10V7a4 4 0 0 1 8 0v3',
  shrink:'M4 14h6v6M20 10h-6V4M14 10l7-7M3 21l7-7',
  expand:'M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7'
 }
 const el=(tag,name,parent,text)=>{
  const n=d.createElement(tag)
  n.className=name;if(text)n.textContent=text
  parent.append(n);return n
 }
 function glyph(node,key){
  const make=n=>d.createElementNS('http://www.w3.org/2000/svg',n)
  const svg=make('svg'),path=make('path')
  svg.setAttribute('viewBox','0 0 24 24')
  path.setAttribute('d',paths[key])
  if(['play','next','previous'].includes(key))path.setAttribute('fill','currentColor')
  if(key==='more')path.setAttribute('stroke-width',3.6)
  if(key==='pause')path.setAttribute('stroke-width',4)
  svg.append(path)
  if(key==='left'||key==='right'){
   const number=make('text')
   number.setAttribute('x','12');number.setAttribute('y','15.7');number.textContent='10'
   svg.append(number)
  }
  node.replaceChildren(svg)
 }
 function button(parent,key,label,action){
  const b=el('button',key,parent);b.title=label;b.setAttribute('aria-label',label)
  glyph(b,key);b.onclick=action;return b
 }
 function slider(parent,name,label){
  const input=el('input',name,parent);input.type='range';input.min=0;input.max=1;input.step=.001;input.setAttribute('aria-label',label)
  return input
 }
 function value(input,level){
  input.value=level
  input.style.setProperty('--percent',(level*100).toFixed(2)+'%')
 }
 const sheet=new w.CSSStyleSheet()
 sheet.replaceSync(PLAYER_CSS)
 d.adoptedStyleSheets=[sheet]
 const body=d.body
 body.className=(music?'music':'video')+(docked?' docked':'')+(PLAYER_MOTION?' animated':'')
 PLAYER_PALETTE
 let paintNotice=()=>{},colours=null
 function setPlayerTheme(theme){
  const pair=Array.isArray(theme)?theme:music?theme?.music:null
  if(colours)for(const key of Object.keys(colours))body.style.removeProperty(key)
  colours=pair?palette(...pair):null
  body.classList.toggle('custom',!!colours)
  if(colours)for(const [key,value] of Object.entries(colours))body.style.setProperty(key,value)
  paintNotice()
 }
 w[Symbol.for('naut.playerTheme')]=setPlayerTheme
 setPlayerTheme(PLAYER_THEME)
 const root=el('main','',body)
 const top=el('div','top',root)
 function metadata(){
  const meta=navigator.mediaSession?.metadata
  const title=meta?.title||document.querySelector('[data-testid="context-item-link"],ytmusic-player-bar .title')?.textContent?.trim()
  const artist=meta?.artist||document.querySelector('[data-testid="context-item-info-artist"],ytmusic-player-bar .byline a')?.textContent?.trim()
  return {title,artist,artwork:meta?.artwork}
 }
 const meta=metadata()
 const title=meta?.title||document.title||location.hostname
 const artist=meta?.artist||location.hostname.replace(/^www\./,'')
 let art,previous,next,restoreSource=()=>{},cleaned=false
 const info=el('div','info',top)
 if(music){
  art=el('div','art',info)
  const disc=el('div','disc',art)
  glyph(el('div','label',disc),'music')
 }
 const copy=el('div','copy',info)
 el('strong','',copy,title)
 if(music)el('small','',copy,artist)
 const actionsWrap=music?top:el('div','topActions',top)
 button(actionsWrap,'lock','Lock position (Ctrl+Shift+L)',()=>send('lock'))
 let compactBtn
 if(music)compactBtn=button(actionsWrap,'shrink','Compact player',()=>{
  const next=!body.classList.contains('compact')
  body.classList.toggle('compact',next)
  glyph(compactBtn,next?'expand':'shrink')
  compactBtn.title=next?'Expand player':'Compact player'
  compactBtn.setAttribute('aria-label',compactBtn.title)
  compactBtn.setAttribute('aria-pressed',String(next))
  if(next)nextBtn.before(play)
  else root.querySelector('.tools .shuffle')?.after(play)
  send(next?'music-compact':'music-full')
  if(!next)refreshTrack()
 })
 if(!music&&docked)button(actionsWrap,'detach','Pop out to separate window',()=>send('detach'))
 if(!music&&!docked)button(actionsWrap,'music','Switch to music player',async()=>{
  cleanup()
  body.replaceChildren()
  try{
   await build(true)
   body.classList.add('open')
   send('music-layout')
  }catch{send('close')}
 })
 button(actionsWrap,'back','Return to tab',()=>send('return'))
 const closeButton=button(actionsWrap,'close','Close player',()=>send('close'))
 const controls=el('div','controls',root)
 const timeline=el('div','timeline',controls)
 const current=el('time','',timeline,'0:00')
 const seekWrap=el('div','seekWrap',timeline)
 const seek=slider(seekWrap,'seek','Seek')
 const seekTip=el('div','seekTip',seekWrap)
 VIDEO_PREVIEW
 const preview=music?null:videoPreview()
 // Only video needs a separate label alongside its thumbnail.
 const seekLabel=music?seekTip:el('time','',seekTip)
 const end=el('time','',timeline,'0:00')
 const row=el('div','row',controls)
 const transport=el('div','transport',row)
 const jump=seconds=>{
  const dur=media.duration
  if(!Number.isFinite(dur)||dur<=0)return
  const target=Math.max(0,Math.min(dur,(media.currentTime||0)+seconds))
  seekHoldUntil=performance.now()+350
  value(seek,Math.min(1,Math.max(0,target/dur)))
  seekTo(target)
 }
 function toggle(){if(media.paused)media.play().catch(()=>{});else media.pause()}
 if(music)previous=button(transport,'previous','Previous track',()=>skip(false))
 if(!music)button(transport,'left','Back 10 seconds',()=>jump(-10))
 const play=button(transport,'play','Play',toggle)
 if(!music)button(transport,'right','Forward 10 seconds',()=>jump(10))
 if(music)next=button(transport,'next','Next track',()=>skip(true))
 const nextBtn=next
 if(!music){
  const timing=el('div','videoTime',controls)
  timing.append(current,el('span','slash',timing,'/'),end)
 }
 const rightTools=music?root:el('div','rightTools',row)
 let syncSpeed
 if(!music){
  const speeds=[1,1.25,1.5,2,0.75]
  const speedBtn=el('button','speed',rightTools,'1x')
  speedBtn.title='Playback speed'
  speedBtn.setAttribute('aria-label','Playback speed')
  syncSpeed=()=>{
   const r=Number(media.playbackRate)||1
   speedBtn.textContent=(Number.isInteger(r)?r:Number(r.toFixed(2)))+'x'
  }
  speedBtn.onclick=()=>{
   const cur=Number(media.playbackRate)||1
   const idx=speeds.findIndex(v=>Math.abs(v-cur)<0.05)
   const next=speeds[(idx+1)%speeds.length]
   try{media.playbackRate=next}catch{}
   syncSpeed()
  }
  syncSpeed()
 }
 const volume=el('div','volume',rightTools)
 const mute=button(volume,'sound','Mute',toggleMute)
 const level=slider(volume,'level','Volume')
 if(!music){
  info.remove()
  top.id='videoOptions'
  top.setAttribute('aria-label','Video options')
  root.onpointerenter=()=>reveal()
  root.onpointerleave=()=>{
   if(seeking||dragging||drag||root.querySelector(':active:is(input,button),:focus-visible'))return
   body.classList.add('idle')
  }
  root.onfocusin=()=>reveal()
 }
 MUSIC_PANEL
 // Send only plain music data to the native player. The site owns the
 // media element, permissions, network requests and immediate input events.
 const requests=new Map()
 let requestId=0
 function musicData(op,fields){
  if(cleaned||w.closed)return Promise.resolve(null)
  return new Promise(resolve=>{
   const id=++requestId
   const done=value=>{w.clearTimeout(timeout);requests.delete(id);resolve(value)}
   const timeout=w.setTimeout(()=>done(null),2000)
   requests.set(id,done)
   try{send('music-data:'+id+':'+JSON.stringify({op,...fields}))}
   catch{done(null)}
  })
 }
 function onMusicData(e){requests.get(e.data?.nautMusic)?.(e.data.value)}
 if(music)w.chrome.webview.addEventListener('message',onMusicData)
 const panel=music?musicPanel():null
 const format=n=>{
  const total=Math.max(0,Math.floor(n||0)),h=Math.floor(total/3600),m=Math.floor((total%3600)/60),s=String(total%60).padStart(2,'0')
  return h?h+':'+String(m).padStart(2,'0')+':'+s:m+':'+s
 }
 let seeking=false,seekPointer=null,seekHoldUntil=0
 function seekTo(seconds){
  if(!Number.isFinite(seconds))return
  const dur=media.duration
  const target=Number.isFinite(dur)&&dur>0?Math.max(0,Math.min(dur,seconds)):Math.max(0,seconds)
  if(isRemote){
   media.currentTime=target
  }else{
   let usedApi=false
   const api=document.getElementById('movie_player')||document.querySelector('ytmusic-player')?.playerApi
   if(typeof api?.seekTo==='function'){
    try{api.seekTo(target,true);usedApi=true}catch{}
   }
   if(!usedApi){
    try{media.currentTime=target}catch{}
   }else{
    try{if(Math.abs((media.currentTime||0)-target)>1.2)media.currentTime=target}catch{}
   }
  }
  displayTime(target,dur)
 }
 function displayTime(seconds,duration){
  const elapsed=format(seconds)
  if(current.textContent!==elapsed)current.textContent=elapsed
  const label=Number.isFinite(duration)&&duration>0?elapsed+' / '+format(duration):'LIVE'
  if(seek.getAttribute('aria-valuetext')!==label)seek.setAttribute('aria-valuetext',label)
 }
 function progress(){
  if(!music&&body.classList.contains('idle'))return
  const seconds=media.currentTime||0
  panel?.showTime(seconds)
  const duration=media.duration,live=!Number.isFinite(duration)||duration<=0
  const total=live?'LIVE':format(duration)
  if(end.textContent!==total)end.textContent=total
  if(!music&&live!==current.hidden){
   current.hidden=live
   end.previousElementSibling.hidden=live
  }
  const disabled=live||(isRemote&&!media.canSeek)
  if(seek.disabled!==disabled){
   seek.disabled=disabled
   if(disabled)cancelSeek()
  }
  if(seeking||performance.now()<seekHoldUntil)return
  displayTime(seconds,duration)
  value(seek,live?1:Math.min(1,Math.max(0,seconds/duration)))
 }
 // YouTube restores its own saved volume after media element changes.
 // Keep the player and the element in agreement, including at zero.
 const youtube=music&&location.hostname==='music.youtube.com'
 const youtubePlayer=()=>youtube&&(document.getElementById('movie_player')||document.querySelector('ytmusic-player')?.playerApi)
 let lastAudible=0,previousSound=null
 function readVolume(){
  const api=youtubePlayer()
  const reported=api?.getVolume?.()
  const original=document[Symbol.for('naut.tabVolume')]?.sourceLevel
  const amount=Number.isFinite(reported)?reported/100:
   !isRemote&&typeof original==='function'?original(media):media.volume
  return media.muted||api?.isMuted?.()?0:Math.max(0,Math.min(1,amount))
 }
 function setLevel(position){
  const api=youtubePlayer()
  const amount=music?position*position:position
  const percent=amount>0?Math.max(1,Math.round(amount*100)):0
  if(position===0){
   media.muted=true
   api?.mute?.()
  }
  if(typeof api?.setVolume==='function'){
   api.setVolume(percent)
  }else media.volume=amount
  if(position>0){
   if(api?.isMuted?.()){
    api.unMute?.()
    // YouTube can raise quiet levels to 5% on unmute.
    api.setVolume(percent)
   }
   if(media.muted)media.muted=false
   lastAudible=position
  }
  audio()
 }
 function toggleMute(){
  if(readVolume()>0)setLevel(0)
  else setLevel(lastAudible||0.25)
 }
 function audio(){
  const disabled=isRemote&&!media.canVolume
  if(level.disabled!==disabled)level.disabled=disabled
  const amount=readVolume()
  const silent=!amount
  const position=music?Math.sqrt(amount):amount
  if(position>0)lastAudible=position
  if(previousSound!==silent){
   previousSound=silent
   glyph(mute,silent?'muted':'sound')
   mute.title=silent?'Unmute':'Mute'
   mute.setAttribute('aria-label',mute.title)
  }
  if(!level.matches(':active'))value(level,position)
  const label='Volume '+Math.round(position*100)+'%'
  if(level.title!==label){
   level.title=label
   level.setAttribute('aria-valuetext',label)
  }
 }
 let lastPaused
 function playback(){
  const paused=media.paused
  if(lastPaused===paused)return
  lastPaused=paused
  glyph(play,paused?'play':'pause')
  play.title=paused?'Play':'Pause';play.setAttribute('aria-label',play.title)
  body.classList.toggle('playing',!paused)
  reveal()
 }
 const fractionAt=e=>{
  const r=seek.getBoundingClientRect()
  if(!r.width)return +seek.value||0
  return Math.max(0,Math.min(1,(e.clientX-r.left)/r.width))
 }
 function hideSeekTip(){
  seekTip.classList.remove('show')
  preview?.hide()
 }
 function showSeekTip(frac){
  const dur=media.duration
  if(!Number.isFinite(dur)||dur<=0||seek.disabled){hideSeekTip();return}
  const seconds=dur*frac
  seekLabel.textContent=format(seconds)
  const at=(frac*100).toFixed(2)+'%'
  if(music)seekTip.style.left=at
  else seekTip.style.setProperty('--at',at)
  preview?.show(seconds,dur)
  seekTip.classList.add('show')
 }
 const applyFraction=(frac,commit)=>{
  value(seek,frac)
  const dur=media.duration
  if(!Number.isFinite(dur)||dur<=0)return
  displayTime(dur*frac,dur)
  if(commit||(music&&!isRemote)){
   seekHoldUntil=performance.now()+(commit?450:250)
   seekTo(dur*frac)
  }
 }
 seek.onpointerdown=e=>{
  if(e.button||seek.disabled||seeking)return
  e.preventDefault()
  seeking=true
  seekPointer=e.pointerId
  try{seek.setPointerCapture(e.pointerId)}catch{}
  const f=fractionAt(e)
  showSeekTip(f)
  applyFraction(f,music&&!isRemote)
  reveal()
 }
 seek.onpointermove=e=>{
  if(seeking&&seekPointer!==e.pointerId)return
  const f=fractionAt(e)
  showSeekTip(f)
  if(seeking)applyFraction(f,false)
 }
 function cancelSeek(e){
  if(seeking&&e?.pointerId!=null&&e.pointerId!==seekPointer)return
  hideSeekTip()
  if(!seeking)return
  seeking=false
  seekPointer=null
  seekHoldUntil=0
  progress()
 }
 seek.onpointerleave=()=>{if(!seeking)hideSeekTip()}
 seek.onpointerup=e=>{
  if(!seeking||seekPointer!==e.pointerId)return
  seeking=false
  seekPointer=null
  hideSeekTip()
  applyFraction(fractionAt(e),true)
  reveal()
 }
 seek.onpointercancel=cancelSeek
 seek.onlostpointercapture=cancelSeek
 w.addEventListener('blur',cancelSeek)
 seek.oninput=()=>{
  if(seeking)return
  applyFraction(+seek.value,true)
 }
 // Keyboard changes already dispatch input. Handling change as well
 // seeks the same time twice and can restart buffering.
 level.oninput=()=>{
  const position=Number(level.value)
  value(level,position)
  setLevel(position)
 }
 level.onchange=audio
 w.__nautLock=on=>{
  body.classList.toggle('locked',!!on)
  const lock=actionsWrap.querySelector('.lock')
  lock.title=on?'Unlock position (Ctrl+Shift+L)':'Lock position (Ctrl+Shift+L)'
  lock.setAttribute('aria-label',lock.title)
  lock.setAttribute('aria-pressed',String(!!on))
  reveal()
 }
 // Coalesce pointer events into one native move per rendered frame.
 function coalesce(action){
  let frame=0
  function flush(){
   if(!frame)return
   w.cancelAnimationFrame(frame)
   frame=0
   send(action)
  }
  return {
   queue(){if(!frame)frame=w.requestAnimationFrame(flush)},
   flush
  }
 }
 const dragMove=coalesce('drag-move')
 let idle,drag,dragging=false,suppressClick=false,mirror,track,timer,capture
 function reveal(){
  if(music)return
  if(body.classList.contains('idle')){body.classList.remove('idle');progress()}
  w.clearTimeout(idle)
  idle=w.setTimeout(()=>{
   if(!drag&&!dragging&&!seeking&&!top.matches(':hover')&&!controls.matches(':hover')&&!controls.querySelector(':focus-visible')){
    body.classList.add('idle')
   }
  },1200)
 }
 root.onpointerdown=e=>{
  if(drag||body.classList.contains('locked')||e.button||e.target.closest('button,input,.resize,.side,.controls'))return
  drag=[e.screenX,e.screenY,e.pointerId]
  if(!docked){
   try{e.target.setPointerCapture(e.pointerId)}catch{}
   send('drag-start')
  }
 }
 root.onpointermove=e=>{
  if(drag&&drag[2]!==e.pointerId)return
  if(drag&&(!(e.buttons&1)||body.classList.contains('locked'))){endDrag(e);return}
  if(dragging){dragMove.queue();return}
  if(drag&&Math.hypot(e.screenX-drag[0],e.screenY-drag[1])>4){
   dragging=true
   if(docked){
    try{root.setPointerCapture(e.pointerId)}catch{}
    send('drag-start')
   }
   dragMove.queue()
  }
  reveal()
 }
 const endDrag=e=>{
  if(!drag||(e?.pointerId!=null&&drag[2]!==e.pointerId))return
  drag=null
  if(dragging){
   dragging=false;suppressClick=true
   w.setTimeout(()=>suppressClick=false,0)
   try{if(e?.pointerId!=null)root.releasePointerCapture(e.pointerId)}catch{}
   dragMove.flush();send('drag-end')
  }else if(!docked)send('drag-end')
  reveal()
 }
 root.onpointerup=endDrag
 root.onpointercancel=endDrag
 root.onlostpointercapture=endDrag
 const cancelDrag=()=>endDrag()
 w.addEventListener('blur',cancelDrag)
 d.onkeydown=e=>{
  if(e.key==='Escape')send('close')
  else if(!e.target.closest('button,input')){
   if(e.key===' '||e.key==='k'||e.key==='K'){e.preventDefault();toggle()}
   if(e.key==='ArrowLeft'||e.key==='j'||e.key==='J')jump(-10)
   if(e.key==='ArrowRight'||e.key==='l'||e.key==='L')jump(10)
   if(e.key==='m'||e.key==='M')toggleMute()
  }
  reveal()
 }
 if(!music)for(const edge of ['nw','ne','sw','se','n','s','e','w']){
  const handle=el('div','resize '+edge,body)
  if(docked){
   let active=false
   handle.onpointerdown=e=>{
    if(e.button)return
    e.preventDefault();e.stopPropagation();active=true
    try{handle.setPointerCapture(e.pointerId)}catch{}
    send('size-start:'+edge)
   }
   const resizeMove=coalesce('size-move')
   handle.onpointermove=()=>{if(active)resizeMove.queue()}
   const stop=e=>{
    if(!active)return
    active=false
    try{if(e?.pointerId!=null)handle.releasePointerCapture(e.pointerId)}catch{}
    resizeMove.flush();send('size-end')
   }
   handle.onpointerup=stop
   handle.onpointercancel=stop
  }else handle.onmousedown=e=>{if(!e.button){e.preventDefault();send('size:'+edge)}}
 }
 function trackControl(next){
  // Only trigger transport controls. An unrelated page's Next link is never a target.
  const yt=next?'next-button':'previous-button'
  const track=next?'next':'previous'
  const selectors=[
   next?'.ytp-next-button':'.ytp-prev-button',
   'ytmusic-player-bar .'+yt,'ytmusic-player-bar #'+yt,
   '[data-testid="control-button-skip-'+(next?'forward':'back')+'"]',
   'button[aria-label="'+track+' track" i]','button[aria-label="'+track+' song" i]',
   '.playControls__'+(next?'next':'prev'),
   'ytmusic-player-bar [aria-label="'+track+'" i]'
  ]
  // A page without track controls should only need a single DOM search.
  const matches=document.querySelectorAll(selectors.join(','))
  if(!matches.length)return null
  for(const selector of selectors){
   const control=Array.prototype.find.call(matches,node=>node.matches(selector))
   if(control&&!control.matches(':disabled,[disabled],[aria-disabled="true"],[hidden]'))return control
  }
  return null
 }
 function skip(next){
  const target=trackControl(next)
  if(!target)return
  target.click()
  w.setTimeout(refreshTrack,120)
 }
 let lastArtwork=null,imageGeneration=0
 async function loadArtwork(meta){
  const images=Array.from(meta?.artwork||[])
  const siteImage=document.querySelector('ytmusic-player-bar img.image,ytmusic-player-bar .thumbnail-image-wrapper img,ytmusic-player-bar img, [data-testid="cover-art-image"],[data-testid="now-playing-widget"] img, [data-testid="now-playing-bar"] img')
  const fallback=siteImage?.currentSrc||siteImage?.src
  if(lastArtwork&&lastArtwork.fallback===fallback&&lastArtwork.poster===media.poster&&
     lastArtwork.images.length===images.length&&images.every((v,i)=>
     v.src===lastArtwork.images[i].src&&v.sizes===lastArtwork.images[i].sizes))return
  lastArtwork={images,fallback,poster:media.poster}
  const generation=++imageGeneration
  const order=images.length>1?await musicData('artwork',{sizes:images.map(i=>Math.max(0,parseInt(i.sizes,10)||0))}):null
  if(cleaned||w.closed||generation!==imageGeneration)return
  const candidates=(order||images.map((_,i)=>i)).map(i=>images[i].src)
  candidates.push(fallback,media.poster)
  const sources=[]
  for(const source of candidates){
   if(!source)continue
   try{
    const u=new URL(source,document.baseURI)
    if(u.username||u.password||(!['https:','blob:','data:'].includes(u.protocol)&&!(u.protocol==='http:'&&location.protocol==='http:')))continue
    if(u.protocol==='data:'&&!/^data:image\/(png|jpeg|webp|avif|gif);/i.test(u.href))continue
    if(!sources.includes(u.href))sources.push(u.href)
   }catch{}
  }
  function tryNext(){
   if(w.closed||generation!==imageGeneration)return
   const url=sources.shift()
   if(!url){
    art.classList.remove('loaded')
    art.querySelector('.cover')?.remove()
    root.querySelector('.ambient')?.remove()
    return
   }
   const img=new w.Image()
   img.alt='';img.decoding='async';img.className='cover';img.referrerPolicy='no-referrer'
   img.onerror=tryNext
   img.onload=()=>{
    if(w.closed||generation!==imageGeneration)return
    if(img.naturalWidth<12){tryNext();return}
    const blur=img.cloneNode()
    blur.className='ambient'
    root.querySelector('.ambient')?.remove()
    art.prepend(blur)
    art.querySelector('.cover')?.remove()
    art.append(img);art.classList.add('loaded')
   }
   img.src=url
  }
  tryNext()
 }
 let trackWatch,trackTimer,trackNode,trackTitle,trackBar,trackArtist,checkedAt=0
 let sessionTitle,sessionArtist,sessionCover
 function scheduleTrack(){
  if(trackTimer||cleaned||w.closed)return
  trackTimer=w.setTimeout(()=>{trackTimer=0;refreshTrack()},100)
 }
 function observeTrack(){
  const titleNode=document.querySelector('title')
  const track=document.querySelector('ytmusic-player-bar .title,[data-testid="context-item-link"]')
  const byline=document.querySelector('ytmusic-player-bar .byline,[data-testid="context-item-info-artist"]')
  const bar=document.querySelector('ytmusic-player-bar img.image,[data-testid="cover-art-image"]')
  if(trackWatch&&titleNode===trackTitle&&track===trackNode&&bar===trackBar&&byline===trackArtist)return
  trackWatch?.disconnect()
  trackTitle=titleNode;trackNode=track;trackBar=bar;trackArtist=byline
  trackWatch=new MutationObserver(scheduleTrack)
  for(const node of [trackTitle,trackNode,trackArtist])if(node)trackWatch.observe(node,{childList:true,characterData:true,subtree:true})
  if(bar)trackWatch.observe(bar,{attributes:true,attributeFilter:['src','srcset']})
 }
 function refreshTrack(){
  if(w.closed||cleaned||!music)return
  checkedAt=performance.now()
  observeTrack()
  const session=navigator.mediaSession?.metadata
  sessionTitle=session?.title;sessionArtist=session?.artist;sessionCover=session?.artwork?.[0]?.src
  const latest=metadata()
  if(isRemote){progress();audio();playback()}
  else if(youtube)audio()
  const now=latest?.title||document.title||location.hostname
  if(copy.firstChild.textContent!==now)copy.firstChild.textContent=now
  const by=latest?.artist||location.hostname.replace(/^www\./,'')
  if(copy.lastChild.textContent!==by)copy.lastChild.textContent=by
  const noPrevious=!trackControl(false),noNext=!trackControl(true)
  if(previous.disabled!==noPrevious)previous.disabled=noPrevious
  if(next.disabled!==noNext)next.disabled=noNext
  loadArtwork(latest)
  return panel.update()
 }
 // Keep the source playing once, hide only its picture and restore its
 // exact styling on return. No second audio track is attached to the popup.
 function coverSource(){
  if(media.tagName!=='VIDEO'||!media.parentElement)return ()=>{}
  const player=media.closest('.html5-video-player')
  const anchor=player||media
  const parent=player||media.parentElement
  const notice=document.createElement('div')
  notice.setAttribute('data-naut-player','')
  const css=(el,props)=>{for(const [name,val] of Object.entries(props))el.style.setProperty(name,val,'important')}
  css(notice,{position:'absolute',left:'0',top:'0','z-index':'2147483646',overflow:'hidden','pointer-events':'auto','box-sizing':'border-box',margin:'0',padding:'0',border:'0',background:'#11111b',display:'block'})
  const shadow=notice.attachShadow({mode:'closed'})
  const panel=document.createElement('div')
  const label=document.createElement('strong')
  const restore=document.createElement('button')
  const symbol=document.createElementNS('http://www.w3.org/2000/svg','svg')
  symbol.setAttribute('viewBox','0 0 24 24')
  const path=document.createElementNS(symbol.namespaceURI,'path')
  path.setAttribute('d','M21 8V4H3v15h6M12 11h10v9H12ZM7 8l2 2M6 10h3V7')
  symbol.append(path)
  css(symbol,{width:'40px',height:'40px',stroke:'#b9adff','stroke-width':'1.55',fill:'none','stroke-linejoin':'round','stroke-linecap':'round'})
  label.textContent='Playing in pop-out'
  restore.type='button';restore.textContent='Return to tab'
  css(panel,{width:'100%',height:'100%',display:'flex','align-items':'center','justify-content':'center','flex-direction':'column',gap:'14px',background:'radial-gradient(ellipse at 50% 42%,#2b2644,#141420 69%)',color:'#f6f4ff',font:'16px "Segoe UI",sans-serif'})
  css(label,{font:'600 17px "Segoe UI",sans-serif'})
  css(restore,{background:'#d9ccff',color:'#211633',font:'600 14px "Segoe UI",sans-serif',padding:'10px 18px',border:'none','border-radius':'24px',cursor:'pointer'})
  panel.append(symbol,label,restore);shadow.append(panel)
  restore.onclick=()=>send('return')
  for(const type of ['pointerdown','pointerup','click','dblclick','mousedown','mouseup','keydown','keyup'])notice.addEventListener(type,e=>e.stopPropagation())
  paintNotice=()=>{
   css(notice,{background:colours?.['--strip']||'#11111b'})
   css(panel,{background:colours?.['--surface']||'radial-gradient(ellipse at 50% 42%,#2b2644,#141420 69%)',color:colours?.['--text']||'#f6f4ff'})
   css(symbol,{stroke:colours?.['--accent']||'#b9adff'})
   css(restore,{background:colours?.['--picked']||'#d9ccff',color:colours?.['--on-picked']||'#211633'})
  }
  paintNotice()
  const opacity=media.style.getPropertyValue('opacity')
  const priority=media.style.getPropertyPriority('opacity')
  parent.append(notice)
  function fit(){
   if(!anchor.isConnected)return
   if(!notice.isConnected)parent.append(notice)
   if(player){
    css(notice,{width:'100%',height:'100%'})
   }else{
    const r=anchor.getBoundingClientRect()
    const pos=notice.getBoundingClientRect()
    const x=(parseFloat(notice.style.left)||0)+r.left-pos.left
    const y=(parseFloat(notice.style.top)||0)+r.top-pos.top
    css(notice,{left:x+'px',top:y+'px',width:r.width+'px',height:r.height+'px'})
   }
   const small=anchor.clientHeight<150||anchor.clientWidth<240
   symbol.style.display=small?'none':'block'
   label.style.display=anchor.clientHeight<88?'none':'block'
  }
  const observer=new ResizeObserver(fit)
  observer.observe(anchor)
  fit()
  css(media,{opacity:'0'})
  return ()=>{
   observer.disconnect();notice.remove()
   if(media.style.opacity==='0'){
    if(opacity)media.style.setProperty('opacity',opacity,priority)
    else media.style.removeProperty('opacity')
   }
  }
 }
 function syncAspect(){
  if(!music&&media.videoWidth&&media.videoHeight){
   send('aspect:'+media.videoWidth+'x'+media.videoHeight)
   resizeMirror()
  }
 }
 // Limit the independent pop-out track to its display size. The site's player,
 // download quality, frame rate and audio stay untouched.
 let sizing,lastSize=''
 function resizeMirror(){
  if(!capture||cleaned||w.closed||!PLAYER_SAVER)return
  w.clearTimeout(sizing)
  sizing=w.setTimeout(()=>{
   if(cleaned||w.closed||!track||track.readyState!=='live'||!media.videoWidth)return
   const budget=PLAYER_MAX_HEIGHT||Infinity
   const scale=Math.min(1,budget/media.videoHeight,Math.max(w.innerWidth*w.devicePixelRatio/media.videoWidth,w.innerHeight*w.devicePixelRatio/media.videoHeight))
   if(scale<=0||w.innerWidth<80||w.innerHeight<45)return
   const width=2*Math.ceil(media.videoWidth*scale/2),height=2*Math.ceil(media.videoHeight*scale/2)
   const key=width+'x'+height
   if(key===lastSize)return
   lastSize=key
   const settings=scale===1?{}:{width:{ideal:width},height:{ideal:height},resizeMode:{ideal:'crop-and-scale'}}
   track.applyConstraints(settings).catch(()=>{})
  },150)
 }
 const events=isRemote?{}:{resize:syncAspect,loadedmetadata:refreshTrack,timeupdate:progress,durationchange:progress,play:playback,pause:playback,volumechange:audio}
 if(!music)events.ratechange=syncSpeed
 // A site can reuse its audio or video element for the next track.
 // Discard any pending pointer release before the new timeline is used.
 if(!isRemote)events.emptied=events.loadstart=()=>{
  cancelSeek()
  preview?.release()
  seekHoldUntil=0
  progress()
  syncSpeed?.()
 }
 function cleanup(){
  if(cleaned)return
  cleaned=true
  preview?.release()
  if(!w.closed){
   w.removeEventListener('blur',cancelSeek)
   w.removeEventListener('blur',cancelDrag)
   w.removeEventListener('pagehide',cleanup)
  }
  ++imageGeneration
  trackWatch?.disconnect()
  if(!w.closed)w.clearTimeout(trackTimer)
  if(music&&!w.closed)w.chrome.webview.removeEventListener('message',onMusicData)
  for(const done of requests.values())done(null)
  clearInterval(timer)
  if(!w.closed){
   w.clearTimeout(sizing)
   w.clearTimeout(idle)
   w.removeEventListener('resize',resizeMirror)
  }
  restoreSource()
  panel?.dispose()
  for(const [name,fn] of Object.entries(events))media.removeEventListener(name,fn)
  if(!w.closed)delete w[Symbol.for('naut.playerTheme')]
  if(mirror){mirror.pause();mirror.srcObject=null;mirror.remove()}
  if(track)track.onended=null
  track?.stop()
  capture?.getTracks().forEach(t=>t.stop())
  window.removeEventListener('pagehide',close)
  delete window[Symbol.for('naut.endPlayer')]
 }
 function close(){send('close');cleanup()}
 try{
  if(!music){
   mirror=el('video','picture',root)
   mirror.muted=true;mirror.playsInline=true
   mirror.onclick=()=>{if(!suppressClick)toggle();suppressClick=false}
   mirror.ondblclick=e=>{
    const r=mirror.getBoundingClientRect()
    if(e.clientX<r.left+r.width*.35)jump(-10)
    else if(e.clientX>r.left+r.width*.65)jump(10)
   }
   // Clone an existing live track so closing the player never stops the source.
   if(media.srcObject?.getVideoTracks)track=media.srcObject.getVideoTracks()[0]?.clone()
   else{
    capture=media.captureStream()
    capture.getAudioTracks().forEach(t=>t.stop())
    track=capture.getVideoTracks()[0]
   }
   if(!track){cleanup();return 'unsupported'}
   mirror.srcObject=new w.MediaStream([track])
   await Promise.race([mirror.play(),new Promise((_,reject)=>setTimeout(reject,2600))])
   if(!mirror.videoWidth||track.muted){cleanup();return 'unsupported'}
   track.onended=close
   if(capture&&PLAYER_SAVER){
    w.addEventListener('resize',resizeMirror)
    resizeMirror()
   }
  }
  if(w.closed){cleanup();return 'unsupported'}
  syncAspect();progress();audio();playback()
  const firstQueue=refreshTrack()
  if(!music&&!root.matches(':hover'))body.classList.add('idle')
  // Auto-PiP is already behind another tab. Keep the source composited so
  // returning to it requires no style changes or video layer reconstruction.
  if(!docked)restoreSource=coverSource()
  for(const [name,fn] of Object.entries(events))media.addEventListener(name,fn)
  window.addEventListener('pagehide',close,{once:true})
  window[Symbol.for('naut.endPlayer')]=cleanup
  timer=setInterval(()=>{
   if(w.closed){cleanup();return}
   if(!media.isConnected){close();return}
   if(!music)return
   // The page only needs a full scan on metadata changes. Keep the
   // transport clock responsive even on sites with no media events.
   const latest=navigator.mediaSession?.metadata
   // Compare raw hints, including a cleared MediaSession. Don't traverse
   // a stable player's DOM just because the playback clock ticked.
   const stable=(latest?.title||trackNode?.isConnected)&&!panel.needsCheck()
   if(performance.now()-checkedAt>=(stable?15000:4500)||
      latest?.title!==sessionTitle||latest?.artist!==sessionArtist||
      latest?.artwork?.[0]?.src!==sessionCover||
      (trackNode&&!trackNode.isConnected)||(trackBar&&!trackBar.isConnected)||
      (trackArtist&&!trackArtist.isConnected)||(trackTitle&&!trackTitle.isConnected))refreshTrack()
   else if(isRemote){progress();audio();playback()}
   else if(youtube)audio()
  },music?1000:2000)
  w.addEventListener('pagehide',cleanup,{once:true})
  if(firstQueue)await firstQueue
  return music?'music':'video'
 }catch{cleanup();return 'unsupported'}
 }
})()
