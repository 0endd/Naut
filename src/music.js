// Automatically load synced lyrics when open, falling back to site lyrics.
function musicPanel(){
 const one=s=>document.querySelector(s)
 const many=s=>Array.from(document.querySelectorAll(s))
 const text=n=>(n?.textContent||'').trim()
 const usable=n=>n&&!n.matches(':disabled,[disabled],[aria-disabled=true]')
 const side=el('section','side',root)
 const list=el('div','queue',side)
 list.tabIndex=0
 list.setAttribute('aria-label','Playlist')
 const words=el('div','words',side)
 words.tabIndex=0
 words.hidden=true
 const tools=el('div','tools',side)
 const switches={
  shuffle:'ytmusic-player-bar .shuffle,ytmusic-player-bar #shuffle,ytmusic-player-bar [aria-label*="shuffle" i],[data-testid="control-button-shuffle"],ytd-playlist-panel-renderer [aria-label*="shuffle" i]',
  repeat:'ytmusic-player-bar .repeat,ytmusic-player-bar #repeat,ytmusic-player-bar [aria-label*="repeat" i],[data-testid="control-button-repeat"],ytd-playlist-panel-renderer [aria-label*="loop" i]',
  like:'ytmusic-player-bar #button-shape-like button,ytmusic-player-bar #like-button-renderer #like-button,ytmusic-player-bar [aria-label^="Like " i],ytd-watch-metadata like-button-view-model button',
  dislike:'ytmusic-player-bar #button-shape-dislike button,ytmusic-player-bar #like-button-renderer #dislike-button,ytmusic-player-bar [aria-label^="Dislike" i],ytd-watch-metadata dislike-button-view-model button'
 }
 function serviceButton(parent,name,label){
  const b=button(parent,name,label,()=>{
   const target=one(switches[name])
   if(usable(target))target.click()
   later()
  })
  return b
 }
 const ratings=el('div','ratings',root)
 const actions=[serviceButton(tools,'shuffle','Shuffle')]
 tools.append(play)
 actions.push(serviceButton(tools,'repeat','Repeat'),serviceButton(ratings,'like','Like'),serviceButton(ratings,'dislike','Dislike'))
 const mic=button(tools,'mic','Lyrics',()=>showWords(words.hidden))
 mic.setAttribute('aria-pressed','false')
 const queueButton='[data-testid="control-button-queue"],[data-testid="queue-button"],button[aria-label="Queue" i]'
 const queueRoot='[data-testid="queue"],[data-testid="queue-panel"],[data-testid="queue-view"],[aria-label="Queue" i][role="region"],aside [aria-label="Queue" i],aside [data-testid="track-list"]'
 const ytRow='ytmusic-player-queue-item,ytmusic-playlist-panel-video-renderer,ytd-playlist-panel-video-renderer'
 const ytNext='ytd-compact-video-renderer,ytd-watch-next-secondary-results-renderer yt-lockup-view-model'
 const spotifyRow='[data-testid="tracklist-row"],[data-testid="queue-item"],[role="listitem"]'
 const spotifyTitle='[data-testid="internal-track-link"],a[href*="/track/"],[data-testid="track-title"]'
 let queueCheck=0,queueTitle='',covers=new Map(),coverId=0,queuePending=false,dirty=false
 let queueObserver,watchedQueue,queueTimer,resetQueue=true
 // Observe the site's list only. A whole-document observer would wake up on
 // every progress indicator and animated thumbnail.
 function watchQueue(node){
  if(watchedQueue===node)return
  queueObserver?.disconnect()
  watchedQueue=node
  if(!node)return
  queueObserver=new MutationObserver(()=>{
   queueCheck=0
   if(queueTimer||!words.hidden||body.classList.contains('compact')||cleaned||w.closed)return
   queueTimer=w.setTimeout(()=>{queueTimer=0;if(!cleaned&&!w.closed&&words.hidden&&!body.classList.contains('compact'))renderQueue()},200)
  })
  queueObserver.observe(node,{childList:true,subtree:true,characterData:true,
   attributes:true,attributeFilter:['selected','playing','aria-current','src','srcset']})
 }
 let rows=null,lastTitle='',lastWords='',pending,activeTrack,oldMode
 let openedQueue=false,openedLyrics=false
 function later(){
  w.clearTimeout(pending)
  queueCheck=0
  pending=w.setTimeout(refreshTrack,220)
 }
 function ytTab(position){
  const tabs=many('ytmusic-player-page #tabs [role=tab],ytmusic-player-page tp-yt-paper-tab,ytmusic-player-page yt-tab-shape')
  return tabs[position]
 }
 function openQueue(){
  const toggle=one(queueButton)
  if(toggle && !one(queueRoot) && toggle.getAttribute('aria-pressed')!=='true'){
   toggle.click();openedQueue=true
  }else if(one('ytmusic-player-bar')){
   if(!one('ytmusic-player-page')||one('ytmusic-app-layout[player-page-open]')===null)
    one('ytmusic-player-bar [aria-label="Open player page" i],ytmusic-player-bar #expand-player,ytmusic-player-bar #player-page-open-button,ytmusic-player-bar [aria-label="Open player" i],ytmusic-player-bar .thumbnail-image-wrapper,ytmusic-player-bar .expand-button')?.click()
   ytTab(0)?.click()
  }
  later()
 }
 function pick(row){
  if(!row?.isConnected){refreshTrack();return}
  if(row.matches(ytRow+',ytmusic-responsive-list-item-renderer,'+ytNext)){
   const target=row.querySelector('a#wc-endpoint, a#thumbnail, a[href*="/watch"], #play-button,ytmusic-play-button-renderer, .song-title')||row
   target.click()
  }else{
   const btn=row.querySelector('button[data-testid="play-button"],button[aria-label^="Play " i],button[aria-label="Play" i]')
   if(btn)btn.click()
   else row.dispatchEvent(new MouseEvent('dblclick',{view:window,bubbles:true,cancelable:true}))
  }
  later()
 }
 async function renderQueue(){
  // Avoid rebuilding the source queue on every timer tick during a long track.
  const now=performance.now(),title=copy.firstChild.textContent
  const fresh=rows&&!resetQueue&&now<queueCheck&&(!watchedQueue||watchedQueue.isConnected)
  if(fresh&&queueTitle===title)return
  if(queuePending){dirty=true;return}
  queueTitle=title
  if(fresh&&watchedQueue&&rows.length){
   // The list observer invalidates this shortcut whenever the site changes a row.
   return reconcileQueue(rows,musicData('track',{title}))
  }
  const container=one(queueRoot)
  const known=watchedQueue?.isConnected&&watchedQueue.matches('ytmusic-player-queue,ytmusic-playlist-panel-renderer,ytd-playlist-panel-renderer')
  let nodes=known?Array.from(watchedQueue.querySelectorAll(ytRow)):many(ytRow)
  if(known&&!nodes.length)nodes=many(ytRow)
  if(!nodes.length){
   nodes=Array.from((container||one('main [data-testid="playlist-tracklist"], main [data-testid="track-list"],main [role=grid]')||one('aside'))?.querySelectorAll(spotifyRow)||[])
   if(!nodes.length)nodes=many('ytmusic-playlist-shelf-renderer ytmusic-responsive-list-item-renderer')
   if(!nodes.length)nodes=many(ytNext)
  }
  watchQueue(nodes[0]?.closest('ytmusic-player-queue,ytmusic-playlist-panel-renderer,ytd-playlist-panel-renderer,ytmusic-playlist-shelf-renderer,[data-testid="queue"],[data-testid="queue-panel"],[data-testid="playlist-tracklist"],[data-testid="track-list"]')||container)
  queueCheck=now+(watchedQueue?.isConnected?20000:3500)
  const items=[]
  for(const node of nodes){
   const name=text(node.querySelector('.song-title,#video-title,yt-formatted-string.title,.title-column a,h3 a,.yt-lockup-metadata-view-model__title,'+spotifyTitle))
   if(!name)continue
   const img=node.querySelector('img')
   const src=img?.currentSrc||img?.src||''
   const active=node.matches('[selected],[playing],[aria-current=true]')
   items.push({node,name,src,active})
  }
  // Keep the origin's large artwork strings and click targets in the page.
  // Retain cover identifiers only for the current queue.
  const nextCovers=new Map()
  const snapshot=items.map(({name,src,active})=>{
   const id=nextCovers.get(src)??covers.get(src)??++coverId
   nextCovers.set(src,id)
   return [name,id,active]
  })
  covers=nextCovers
  return reconcileQueue(items,musicData('queue',{title,rows:snapshot,reset:resetQueue}))
 }
 async function reconcileQueue(items,reply){
  queuePending=true
  const changes=await reply
  queuePending=false
  if(cleaned||w.closed)return
  if(dirty){dirty=false;later()}
  if(!changes){queueCheck=0;resetQueue=true;return}
  resetQueue=false
  const scroll=list.scrollTop
  const prev=rows
  rows=items
  if(!items.length){
   if(prev&&!prev.length&&list.firstChild)return
   list.replaceChildren()
   const label=el('div','empty',list)
   if(one(queueButton)||one('ytmusic-player-bar')){
    const open=el('button','fetch',label,'Show queue')
    open.onclick=openQueue
   }else label.textContent='No playlist on this page'
   return
  }
  if(!prev?.length)list.replaceChildren()
  while(list.childElementCount>items.length)list.lastChild.remove()
  const fragment=d.createDocumentFragment()
  for(const [i,replace,active] of changes){
   const existing=list.children[i]
   if(!replace&&existing){
    if(active)existing.setAttribute('aria-current','true')
    else existing.removeAttribute('aria-current')
    continue
   }
   const {name,src}=items[i]
   const item=el('button','song',fragment)
   item.title=name;item.onclick=()=>pick(rows[i]?.node)
   if(active)item.setAttribute('aria-current','true')
   const icon=el('span','thumb',item)
   glyph(icon,'music')
   if(/^(https:|blob:|data:image\/(png|webp|jpeg);)/i.test(src)){
    const image=el('img','',icon)
    image.alt='';image.referrerPolicy='no-referrer';image.loading='lazy';image.decoding='async'
    image.onerror=()=>image.remove();image.src=src
   }
   el('span','songName',item,name)
   if(existing)existing.replaceWith(item)
  }
  if(fragment.childElementCount)list.append(fragment)
  if(list.scrollTop!==scroll)list.scrollTop=scroll
 }
 // Automatically fetch synced lyrics while lyrics are open; only keep the current song.
 let request=null,requestKey='',timed=[],active=-1,manualUntil=0
 let plain='',siteText='',trackKey='',generation=0
 function cancelRequest(){
  generation++
  request?.abort()
  request=null
 }
 function resetSong(){
  cancelRequest()
  timed=[]
  active=-1
  plain='';requestKey=''
  manualUntil=0
  words.scrollTop=0
  words.replaceChildren()
 }
 function cleanTrack(rawTitle,rawArtist){
  let title=(rawTitle||'').trim()
  let artist=(rawArtist||'').replace(/\s*-\s*Topic$/i,'').trim()
  title=title.replace(/\s*[(\[](?:official\s*(?:music\s*)?(?:video|audio|lyrics?\s*video|visualizer)|lyrics?|lyric\s*video|audio|hd|4k|hq|visualizer|music\s*video)[)\]]/gi,'').trim()
  if(!artist&&/\s[-–—]\s/.test(title)){
   const parts=title.split(/\s[-–—]\s/)
   if(parts.length>=2){artist=parts[0].trim();title=parts.slice(1).join(' - ').trim()}
  }
  return {title,artist}
 }

 function showTime(now=media.currentTime){
  if(!timed.length||words.hidden||d.body.classList.contains('compact'))return
  let lo=0,hi=timed.length
  while(lo<hi){
   const mid=(lo+hi)>>1
   if(timed[mid].at<=now)lo=mid+1
   else hi=mid
  }
  const index=lo-1
  if(index===active)return
  words.children[active]?.removeAttribute('aria-current')
  active=index
  const line=words.children[index]
  if(!line){words.scrollTop=0;return}
  line.setAttribute('aria-current','true')
  if(performance.now()<manualUntil)return
  const smooth=body.classList.contains('animated')&&!w.matchMedia('(prefers-reduced-motion:reduce)').matches
  words.scrollTo({top:line.offsetTop-(words.clientHeight-line.offsetHeight)/2,behavior:smooth?'smooth':'instant'})
 }
 words.onwheel=()=>{manualUntil=performance.now()+3500}
 function drawWords(){
  if(words.hidden||cleaned||w.closed)return
  words.classList.toggle('timed',!!timed.length)
  if(timed.length){
   if(words.childElementCount!==timed.length){
    words.replaceChildren()
    const content=d.createDocumentFragment()
    for(const {at,line} of timed){
     const item=el('button','lyric',content,line)
     item.onclick=()=>{
      manualUntil=0
      seekTo(at)
      active=-1
      for(const n of words.querySelectorAll('[aria-current]'))n.removeAttribute('aria-current')
      showTime(at)
     }
    }
    words.append(content)
   }
   showTime()
  }else{
   const value=siteText||plain||(request||performance.now()<waitingUntil?'Loading lyrics…':'No lyrics available')
   if(words.textContent!==value)words.textContent=value
  }
 }
 async function lookup(){
  if(requestKey===trackKey||!trackKey||words.hidden||cleaned)return
  if(one('.html5-video-player.ad-showing'))return
  const meta=metadata()
  const {title:name,artist}=cleanTrack(meta.title,meta.artist)
  if(!name)return
  requestKey=trackKey
  const currentGeneration=++generation
  const controller=new AbortController()
  request=controller
  const timeout=w.setTimeout(()=>controller.abort(),9500)
  const opts={
   signal:controller.signal,credentials:'omit',referrerPolicy:'no-referrer',redirect:'error',
   headers:{'Lrclib-Client':'Naut v0.1.0 (naut://settings)'}
  }
  const duration=media.duration
  const fields=item=>({
   duration:Number(item?.duration)||null,
   syncedLyrics:String(item?.syncedLyrics||''),
   plainLyrics:String(item?.plainLyrics||'')
  })
  const choose=(primary,results)=>musicData('lyrics',{duration,primary,results})
  try{
   let primary=null,result=null
   if(artist){
    const query=new URLSearchParams({artist_name:artist.slice(0,180),track_name:name.slice(0,220)})
    const res=await fetch('https://lrclib.net/api/get?'+query,opts)
    if(res.ok){
     primary=fields(await res.json())
     if(primary.syncedLyrics)result=await choose(primary,[])
    }
   }
   if(generation!==currentGeneration||cleaned)return
   if(!result?.timed?.length){
    const search=new URLSearchParams({q:(artist?artist+' '+name:name).slice(0,220)})
    const res=await fetch('https://lrclib.net/api/search?'+search,opts)
    const list=res.ok?await res.json():[]
    result=await choose(primary,Array.isArray(list)?list.map(fields):[])
   }
   if(generation!==currentGeneration||cleaned)return
   if(result){
    plain=result.plain
    timed=result.timed
   }
  }catch{
  }finally{
   if(!w.closed)w.clearTimeout(timeout)
   if(generation===currentGeneration){
    request=null
    drawWords()
   }
  }
 }

 const lyricsButton='[data-testid="lyrics-button"],[data-testid="control-button-lyrics"],button[aria-label="Lyrics" i],button[aria-label="Show lyrics" i],button[aria-label="Hide lyrics" i],ytmusic-player-page [aria-label="Lyrics" i]'
 const expandButton='ytmusic-player-bar #expand-player,ytmusic-player-bar #player-page-open-button,ytmusic-player-bar [aria-label="Open player" i],ytmusic-player-bar .thumbnail-image-wrapper,ytmusic-player-bar .expand-button,ytmusic-player-bar [aria-label="Open player page" i],ytmusic-player-bar [aria-label="Expand player" i]'
 const collapseButton='ytmusic-player-bar #collapse-player,ytmusic-player-bar .collapse-button,ytmusic-player-bar [aria-label="Close player page" i],ytmusic-player-bar [aria-label="Collapse player" i]'
 const selected='[aria-pressed=true],[aria-selected=true],[selected],.iron-selected'
 let openedPage=false,previousTab,waitingUntil=0,retryTimer,previousText=''
 function restorePanel(){
  if(!w.closed)w.clearTimeout(retryTimer)
  if(openedLyrics){
   const b=one(lyricsButton)
   if(previousTab?.isConnected)previousTab.click()
   else if(ytTab(0))ytTab(0).click()
   else if(b&&(b.matches(selected)||b.matches('[aria-label="Hide lyrics" i]')||readLyrics()))b.click()
  }
  if(openedPage)one(collapseButton)?.click()
  openedPage=false;openedLyrics=false;previousTab=null
  if(activeTrack){activeTrack.mode=oldMode;activeTrack=null}
 }
 function showWords(show){
  list.hidden=show;words.hidden=!show
  mic.setAttribute('aria-pressed',String(show))
  mic.title=show?'Show playlist':'Lyrics'
  mic.setAttribute('aria-label',mic.title)
  if(show){
   waitingUntil=performance.now()+6000
   updateWords()
  }else{
   if(request){cancelRequest();requestKey=''}
   restorePanel()
  }
  later()
 }
 function readLyrics(){
  // Prefer leaf lines so nested provider markup never duplicates each line.
  const selectors=[
   '[data-testid="lyrics-line-text"]',
   '[data-testid="lyrics-line"],[data-testid="fullscreen-lyric"],[data-testid="lyrics-container"] p',
   'ytmusic-lyrics-renderer .lyrics-line,ytmusic-lyrics-renderer .line,ytmusic-lyrics-renderer .segment-text',
   'ytmusic-player-page ytmusic-description-shelf-renderer .description,ytmusic-player-page ytmusic-description-shelf-renderer #description',
   'ytmusic-lyrics-renderer,[data-testid="lyrics-container"],[data-testid="lyrics-content"],[data-testid="lyrics-page"]'
  ]
  for(const selector of selectors){
   const lines=many(selector).map(n=>(n.innerText||text(n)).trim()).filter(Boolean)
   if(lines.length){
    if(selector.includes('description-shelf'))return lines.reduce((a,b)=>a.length>=b.length?a:b)
    return lines.join('\n')
   }
  }
  return ''
 }
 function requestPanel(){
  const tabs=many('ytmusic-player-page [role=tab],ytmusic-player-page tp-yt-paper-tab,ytmusic-player-page yt-tab-shape')
  const lyrics=tabs.find(t=>/^lyrics$/i.test(text(t)))||one(lyricsButton)||ytTab(1)
  const expand=one(expandButton)
  if(!openedPage&&usable(expand)&&(!lyrics||!lyrics.getClientRects().length)&&!one('ytmusic-app-layout[player-page-open]')){
   openedPage=true
   expand.click()
   return
  }
  if(!openedLyrics&&usable(lyrics)&&!lyrics.matches(selected)){
   previousTab=tabs.find(t=>t.matches(selected))
   openedLyrics=true
   lyrics.click()
  }
 }
 function updateWords(){
  if(words.hidden||w.closed||cleaned||d.body.classList.contains('compact'))return
  w.clearTimeout(retryTimer)
  const title=JSON.stringify([copy.firstChild.textContent,copy.lastChild.textContent])
  if(trackKey!==title){
   resetSong()
   trackKey=title
   siteText=''
   if(lastTitle)previousText=lastWords
   words.scrollTop=0
   lastTitle=title
   waitingUntil=performance.now()+6000
  }
  lookup()
  if(timed.length){showTime();return}
  let lyric=readLyrics()
  if(lyric===previousText)lyric=''
  if(!lyric&&performance.now()<waitingUntil){
   requestPanel()
   retryTimer=w.setTimeout(updateWords,180)
  }
  if(!lyric){
   const transcript=many('ytd-transcript-segment-renderer .segment-text').map(text).filter(Boolean)
   if(transcript.length)lyric='Captions\n\n'+transcript.join('\n')
   const tracks=Array.from(media.textTracks||[])
   const track=tracks.find(t=>t.kind==='lyrics')||tracks.find(t=>['captions','subtitles'].includes(t.kind))
   if(!lyric&&track){
    if(activeTrack!==track){
     if(activeTrack)activeTrack.mode=oldMode
     activeTrack=track;oldMode=track.mode
     if(oldMode==='disabled')track.mode='hidden'
    }
    const cues=Array.from(track.cues||[]).map(c=>c.text).filter(Boolean)
    if(cues.length)lyric='Captions\n\n'+cues.join('\n')
   }
   const live=text(one('.ytp-caption-window-container .ytp-caption-segment'))
   if(!lyric&&live)lyric='Captions\n\n'+live
  }
  siteText=lyric
  lastWords=lyric
  drawWords()
 }
 const controlWatch=new MutationObserver(scheduleTrack)
 return {
  showTime,
  needsCheck(){
   return !body.classList.contains('compact')&&(!watchedQueue?.isConnected||!words.hidden)
  },
  update(){
   controlWatch.disconnect()
   if(d.body.classList.contains('compact'))return
   for(const b of actions){
    const source=one(switches[b.className])
    if(source)controlWatch.observe(source,{attributes:true,attributeFilter:[
     'disabled','aria-disabled','hidden','aria-pressed','aria-checked','active']})
    const disabled=!usable(source),hidden=!source&&b.parentElement===ratings
    const pressed=String(source?.matches('[aria-pressed=true],[aria-checked=true],[active]')||false)
    if(b.disabled!==disabled)b.disabled=disabled
    if(b.hidden!==hidden)b.hidden=hidden
    if(b.getAttribute('aria-pressed')!==pressed)b.setAttribute('aria-pressed',pressed)
   }
   if(words.hidden)return renderQueue()
   else updateWords()
  },
  dispose(){
   controlWatch.disconnect()
   queueObserver?.disconnect()
   if(!w.closed)w.clearTimeout(queueTimer)
   rows=null
   list.replaceChildren()
   cancelRequest()
   if(!w.closed)w.clearTimeout(pending)
   restorePanel()
   if(openedQueue&&one(queueRoot))one(queueButton)?.click()
  }
 }
}
