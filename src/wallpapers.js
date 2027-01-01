let desktopInfo=null,desktopTimer,wallTimer,wallRelease,wallKey=''
const reduceWallpaper=matchMedia('(prefers-reduced-motion:reduce)')
const mediaURL=(name,v)=>'http://naut.localhost/'+name+'?v='+v
function wallpaperControls(page){
 page.id='appearancePage'
 const box=document.createElement('div')
 box.className='group desktopCard'
 box.innerHTML='<div class="desktopPreview"><img alt="" hidden><div><b>Desktop</b><span></span></div></div>'+
 '<div class="row"><div><h3>Follow desktop</h3><p>Use the selected Wallpaper Engine project or your Windows background.</p></div><button class="outline" id="followDesktop">Use desktop</button></div>'+
 '<div class="row"><div><h3>Wallpaper source</h3><p id="desktopInfo">Checking local wallpapers…</p></div><div class="wallActions"><select id="desktopSource" aria-label="Wallpaper source"><option value="Auto">Current monitor</option><option>Windows</option></select><button class="icon" title="Refresh desktop" aria-label="Refresh desktop" id="rescanDesktop">'+icon('reload')+'</button></div></div>'
 const wallpapers=document.createElement('div')
 wallpapers.id='wallpapers'
 wallpapers.setAttribute('role','group')
 wallpapers.setAttribute('aria-labelledby','wallpaperHeading')
 wallpapers.innerHTML='<h2 id="wallpaperHeading">'+icon('landscape')+'Wallpapers</h2>'
 wallpapers.append(box,page.querySelector('[data-pref=wallpaper]').closest('.group'))
 page.append(wallpapers)
 $('#followDesktop').onclick=()=>change('wallpaper','Desktop')
 $('#desktopSource').onchange=e=>change('desktop_source',e.target.value)
 $('#rescanDesktop').onclick=()=>send('desktopScan')
 const row=document.createElement('div')
 row.className='row'
 row.innerHTML='<div><h3>Animated wallpaper</h3><p id="videoNote"></p></div><div class="wallActions"><button id="chooseVideo" class="outline">Choose video…</button><button id="removeVideo" class="outline" hidden>Remove</button></div>'
 page.querySelector('.pictureCard').after(row)
 $('#chooseVideo').onclick=()=>send('chooseVideo')
 $('#removeVideo').onclick=()=>send('removeVideo')
}
function desktopReady(d){
 desktopInfo=d
 if(settingsBuilt)showDesktopInfo(d)
 syncWallpaper(state)
 if(state)tintHeader(state)
}
function showDesktopInfo(d){
 const source=$('#desktopSource')
 source.replaceChildren(new Option('Current monitor','Auto'),...d.monitors.map(id=>new Option('Monitor '+(Number(id.slice(7))+1),id)),new Option('Windows background','Windows'))
 source.value=state.prefs.desktop_source
 if(source.selectedIndex<0)source.value='Auto'
 $('.desktopPreview b').textContent=d.title||'Desktop unavailable'
 $('.desktopPreview span').textContent=d.kind==='windows'?'Windows':d.kind?'Wallpaper Engine  ·  Monitor '+(Number(d.monitor.slice(7))+1):'Refresh after selecting a background'
 syncPreview()
 $('#desktopInfo').textContent=({grid:'Original character artwork with glow, sparks and pointer effects. Low-power mode slows the effects after 12 seconds.',scene:d.dimensions?.join(' \u00d7 ')+' source artwork. Wallpaper Engine effects stay on the desktop.',preview:'Scene preview with optional pan and zoom. Wallpaper Engine effects stay on the desktop.',video:'The selected video plays locally without sound.',windows:'Using your Windows desktop image.'})[d.kind]||'No supported image or video found. Choose a local file below.'
}
function setArtwork(img,url){
 if(url){
  if(img.getAttribute('src')!==url)img.src=url
 }else if(img.hasAttribute('src'))img.removeAttribute('src')
}
function syncPreview(){
 if(!settingsBuilt)return
 const preview=$('.desktopPreview img')
 const active=!$('#settings').hidden&&!$('#appearancePage').hidden&&!document.body.classList.contains('minimised')
 preview.hidden=!desktopInfo?.poster
 setArtwork(preview,active&&desktopInfo?.poster?mediaURL('desktop-preview',desktopInfo.version):'')
 setArtwork($('#previewImage'),active&&state?.picture?mediaURL('picture',state.picture):'')
}
function refreshDesktop(){
 syncPreview()
 clearTimeout(desktopTimer)
 if(!state)return
 const visible=!$('#home').hidden&&state.prefs.wallpaper==='Desktop'
 if(!document.hidden&&(visible||(!$('#settings').hidden&&!$('#appearancePage').hidden))&&!document.body.classList.contains('minimised')){
  send('desktopScan')
  if(visible)desktopTimer=setTimeout(refreshDesktop,30000)
 }
}
function wallpaperSettings(s){
 const p=s.prefs
 $('#followDesktop').textContent=p.wallpaper==='Desktop'?'Following':'Use desktop'
 $('#followDesktop').disabled=p.wallpaper==='Desktop'
 $('#chooseVideo').disabled=$('#removeVideo').disabled=!!s.processing
 $('#chooseVideo').textContent=s.video?'Change video…':'Choose video…'
 $('#removeVideo').hidden=!s.video
 $('#videoNote').textContent=s.video?'Saved locally. Choose Video above to use it.':'MP4 or WebM up to 256 MB. Plays muted on new tabs.'
 $('[data-pref=wallpaper] option[value=Video]').disabled=!s.video
 $('#pictureOptions').hidden=!['Video','Picture','Desktop'].includes(p.wallpaper)
}
function syncWallpaper(s,force=false){
 if(!s)return
 const home=$('#home'),p=s.prefs,desktop=p.wallpaper==='Desktop',img=$('#desktopImage'),video=$('#wallVideo')
 const visible=!home.hidden&&!document.body.classList.contains('minimised')&&!document.hidden
 const d=desktop?desktopInfo:null
 const src=d?.kind==='video'?mediaURL('desktop-video',d.version):p.wallpaper==='Video'&&s.video?mediaURL('video',s.video):''
 const grid=d?.kind==='grid'?d.grid:null
 const poster=d?.poster&&!grid?mediaURL('desktop',d.version):''
 const animated=p.motion&&p.wallpaper_motion&&!reduceWallpaper.matches
 const key=[visible,src,poster,grid&&d.version,p.wallpaper,p.wallpaper_saver,animated,p.picture_fit,desktop&&!d,s.picture].join('|')
 if(key===wallKey&&!force)return
 syncPreview()
 wallKey=key
 clearTimeout(wallTimer);wallTimer=0;clearTimeout(wallRelease)
 const photo=!!(src||poster||grid||p.wallpaper==='Picture'&&s.picture)
 home.classList.toggle('photo',photo)
 home.classList.toggle('checking-desktop',desktop&&!d)
 home.classList.toggle('wall-moving',visible&&animated&&photo&&!src&&!grid&&p.picture_fit==='Fill')
 home.classList.remove('wall-paused')
 img.hidden=!poster
 setArtwork(img,visible?poster:'')
 setArtwork($('#picture'),visible&&p.wallpaper==='Picture'&&s.picture?mediaURL('picture',s.picture):'')
 video.hidden=!src
 gridWallpaper.show(visible&&grid,animated,p.picture_fit,p.wallpaper_saver)
 const stop=()=>{video.pause();home.classList.add('wall-paused')}
 function release(){
  if(video.hasAttribute('src')){video.removeAttribute('src');video.load()}
 }
 if(!src||!visible){
  video.pause()
  if(!src||document.body.classList.contains('minimised')||p.wallpaper_saver)release()
  else wallRelease=setTimeout(release,4000)
 }else{
  video.muted=true
  video.preload=animated?'auto':'metadata'
  if(video.getAttribute('src')!==src)video.src=src
  if(animated)video.play().catch(()=>{})
  else video.pause()
 }
 if(visible&&animated&&photo&&!grid&&p.wallpaper_saver)wallTimer=setTimeout(stop,12000)
 manageLandscape()
}
// Match the top of the artwork once per source, never on animation frames.
const skyTop='#100f25'
const wallTints=new Map()
function homeColour(s){
 const p=s.prefs,desktop=p.wallpaper==='Desktop'
 if(p.wallpaper==='Solid')return ''
 const d=desktop?desktopInfo:null
 const dim=(desktop?p.desktop_dim:p.picture_dim)??0
 const hex=rgb=>'#'+Array.from(rgb,v=>Math.round(v).toString(16).padStart(2,'0')).join('')
 const shaded=rgb=>hex(Array.from(rgb,v=>v*(100-dim)/100))
 if(d?.kind==='grid'&&d.grid){
  const n=d.grid.background
  return shaded([n>>16&255,n>>8&255,n&255])
 }
 const movie=d?.kind==='video'?mediaURL('desktop-video',d.version):p.wallpaper==='Video'&&s.video?mediaURL('video',s.video):''
 const poster=d?.poster?mediaURL('desktop',d.version):p.wallpaper==='Picture'&&s.picture?mediaURL('picture',s.picture):''
 if(desktop&&!d)return ''
 const sample=(key,draw)=>{
  if(!wallTints.has(key)){
   const canvas=document.createElement('canvas')
   canvas.width=canvas.height=1
   const ctx=canvas.getContext('2d',{willReadFrequently:true})
   draw(ctx)
   if(wallTints.size>=8)wallTints.clear()
   wallTints.set(key,ctx.getImageData(0,0,1,1).data.slice(0,3))
  }
  return wallTints.get(key)
 }
 for(const url of [movie,poster]){
  if(!url)continue
  if(wallTints.has(url))return shaded(wallTints.get(url))
  const el=$(url===movie?'#wallVideo':desktop?'#desktopImage':'#picture')
  if(el.getAttribute('src')!==url||el.currentSrc!==url)continue
  const w=el.videoWidth||el.naturalWidth,h=el.videoHeight||el.naturalHeight
  if(!w||!h||el.readyState<2)continue
  try{
   return shaded(sample(url,c=>c.drawImage(el,0,0,w,Math.max(1,h*.02),0,0,1,1)))
  }catch{} // An unreadable frame must never interrupt a tab switch.
 }
 if(movie||poster)return ''
 const filter=filters[p.wallpaper]||'none'
 if(filter==='none')return skyTop
 return hex(sample(filter,c=>{c.filter=filter;c.fillStyle=skyTop;c.fillRect(0,0,1,1)}))
}
function initWallpapers(){
 for(const el of [$('#picture'),$('#desktopImage'),$('#wallVideo')]){
  el.addEventListener(el.id==='wallVideo'?'loadeddata':'load',()=>{if(state)tintHeader(state)})
 }
 const failure=()=>{
  if(settingsBuilt)$('#videoNote').textContent='Playback failed. Try a different MP4 or WebM encoding.'
  $('#wallVideo').hidden=true
  if($('#desktopImage').hidden){$('#home').classList.remove('photo');manageLandscape()}
 }
 $('#wallVideo').onerror=()=>{if($('#wallVideo').hasAttribute('src'))failure()}
 $('#picture').onerror=()=>{
  if(!$('#picture').hasAttribute('src'))return
  if(settingsBuilt)$('#imageNote').textContent='Could not display this picture. Choose another image.'
  $('#home').classList.remove('photo')
  $('#picture').hidden=true
  manageLandscape()
 }
 $('#desktopImage').onerror=()=>{
  if(!$('#desktopImage').hasAttribute('src'))return
  $('#desktopImage').hidden=true
  if($('#wallVideo').hidden){$('#home').classList.remove('photo');manageLandscape()}
 }
 reduceWallpaper.onchange=()=>syncWallpaper(state)
 document.addEventListener('visibilitychange',()=>{syncWallpaper(state);refreshDesktop()})
 window.addEventListener('focus',()=>{if(state?.prefs.wallpaper==='Desktop')refreshDesktop()})
}
