// The controls webview is isolated from web content and has no network access.
const themes={
 Dusk:['#14131e','#36324c','#c2acff'],Ocean:['#0b1c2d','#21435e','#73ccff'],
 Forest:['#0d211e','#28564b','#8ce4ba'],Rose:['#281623','#59314b','#ffa2cc'],
 Graphite:['#141517','#3c3d40','#ced1dc'],Daylight:['#dfe1ee','#fff','#8263de']
}
const filters={Alpine:'none',Aurora:'hue-rotate(-89deg) saturate(1.25)',Sunset:'hue-rotate(68deg) saturate(1.55)',Midnight:'hue-rotate(-34deg) brightness(.63)',Solid:'none'}
const navDividers={shield:'Privacy & data',speed:'Performance & media',puzzle:'Add-ons'}
const groups=[
 ['General','globe',[
  ['Search & default browser',[['engine','Search engine','Used in both search fields.',['DuckDuckGo','Brave','Google','Bing','Startpage','Wikipedia']]]],
  ['Startup & sessions',[['startup_restore','Continue where you left off','Automatically reopen your last regular tabs when Naut starts.'],['recover_tabs','Session recovery','Offer to restore regular web tabs after a restart or crash. Addresses are encrypted on this PC. Turning this off clears saved sessions.']]],
  ['Tabs',[['new_foreground','Switch to links opened in new tabs'],['close_last','Close window with last tab','Turn off to stay on a fresh new tab.']]],
  ['Updates',[['auto_update','Check for GitHub updates automatically','Quietly checks 0endd/Naut Releases on startup (paused while Tor or Incognito is active).']]],
  ['Advanced',[['devtools','Developer Tools','Press F12 on a web page to inspect HTML and CSS, debug JavaScript, and monitor network requests, performance and memory.'],['reset','Restore defaults','Keeps bookmarks and the current capture setting.']]]
 ]],
 ['Appearance','palette',[
  ['Browser & toolbar',[['dark_sites','Automatic dark mode for websites','Request a dark theme and adapt light pages. Some sites manage their own colours.'],['match_site','Match website colour','Blend the toolbar into the top of each site. New tabs and Settings keep your own theme.'],['motion','Animations','Use smooth transitions and twinkling stars. Windows reduced motion takes priority.']]],
  ['New tab & zoom',[['bar','Bookmarks toolbar','Shown when you have bookmarks or folders. Ctrl + Shift + B toggles it.'],['shortcuts','Show site shortcuts'],['clock','Show clock and date'],['zoom','Default page zoom','Applies to all tabs.',[75,80,90,100,110,125,150,175,200]]]],
  ['',[['wallpaper','New tab background','',[...Object.keys(filters),'Desktop','Picture','Video']]]],
  ['',[['wallpaper_motion','Wallpaper motion','Play videos and gently move still images in Fill mode. Requires Animations in Appearance.'],['wallpaper_saver','Low-resource mode','Pause after 12 seconds and release video memory when leaving the new tab.']]]
 ]],
 ['Quick settings','menu',[]],
 ['Downloads','download',[
  ['Download safety',[['protect_downloads','Block risky downloads','Blocks common executable and script formats. Uses Naut for protected downloads and keeps archive extraction manual.']]],
  ['Download manager (IDM)',[['idm_min_mb','IDM minimum file size','Send downloads larger than this size to IDM when installed.',[[0,'All downloads'],[100,'100 MB'],[250,'250 MB'],[500,'500 MB'],[1024,'1 GB'],[1536,'1.5 GB'],[2048,'2 GB'],[2560,'2.5 GB'],[3072,'3 GB']]]]],
  ['Auto-extraction',[['winrar_extract','Auto-extract downloads (WinRAR / 7-Zip)','Silently extract .rar, .zip and .7z downloads (non-IDM) into a dedicated subfolder in the background.'],['winrar_delete','Delete archive after extracting','Remove the original .rar, .zip or .7z file once extraction finishes.']]],
  ['List & folder',[['auto_clear_downloads_days','Auto-clear downloads list','Automatically remove finished items from the Downloads dropdown after this period. Files on disk are kept.',[[0,'Off'],[1,'Every day'],[2,'Every 2 days'],[7,'Every 7 days'],[30,'Every 30 days']]]]]
 ]],
 ['Privacy','shield',[
  ['Tor network',[['tor','Tor network','Route web traffic through the Tor network with Arti, the Rust Tor implementation. Blocks canvas, WebGL, font, battery and sensor fingerprinting, and sends DNS lookups through Tor. Reload open pages after switching.'],['tor_kill_switch','Kill switch','Block all web traffic unless Tor is on and connected. While Tor is off, turning this on stops regular browsing until Tor connects or you turn it off.']]],
  ['Ad & tracker blocking',[['ublock','uBlock Origin','Full Chromium extension · 1.77.4. Applies to all tabs in this window. Reload open pages after switching.'],['strict','Strict tracking prevention','Turn off to use WebView2 Balanced protection. This is separate from uBlock Origin.']]],
  ['Connections & links',[['https','HTTPS-only navigation','Block unencrypted top-level addresses, including local HTTP sites.'],['strip_tracking','Strip tracking parameters from links','Remove tracking tags like utm_, fbclid, gclid, and share IDs from links automatically.'],['cloudflare_dns','Cloudflare 1.1.1.1 Secure DNS','Encrypt DNS lookups with Cloudflare DNS-over-HTTPS in new windows. This setting covers DNS lookups.'],['signals','Send privacy signals','Request Global Privacy Control and Do Not Track. Sites decide whether to honor them.']]],
  ['Site permissions',[['camera_prompt','Camera','Ask before a site uses your webcam. Turn off to block new requests.'],['microphone_prompt','Microphone','Ask before a site uses your microphone. Reset saved decisions above and reload the site to ask again.'],['ask','Other permission prompts','Allow prompts for location, notifications and other permissions. Camera and microphone have separate controls.']]],
  ['Profile & sign-in',[['remember_sites','Keep me signed in','Use a saved profile for future windows. It keeps cookies, site storage, cache and browsing history on this PC. Websites can still expire sign-ins. Turning this off opens future windows in temporary mode and leaves the saved profile intact.'],['info','This window','']]]
 ]],
 ['History','history',[
  ['Automatic cleanup',[['auto_clear_history_days','Auto-clear history','Automatically remove browsing history older than this period.',[[0,'Off'],[1,'Every day'],[2,'Every 2 days'],[7,'Every 7 days'],[30,'Every 30 days']]]]]
 ]],
 ['Import','import',[]],
 ['Performance','speed',[
  ['Background tabs',[['saver','Memory saver','Let silent tabs sleep and keep the start page still.'] ]],
  ['Video & music',[['save_previews','Pause offscreen previews','Pause small, muted looping clips and YouTube previews outside the viewport. Applies to new tabs.'],['video_low_memory','Lower video memory','Limit streaming buffers and reduce playback cache use. Restart Naut for buffer changes. The site controls video quality.'],['steady_playback','Steadier playback','Reduce swings in RAM use when saving video or music memory. Keeps more RAM in use during playback.'],['popout_quality','Pop-out resolution limit','Limit the pop-out video copy when Memory saver is on.',[[0,'Fit window'],[480,'480p'],[720,'720p'],[1080,'1080p']]],['music_memory','Music memory saver','When YouTube Music or Spotify plays audio, let Windows reclaim memory from sleeping tabs while the audio keeps playing.']]],
  ['Inactive pages',[['unload_idle','Unload untouched tabs','Release untouched background pages after about 8–11 seconds. They reload when selected and restore scroll position. Edited pages and media stay open.']]],
  ['Start page',[['prepare_input','Prepare while typing','Get a blank tab ready as you type. No website is contacted until you submit the address.'],['warm','Prepare new tabs','Prepare a blank renderer for faster navigation. With Memory saver and Prepare while typing on, Naut waits for input and releases unused renderers after 8 seconds.'],['info','Local start page','The landscape, icons and sounds are generated on this PC. Shortcut sites are contacted only when opened.']]]
 ]],
 ['Streaming','screen',[
  ['Capture protection',[['stream','Streamproof mode','Hide this window from Windows screen capture. The toolbar monitor icon is green when on and red when off. Ctrl + Shift + S toggles it.'],['stream_start','Start in Streamproof mode','Automatically turn capture protection on each time Naut launches.'],['info','Discord and OBS','For the most reliable setup, share only your game or another app. If you share a whole display, check the viewer feed first using a harmless page. Some capture methods, pop-up dialogs and menus may still be visible.']]],
  ['Window border',[['stream_border','Streamproof border','Show a simple outline around the window.'],['stream_border_mode','Show border when','Choose whether the outline appears while protected or as a warning when protection is off.',[['Protected','Streamproof is on'],['Unprotected','Streamproof is off (warning)']]],['stream_border_width','Border thickness','',[1,2,3]]]],
 ]],
 ['Playback','player',[
  ['Video',[['resume_video','Remember video playback position','Save where you left off in videos and automatically resume when you reopen the page or restart Naut.'],['auto_pip','Auto pop-out video','Keep a playing video floating inside the browser when you switch tabs, and return it when you switch back.'],['minimise_pip','Picture-in-picture when minimised','Keep playing video on top of other apps. Restore Naut to return it to the tab.']]],
  ['Background',[['background','Keep Naut in the system tray','Music keeps playing while idle pages sleep. Incognito tabs close. Click the tray icon to reopen or press Ctrl + Shift + Q to quit Naut.']]],
 ]],
 ['Sounds','sound',[
  ['Window audio',[['mute','Mute this window','Silence pages and interface sounds. Ctrl + Shift + M toggles it.'],['mute_start','Start muted','Applies when a new window opens.']]],
  ['Interface sounds',[['sounds','Interface sounds','Gentle notes for tabs, bookmarks and switches. Capture exclusion does not block audio.'],['tone','Sound style','',['Chime','Bubble','Arcade','Custom']],['volume','Sound volume'],['preview','Preview sound','Uses the current volume and mute setting.']]]
 ]],
 ['Extensions','puzzle',[]],
 ['Shortcuts','keyboard',[
  ['Mouse controls',[['keys','Tab volume','Scroll over a tab'],['keys','Scroll the tab strip','Shift + wheel']]]
 ]]
]
const settingsOrder=['globe','palette','menu','keyboard','shield','history','download','import','speed','player','sound','screen','puzzle']
groups.sort((a,b)=>settingsOrder.indexOf(a[1])-settingsOrder.indexOf(b[1]))
let audioContext,audioSleep,customAudio
function note(kind,force=false){
 if(!state||state.muted||(!force&&!state.prefs.sounds)||!state.prefs.volume)return
 if(state.prefs.tone==='Custom'&&state.sound){
  const src='http://naut.localhost/interface-sound?v='+state.sound
  if(!customAudio||customAudio.src!==src)customAudio=new Audio(src)
  customAudio.volume=state.prefs.volume/100
  customAudio.currentTime=0
  customAudio.play().catch(()=>{})
  return
 }
 try{
 const ctx=audioContext??=new AudioContext()
 if(ctx.state==='suspended')ctx.resume().catch(()=>{})
 const {tone,volume}=state.prefs
 let notes={new:[523,784],close:[587,392],bookmark:[660,830,988],on:[660,880],off:[659,494],tap:[587]}[kind]||[523]
 notes.forEach((f,i)=>{
  const o=ctx.createOscillator(),g=ctx.createGain(),t=ctx.currentTime+i*.063
  o.type=tone==='Arcade'?'triangle':'sine'
  o.frequency.setValueAtTime(tone==='Bubble'?f*.5:f,t)
  o.frequency.exponentialRampToValueAtTime(tone==='Bubble'?f*1.32:f*.99,t+.064)
  g.gain.setValueAtTime(.00001,t);g.gain.exponentialRampToValueAtTime(volume*.0015,t+.009)
  g.gain.exponentialRampToValueAtTime(.00001,t+.19)
  o.connect(g).connect(ctx.destination);o.start(t);o.stop(t+.21)
 })
 clearTimeout(audioSleep)
 audioSleep=setTimeout(()=>{if(audioContext?.state==='running')audioContext.suspend().catch(()=>{})},1500)
 }catch{}
}
function change(key,value){
 let prefs={...state.prefs,[key]:value}
 send('settings',JSON.stringify(prefs))
}
function openSection(symbol){
 if(symbol==='toolbar'){showGroup(groups.findIndex(g=>g[1]==='palette'));customizeToolbar(true);return}
 showGroup(groups.findIndex(g=>g[1]===symbol))
 const target={palette:'[data-pref=wallpaper]',globe:'[data-pref=recover_tabs]'}[symbol]
 if(target)$(target)?.closest('.row')?.scrollIntoView({block:'center'})
}
function showGroup(i){
 if($('#settings').classList.contains('editing'))customizeToolbar(false)
 finishRecording()
 $('#settingQuery').value=''
 $('#settingResults').hidden=true
 hideAccount()
 all('#pages section').forEach((page,j)=>page.hidden=j!==i)
 all('nav button').forEach((b,j)=>b.classList.toggle('current',i===j))
 $('#pages').scrollTop=0
 syncToolbarEditor()
 if(groups[i]?.[1]==='import')detectProfiles()
 if(groups[i]?.[1]==='history')loadHistory()
 if(groups[i]?.[1]==='palette')refreshDesktop()
 else syncPreview()
 if(groups[i]?.[1]==='shield')loadDashboard()
}
function setupSettingsSearch(){
 const input=$('#settingQuery'),results=$('#settingResults')
 const pages=all('#pages section')
 const entries=[]
 for(const [index,page] of pages.entries()){
  const category=groups[index][0]
  function add(title,target,detail=''){
   if(!target)return
   const normalize=s=>s.toLowerCase().replaceAll('colour','color')
   const name=normalize(title)
   const aliases=[['memory','ram performance'],['incognito','private'],['stream','capture obs discord clipping'],['background','wallpaper'],['extension','addon plugin'],['search engine','duckduckgo google bing brave'],['ublock','adblock ads'],['volume','audio sound'],['toolbar','custom buttons json'],['tor network','onion arti anonymous circuit'],['kill switch','lockdown block leak']]
   const keywords=aliases.filter(([key])=>name.includes(key)).map(a=>a[1]).join(' ')
   entries.push({index,category,title,target,name,keywords,search:normalize([category,title,keywords,detail].join(' '))})
  }
  add(category,page)
  for(const row of page.querySelectorAll('.group > .row')){
   if(row.closest('.group[hidden]')||row.hidden)continue
   const title=row.querySelector('h3')?.textContent
   if(title)add(title,row,row.textContent)
  }
  if(groups[index][1]==='palette'){
   add('Themes',page.querySelector('.choices'),Object.keys(themes).join(' '))
   add('Wallpapers',page.querySelector('.desktopCard'),'background desktop wallpaper engine image picture mp4 video webm')
   add('Custom background image',page.querySelector('.pictureCard'),'wallpaper wallpaper image photo dim fit fill')
   add('Custom colours',page.querySelector('#useColours'),'color theme')
  }
 }
 const category=()=>Math.max(0,Array.from(all('nav button')).findIndex(b=>b.classList.contains('current')))
 input.oninput=()=>{
  hideAccount()
  const query=input.value.trim().toLowerCase().replaceAll('colour','color')
  if(!query){showGroup(category());return}
  const terms=query.split(/\s+/)
  const matches=entries.filter(e=>terms.every(t=>e.search.includes(t)))
  const rank=e=>e.name===query?0:e.name.startsWith(query)?1:e.name.includes(query)?2:terms.every(t=>(e.name+' '+e.keywords).includes(t))?3:4
  matches.sort((a,b)=>rank(a)-rank(b))
  pages.forEach(page=>page.hidden=true)
  syncPreview()
  results.hidden=false
  syncToolbarEditor()
  results.innerHTML='<h1>'+matches.length+(matches.length===1?' result':' results')+'</h1>'
  const box=document.createElement('div')
  box.className='group'
  for(const {index,title,target,category} of matches){
   const b=document.createElement('button')
   b.textContent=title
   const sub=document.createElement('small')
   sub.textContent=category===title?'Open section':category
   b.append(sub)
   b.onclick=()=>{
    showGroup(index)
    if(target===pages[index]){$('nav button.current').focus();return}
    target.scrollIntoView({block:'center'})
    target.classList.add('searchHit')
    setTimeout(()=>target.classList.remove('searchHit'),1200)
    const control=target.matches('button')?target:target.querySelector('button:enabled,input:enabled,select:enabled')
    control?.focus({preventScroll:true})
   }
   box.append(b)
  }
  if(!matches.length)box.innerHTML='<div class="emptyMenu">No settings found. Try a different word.</div>'
  results.append(box)
  $('#pages').scrollTop=0
 }
 results.onkeydown=e=>{
  const b=e.target.closest('button')
  if(!b)return
  if(e.key==='Escape'){showGroup(category());input.focus()}
  else if(e.key==='ArrowUp')(b.previousElementSibling||input).focus()
  else if(e.key==='ArrowDown')(b.nextElementSibling||b).focus()
  else return
  e.preventDefault();e.stopPropagation()
 }
 input.onkeydown=e=>{
  if(e.key==='Escape'){showGroup(category());e.stopPropagation();e.preventDefault()}
  if(e.key==='Enter'&&!results.hidden){results.querySelector('button')?.click();e.preventDefault()}
  if(e.key==='ArrowDown'&&!results.hidden){results.querySelector('button')?.focus();e.preventDefault()}
 }
}
function showMaster(value){
 const reset=$('#masterReset')
 $('#masterSlider').value=value
 reset.textContent=value+'%'
 reset.classList.toggle('boosted',value>100)
}
function masterVolumeRow(page){
 const heading=document.createElement('h2')
 heading.className='sectionHeading'
 heading.textContent='Volume'
 const group=document.createElement('div')
 group.className='group'
 const row=document.createElement('div')
 row.className='row'
 row.innerHTML='<div><h3>Master volume</h3><p>Adjust all tabs. Click the percentage to reset.</p></div><div class="wallActions"><input id="masterSlider" type="range" min="0" max="200" value="100" aria-label="Master volume"><button class="outline" id="masterReset" title="Reset to 100%">100%</button></div>'
 group.append(row)
 page.querySelector('h1').after(heading,group)
 const slider=row.querySelector('input')
 function adjust(v,save){
  showMaster(v)
  send('masterVolume',JSON.stringify([v,save]))
 }
 slider.oninput=()=>adjust(+slider.value,false)
 slider.onchange=()=>adjust(+slider.value,true)
 row.querySelector('button').onclick=()=>adjust(100,true)
}
function customToneRow(page){
 const row=document.createElement('div');row.className='row'
 row.innerHTML='<div><h3>Custom interface sound</h3><p>Choose a PCM WAV clip up to five seconds. Naut uses it for interface sounds.</p></div><div class="wallActions"><button class="outline" id="chooseSound">Choose WAV</button><button class="outline" id="removeSound" hidden>Remove</button></div>'
 page.querySelector('[data-pref=tone]').closest('.group').append(row)
 $('#chooseSound').onclick=()=>send('chooseSound')
 $('#removeSound').onclick=()=>send('removeSound')
}
function downloadsSettingsPage(page){
 const idmRow=document.createElement('div')
 idmRow.className='row'
 idmRow.id='idmGroup'
 idmRow.innerHTML='<div><h3>IDM Integration Module</h3><p id="idmInfo"></p></div><button id="idmToggle" type="button" role="switch" aria-label="IDM Integration Module" class="switch"></button>'
 page.querySelector('[data-pref=idm_min_mb]').closest('.group').prepend(idmRow)
 $('#idmToggle').onclick=()=>change('idm',!state.prefs.idm)
 const folderRow=document.createElement('div')
 folderRow.className='row'
 folderRow.innerHTML='<div><h3>Downloads folder</h3><p>Open the folder where Naut saves downloaded files.</p></div><button type="button" class="outline" data-op="downloadsFolder">Open folder</button>'
 page.querySelector('[data-pref=auto_clear_downloads_days]').closest('.group').append(folderRow)
}
function buildSettings(){
 for(const [i,[title,symbol,sections]] of groups.entries()){
  if(navDividers[symbol]){
   const label=document.createElement('div')
   label.className='navGroup'
   label.textContent=navDividers[symbol]
   $('nav').append(label)
  }
  let nav=document.createElement('button')
  nav.innerHTML=icon(symbol)+title;nav.onclick=()=>{showGroup(i);note('tap')}
  $('nav').append(nav)
  let page=document.createElement('section')
  page.innerHTML='<h1>'+title+'</h1>'
  if(symbol==='palette'){
   const h=document.createElement('h2')
   h.className='sectionHeading';h.textContent='Theme'
   page.append(h)
   let box=document.createElement('div');box.className='choices'
   for(const [name,[bg,demo,tint]] of Object.entries(themes)){
    let b=document.createElement('button');b.dataset.theme=name;b.className='choice'
    b.innerHTML='<div class="sample" style="background:'+bg+';--demo:'+demo+';--tint:'+tint+'"></div>'+name
    b.onclick=()=>{change('theme',name);note('tap')};box.append(b)
   }
   page.append(box)
   buildCustom(page)
  }
  for(const [sectionTitle,entries] of sections){
   if(sectionTitle){
    const h=document.createElement('h2')
    h.className='sectionHeading'
    h.textContent=sectionTitle
    page.append(h)
   }
   let group=document.createElement('div');group.className='group'
   for(const [key,label,description,options] of entries){
    let row=document.createElement('div');row.className='row'
    row.innerHTML='<div><h3>'+label+'</h3>'+(description&&key!=='keys'?'<p>'+description+'</p>':'')+'</div>'
    if(label==='This window')row.firstChild.insertAdjacentHTML('beforeend','<p id="sessionNote"></p>')
    if(key==='keys'){let k=document.createElement('kbd');k.textContent=description;row.append(k)}
    else if(key!=='info'){
     let control=document.createElement(options?'select':key==='volume'?'input':'button')
     control.ariaLabel=label;control.dataset.pref=key
     if(options){
      for(let opt of options){
       const [val,text]=Array.isArray(opt)?opt:[opt,opt+(key==='zoom'?'%':key==='stream_border_width'?' px':'')]
       control.add(new Option(text,val))
      }
      control.onchange=()=>{change(key,['zoom','stream_border_width','popout_quality','idm_min_mb','auto_clear_downloads_days','auto_clear_history_days'].includes(key)?+control.value:control.value);note('tap')}
     }else if(key==='volume'){
      control.type='range';control.min=0;control.max=100;control.onchange=()=>change(key,+control.value)
      control.oninput=()=>control.title=control.value+'%'
     }else if(key==='reset'||key==='preview'){
      control.className='outline';control.textContent=key==='reset'?'Reset':'Play'
      control.onclick=()=>key==='reset'?send('reset'):note('bookmark',true)
     }else{
      control.className='switch';control.setAttribute('role','switch')
      control.onclick=()=>{
       let to=!control.classList.contains('checked')
       if(key==='mute'||key==='stream')send(key)
       else change(key,to)
       if(key!=='mute'&&(key!=='sounds'||to))note(to?'on':'off',key==='sounds')
      }
     }
     row.append(control)
    }
    group.append(row)
   }
   page.append(group)
   if(entries[0][0]==='wallpaper')group.firstChild.after(pictureControls())
   if(entries[0][0]==='stream_border')group.append(streamBorderColours())
  }

  $('#pages').append(page)
  if(symbol==='sound'){masterVolumeRow(page);customToneRow(page)}
  if(symbol==='palette'){wallpaperControls(page);buildToolbarEditor(page)}
  if(symbol==='download')downloadsSettingsPage(page)
  if(symbol==='shield')dashboardControls(page)
  if(symbol==='globe'){
   const defRow=document.createElement('div')
   defRow.className='row'
   defRow.innerHTML='<div><h3>Default browser</h3><p>Choose Naut for HTTP and HTTPS links in Windows.</p></div><button type="button" class="outline" data-op="defaultBrowser">Open default apps</button>'
   page.querySelector('[data-pref=engine]').closest('.group').append(defRow)
   const updRow=document.createElement('div')
   updRow.className='row'
   updRow.innerHTML='<div><h3 id="updateHeading">Naut</h3><p id="updateNote">Checks GitHub Releases for new builds.</p></div><div class="linkTools"><button type="button" class="outline" id="checkUpdate">Check for updates</button><button type="button" class="outline" id="viewRelease" hidden>Release notes</button><button type="button" class="outline primary" id="installUpdate" hidden>Update &amp; restart</button></div>'
   page.querySelector('[data-pref=auto_update]').closest('.group').append(updRow)
   $('#checkUpdate').onclick=()=>send('checkUpdate')
   $('#installUpdate').onclick=()=>send('installUpdate')
   $('#viewRelease').onclick=()=>{if(state?.update?.url)send('open',state.update.url)}
   sessionControls(page)

  }
  if(symbol==='menu')quickMenuEditor(page)
  if(symbol==='import')importPage(page)
  if(symbol==='history')historyPage(page)
  if(symbol==='puzzle')extensionsPage(page)
  if(symbol==='keyboard')buildShortcutEditor(page)
 }
 showGroup(0)
 setupSettingsSearch()
}
function extensionsPage(page){
 page.insertAdjacentHTML('beforeend',
  '<h2 class="sectionHeading">Chrome Web Store</h2>'+
  '<div class="group"><div class="row"><div><h3>Chrome Web Store</h3><p>Choose Add to Naut in the address bar to install and enable immediately. Extensions may read or change your browsing data. Only install extensions you trust. Some Chrome features are unavailable in WebView2. Updates are manual.</p><form class="row" id="storeSearch"><input aria-label="Search Chrome Web Store" placeholder="Find extensions" maxlength="160"><button class="outline primary" type="submit">Search store</button></form><p>Vencord Web is enabled by default. Discord prohibits client modifications. Disable or remove it below before opening Discord if you prefer.</p></div></div></div>'+
  '<h2 class="sectionHeading">Manual installation</h2>'+
  '<div class="group"><div class="row"><div><h3>Install Chromium extension</h3><p>Load unpacked extension folders or .crx / .zip packages (for example SponsorBlock, Dark Reader, 7TV, or Return YouTube Dislike). Extensions run natively in WebView2 across tabs.</p><p role="status" id="extStatus"></p></div><div class="linkTools"><button class="outline primary" id="extArchive">Add .crx / .zip</button><button class="outline" id="extFolder">Add folder</button></div></div></div>'+
  '<h2 class="sectionHeading">Installed extensions</h2>'+
  '<div class="group" id="extList"></div>'+
  '<p>uBlock Origin is built into Naut and can be toggled under Settings → Privacy. IDM integration is configured under Settings → Downloads. After adding or toggling an extension, reload open tabs for content scripts to apply.</p>')
 $('#storeSearch').onsubmit=e=>{
  e.preventDefault()
  const q=e.target.elements[0].value.trim()
  send('open','https://chromewebstore.google.com/'+(q?'search/'+encodeURIComponent(q):'category/extensions'))
 }
 $('#extArchive').onclick=()=>send('extInstall','file')
 setupToolbarEditor(page)
 $('#extFolder').onclick=()=>send('extInstall','folder')
}
function extStatus(msg){
 const el=$('#extStatus')
 if(el)el.textContent=msg||''
}
function refreshExtensions(s){
 const box=$('#extList')
 if(!box)return
 const items=s.extensions||[]
 box.replaceChildren()
 if(!items.length){
  box.innerHTML='<div class="row"><div><h3>No custom extensions installed</h3><p>Choose an unpacked extension folder or a .crx / .zip package above to install one.</p></div></div>'
  return
 }
 for(const ext of items){
  const row=document.createElement('div')
  row.className='row'
  const info=document.createElement('div')
  info.innerHTML='<h3></h3><p></p>'
  info.firstChild.textContent=ext.name+' · '+ext.version
  info.lastChild.textContent=ext.description||'Installed Chromium extension.'
  if(ext.access){
   const details=document.createElement('details')
   details.innerHTML='<summary>Requested access</summary><p></p>'
   details.lastChild.textContent=ext.access
   info.append(details)
  }
  const tools=document.createElement('div')
  tools.className='linkTools'
  if(ext.action||ext.options){
   const add=document.createElement('button')
   add.className='outline';add.textContent='Add button'
   add.onclick=()=>{
    const input=$('#toolEditor textarea'),out=$('#toolEditor output')
    try{
     const cfg=JSON.parse(input.value.trim()||'{}')
     const buttons=cfg.buttons??=[]
     const click='extension:'+ext.id
     if(buttons.some(b=>b.click===click))throw Error('Button already added')
     const right=[{label:'Manage extensions',action:'extensions'}]
     if(ext.options)right.unshift({label:'Options',action:'options:'+ext.id})
     buttons.push({label:ext.name.slice(0,48),icon:'puzzle',click,right})
     const raw=JSON.stringify(cfg,null,2)
     parseTools(raw)
     input.value=raw
     out.textContent='Review and apply to save'
    }catch(e){out.textContent=e.message}
    input.scrollIntoView({block:'center'});input.focus({preventScroll:true})
   }
   tools.append(add)
  }
  if(ext.options&&ext.enabled&&ext.runtime_id){
   const opt=document.createElement('button')
   opt.className='outline';opt.textContent='Options'
   opt.onclick=()=>send('extOptions',ext.id)
   tools.append(opt)
  }
  const rem=document.createElement('button')
  rem.className='outline';rem.textContent='Remove'
  rem.onclick=()=>{send('extRemove',ext.id);note('close')}
  const sw=document.createElement('button')
  sw.className='switch'
  sw.classList.toggle('checked',!!ext.enabled)
  sw.setAttribute('role','switch');sw.setAttribute('aria-checked',String(!!ext.enabled))
  sw.ariaLabel='Toggle '+ext.name
  sw.onclick=()=>{send('extToggle',JSON.stringify([ext.id,!ext.enabled]));note(ext.enabled?'off':'on')}
  tools.append(rem,sw)
  row.append(info,tools)
  box.append(row)
 }
}
function streamBorderColours(){
 const row=document.createElement('div')
 row.className='streamColourRow'
 row.innerHTML='<div><h3>Border colour</h3><p>Pick a preset or choose any custom colour.</p></div><div class="swatches"></div>'
 const box=row.querySelector('.swatches')
 for(const [label,hex] of [['Red','#ff3b5c'],['Green','#38e59b'],['Purple','#b18cff'],['Blue','#4cc3ff'],['Amber','#ffb84d'],['White','#f4f2ff']]){
  const b=document.createElement('button')
  b.className='swatch';b.type='button';b.style.background=hex;b.dataset.swatch=hex
  b.title=label;b.setAttribute('aria-label',label+' border')
  b.onclick=()=>{change('stream_border_colour',hex);note('tap')}
  box.append(b)
 }
 const wrap=document.createElement('label')
 wrap.innerHTML='Custom<input type="color" aria-label="Border colour" data-pref="stream_border_colour"><output id="streamHex"></output>'
 const picker=wrap.querySelector('input')
 picker.oninput=()=>{
  document.body.style.setProperty('--stream-ring',picker.value)
  $('#streamHex').textContent=picker.value.toUpperCase()
 }
 picker.onchange=()=>change('stream_border_colour',picker.value)
 box.append(wrap)
 return row
}
function appearance(s){
 const p=s.prefs,b=document.body
 renderCustomTools(p.toolbar_config||'')
 for(const picker of all('.enginePicker')){
  picker.title='Search engine: '+p.engine+' (click to switch)'
  if(engineIcons[p.engine]){
   const badge=picker.querySelector('.pickerLogo')||document.createElement('span')
   badge.className='pickerLogo'
   let img=badge.querySelector('img')
   if(!img){img=document.createElement('img');img.alt='';img.width=img.height=14;badge.append(img)}
   const src=engineLogoSrc(p.engine)
   if(img.src!==src)img.src=src
   if(!badge.isConnected){
    const searchSpan=picker.querySelector('span:first-child')
    if(searchSpan&&picker.closest('#search'))searchSpan.replaceWith(badge)
    else picker.prepend(badge)
   }
  }
 }
 applyToolbar(p)
 applyQuickEditor(p)
 updateShortcutEditor(p)
 const showRing=p.stream_border&&((p.stream_border_mode==='Protected'&&s.stream)||(p.stream_border_mode==='Unprotected'&&!s.stream))
 b.classList.toggle('streamRing',!!showRing)
 b.style.setProperty('--stream-ring',p.stream_border_colour)
 b.style.setProperty('--stream-ring-w',p.stream_border_width+'px')
 if($('#streamHex'))$('#streamHex').textContent=p.stream_border_colour.toUpperCase()
 for(const sw of all('.swatch'))sw.classList.toggle('chosen',sw.dataset.swatch.toLowerCase()===p.stream_border_colour.toLowerCase())
 for(const key of ['stream_border_mode','stream_border_width','stream_border_colour']){
  const el=document.querySelector('[data-pref='+key+']')
  if(el)el.disabled=!p.stream_border
 }
 for(const sw of all('.swatch'))sw.disabled=!p.stream_border
 $('#idmToggle').disabled=!s.idmAvailable||s.incognito||p.protect_downloads
 $('#idmToggle').classList.toggle('checked',!!s.idmEnabled)
 $('#idmToggle').setAttribute('aria-checked',String(!!s.idmEnabled))
 const idmMb=p.idm_min_mb??500
 const idmLimitText=idmMb===0?'all web downloads':('downloads over '+idmSize(idmMb))
 $('#idmInfo').textContent=s.incognito?'IDM is off in Incognito.':p.protect_downloads?'Download protection keeps transfers in Naut. Your IDM threshold is saved.':s.idmAvailable?'Automatically sends '+idmLimitText+' to IDM.'+(idmMb>0?' Smaller files use Naut.':'')+' Right-click any link to send it to IDM manually.':'Internet Download Manager not detected. Naut will use its built-in downloader automatically.'
 $('#sessionNote').textContent=s.incognito?'Incognito uses a separate temporary profile. Downloads stay on this PC.':(s.savedProfile?'Using your saved profile.':'Temporary site data is removed on normal exit. Bookmarks, settings and downloads stay on this PC.')+(p.remember_sites!==!!s.savedProfile?' Open a new window to use the changed setting.':'')
 b.dataset.theme=p.theme
 applyCustom(s)
 wallpaperSettings(s)
 $('#removeSound').hidden=!s.sound
 $('#chooseSound').textContent=s.sound?'Change WAV':'Choose WAV'
 if(s.muted||p.tone!=='Custom'||s.sound!==state?.sound)customAudio?.pause()
 b.classList.toggle('motion',p.motion)
 b.classList.toggle('memory-saver',p.saver)
 b.classList.toggle('compact',p.compact)
 b.classList.toggle('max',s.maximized)
 $('#home').classList.toggle('solid',p.wallpaper==='Solid')
 $('canvas').style.filter=filters[p.wallpaper]||'none'
 $('#quick').hidden=!p.shortcuts;$('#clock').hidden=!p.clock
 $('#query').placeholder=$('#url').placeholder='Search '+p.engine+' or enter an address'
 $('#maximize').innerHTML=icon(s.maximized?'restore':'max')
 $('#maximize').title=s.maximized?'Restore':'Maximize'
 all('.choice').forEach(el=>el.classList.toggle('chosen',p.theme===el.dataset.theme))
 for(const c of all('[data-pref]')){
  const k=c.dataset.pref
  const v=k==='mute'?s.muted:k==='stream'?s.stream:k==='ublock'?s.ubo:p[k]
  if(c.classList.contains('switch')){
   c.classList.toggle('checked',v);c.setAttribute('aria-checked',String(v))
  }else if(v!==undefined&&c.value!==String(v))c.value=v
  if(k==='save_previews'||k==='unload_idle'||k==='music_memory'||k==='video_low_memory'||k==='popout_quality')c.disabled=!p.saver
  if(k==='steady_playback')c.disabled=!p.saver||(!p.video_low_memory&&!p.music_memory)
  if(k==='tone')c.querySelector('option[value=Custom]').disabled=!s.sound
  if(k==='remember_sites'||k==='recover_tabs'||k==='startup_restore'||k==='background'||k==='auto_clear_downloads_days'||k==='auto_clear_history_days'||k==='auto_update')c.disabled=!!s.incognito
  if(k==='idm_min_mb')c.disabled=!!s.incognito
  if(k==='winrar_extract')c.disabled=!s.winrarAvailable||!!s.incognito||p.protect_downloads
  if(k==='winrar_delete')c.disabled=!s.winrarAvailable||!!s.incognito||!p.winrar_extract||p.protect_downloads
  if(k==='wallpaper_motion')c.disabled=!p.motion
  if(k==='preview')c.disabled=s.muted||!p.volume
 }
 const wrNote=$('[data-pref=winrar_extract]')?.closest('.row')?.querySelector('p')
 if(wrNote)wrNote.textContent=s.incognito?'Auto-extraction is off in Incognito.':s.winrarAvailable?'Using '+(s.extractorName||'WinRAR')+'. Silently extracts .rar, .zip and .7z downloads (non-IDM) into a dedicated subfolder in the background.':'Neither WinRAR nor 7-Zip was detected on this PC. Install one to enable background extraction.'
 if(!state||state.extensions!==s.extensions)refreshExtensions(s)
 if(s.update)syncUpdateUI(s)
 if(state?.prefs.compact!==p.compact)landscape()
}
function syncUpdateUI(s){
 const u=s.update||{}
 const head=$('#updateHeading'),noteEl=$('#updateNote'),checkBtn=$('#checkUpdate'),instBtn=$('#installUpdate'),relBtn=$('#viewRelease')
 if(head)head.textContent='Naut v'+(u.current||'0.2.3')
 if(noteEl){
  if(u.phase==='checking')noteEl.textContent='Checking GitHub Releases…'
  else if(u.phase==='downloading')noteEl.textContent='Downloading Naut v'+u.version+'… '+(u.progress||0)+'%'
  else if(u.phase==='available')noteEl.textContent=(u.title||('Naut v'+u.version))+' is ready to install.'
  else if(u.phase==='upToDate')noteEl.textContent=u.message||'You are on the latest release.'
  else if(u.phase==='error')noteEl.textContent=u.message||'Could not check for updates.'
  else noteEl.textContent='Automatic updates pull verified builds from github.com/0endd/Naut.'
 }
 if(checkBtn)checkBtn.disabled=!!s.incognito||u.phase==='checking'||u.phase==='downloading'
 if(instBtn){
  instBtn.hidden=u.phase!=='available'&&u.phase!=='downloading'
  instBtn.disabled=u.phase==='downloading'
  instBtn.textContent=u.phase==='downloading'?'Updating… '+(u.progress||0)+'%':'Update & restart'
 }
 if(relBtn)relBtn.hidden=!u.url
 const banner=$('#updateBanner')
 if(banner){
  const show=!s.incognito&&!u.dismissed&&(u.phase==='available'||u.phase==='downloading')
  banner.hidden=!show
  if(show){
   $('#updateBannerText').textContent=u.phase==='downloading'
    ?'Downloading Naut v'+u.version+'… '+(u.progress||0)+'%'
    :'Naut v'+u.version+' is available on GitHub.'
   $('#updateBannerGo').disabled=u.phase==='downloading'
   $('#updateBannerGo').textContent=u.phase==='downloading'?(u.progress||0)+'%':'Update & restart'
  }
 }
}
let clockTimer
function syncClock(){
 const visible=!$('#clock').hidden&&!$('#home').hidden&&!document.hidden&&!document.body.classList.contains('minimised')
 if(!visible){clearTimeout(clockTimer);clockTimer=undefined;return}
 if(clockTimer!==undefined)return
 const tick=()=>{
  clockFace()
  clockTimer=setTimeout(tick,60000-Date.now()%60000)
 }
 tick()
}
function clockFace(){
 const d=new Date()
 $('#clock').innerHTML=d.toLocaleTimeString([],{hour:'2-digit',minute:'2-digit'})+'<small>'+d.toLocaleDateString([],{weekday:'long',day:'numeric',month:'long'})+'</small>'
}
const quickToggles=[
  ['tor','tor','Tor network','Privacy network'],
  ['tor_kill_switch','lock','Kill switch'],
  ['ublock','shield','uBlock Origin','Browsing'],
  ['saver','speed','Memory saver'],
  ['dark_sites','globe','Dark mode for sites','Appearance'],
  ['match_site','palette','Match website colour'],
  ['wallpaper_saver','landscape','Low-power wallpaper'],
  ['auto_pip','player','Pop out on tab switch','Media'],
  ['minimise_pip','screen','Pop out on minimise'],
  ['background','sound','Keep playing on close'],
  ['sounds','sound','Interface sounds']
 ]
const quickSections=[['puzzle','puzzle','Extensions'],['palette','landscape','Wallpapers'],['shield','shield','Privacy'],['globe','history','Sessions']]
function initQuickSettings(){
 const anchor=$('#toolbar [data-op="privacy"]')
 function toggle(e){
  e.preventDefault()
  const open=menuAnchor===anchor
  closeMenu()
  closeQuickMenu()
  if(!open&&state)showPopup(anchor,{quickSettings:true},0,true)
 }
 anchor.oncontextmenu=toggle
 anchor.onkeydown=e=>{if(e.key==='ArrowDown')toggle(e)}
 anchor.onclick=e=>{e.stopPropagation();toggle(e)}
}
function fillQuickSettings(menu){
 const hidden=new Set(state.prefs.quick_hidden||[])
 menu.id='quickSettings'
 menu.setAttribute('aria-label','Quick settings')
 const label=document.createElement('div')
 label.className='quickHeading'
 label.textContent='Quick settings'
 function action(symbol,caption,section){
  const b=document.createElement('button')
  b.setAttribute('role','menuitem');b.setAttribute('aria-label',caption);b.title=caption
  b.innerHTML=icon(symbol)
  b.onclick=()=>{closeMenu();send('settingsSection',section)}
  return b
 }
 label.append(action('pencil','Edit quick settings','menu'))
 menu.append(label)
 const zoom=document.createElement('div')
 zoom.className='quickZoom'
 zoom.setAttribute('role','group')
 zoom.setAttribute('aria-label','Page zoom')
 zoom.dataset.quickDisplay='pageZoom'
 zoom.textContent='Page zoom'
 function zoomButton(op,name,content){
  const b=document.createElement('button')
  b.title=name
  b.setAttribute('aria-label',name)
  b.setAttribute('role','menuitem')
  b.innerHTML=content
  b.onclick=()=>send(op)
  zoom.append(b)
  return b
 }
 const less=zoomButton('zoomout','Zoom out',icon('min'))
 const reset=zoomButton('zoomreset','Reset page zoom','')
 const more=zoomButton('zoomin','Zoom in',icon('plus'))
 if(state.pageZoom!=null&&!hidden.has('pageZoom'))menu.append(zoom)
 const toggles=[]
 const torStatus=document.createElement('div')
 torStatus.className='torStatus'
 torStatus.setAttribute('role','status')
 let section=''
 for(const [key,symbol,caption,heading] of quickToggles){
  if(heading)section=heading
  if(hidden.has(key))continue
  if(section){
   const title=document.createElement('div')
   title.className='quickSection';title.textContent=section
   menu.append(title)
   section=""
  }
  const control=$('#pages [data-pref="'+key+'"]')
  const b=document.createElement('button')
  b.dataset.toggle=key
  b.dataset.quickDisplay=key
  b.setAttribute('role','menuitemcheckbox')
  b.innerHTML=icon(symbol)
  b.append(caption)
  b.title=control?.getAttribute('aria-label')||caption
  const track=document.createElement('i')
  track.setAttribute('aria-hidden','true')
  b.append(track)
  if(key==='ublock')b.title='Applies to all tabs. Reload open pages after switching.'
  if(key==='tor')b.title='Route web traffic through Tor with Arti and block fingerprinting. Reload open pages after switching.'
  if(key==='tor_kill_switch')b.title='Block all web traffic unless Tor is on and connected.'
  b.onclick=()=>{
   const on=b.getAttribute('aria-checked')!=='true'
   send('quickToggle',key)
   if(key!=='sounds'||on)note(on?'on':'off',key==='sounds')
  }
  menu.append(b)
  toggles.push(b)
 }
 const torAnchor=()=>menu.querySelector('[data-toggle=tor_kill_switch]')||menu.querySelector('[data-toggle=tor]')
 if(torAnchor()&&(!hidden.has('tor')||!hidden.has('tor_kill_switch')))torAnchor().after(torStatus)
 const historyItem=document.createElement('button')
 historyItem.className='historyItem'
 historyItem.dataset.quickDisplay='history'
 historyItem.setAttribute('role','menuitem')
 historyItem.innerHTML=icon('history')+'History<kbd>Ctrl + H</kbd>'
 historyItem.onclick=()=>{closeMenu();send('history')}
 if(!hidden.has('history'))menu.append(historyItem)
 const links=document.createElement('div')
 links.className='quickLinks'
 for(const [group,symbol,title] of quickSections){
  if(hidden.has(group))continue
  const item=document.createElement('button')
  item.setAttribute('role','menuitem')
  item.innerHTML=icon(symbol)+title
  item.dataset.quickDisplay=group
  item.onclick=()=>{closeMenu();send('settingsSection',group)}
  links.append(item)
 }
 if(links.childElementCount)menu.append(links)
 if(state.prefs.quick_order?.length){
  const items=new Map([...menu.querySelectorAll('[data-quick-display]')].map(item=>[item.dataset.quickDisplay,item]))
  for(const title of menu.querySelectorAll('.quickSection'))title.remove()
  links.remove()
  for(const key of completeOrder(state.prefs.quick_order,[...items.keys()]))menu.append(items.get(key))
 }
 if(torStatus.isConnected&&torAnchor())torAnchor().after(torStatus)
 const allSettings=document.createElement('button')
 allSettings.className='allSettings'
 allSettings.setAttribute('role','menuitem')
 allSettings.innerHTML=icon('gear')+'All settings<kbd>Ctrl + ,</kbd>'
 allSettings.onclick=()=>{closeMenu();send('privacy')}
 const customize=action('palette','Customize toolbar','toolbar')
 customize.append('Customize toolbar')
 customize.className='customizeAction'
 menu.append(customize,allSettings)
 menu.refresh=s=>{
  const tor=s.tor||{}
  for(const b of toggles){
   const key=b.dataset.toggle
   if(key==='background')b.disabled=!!s.incognito
   if(key==='tor'||key==='tor_kill_switch')b.disabled=!tor.available
   b.setAttribute('aria-checked',String(key==='ublock'?s.ubo:key==='tor'?!!s.prefs.tor:key==='tor_kill_switch'?!!s.prefs.tor_kill_switch:s.prefs[key]))
  }
  if(torStatus.isConnected){
   const phase=tor.phase||'off'
   torStatus.className='torStatus'+(phase==='connecting'?' connecting':phase==='connected'?' connected':tor.blocking?' blocking':'')
   let text
   if(!tor.available)text='Tor is not available in this window.'
   else if(phase==='connecting')text=(tor.message||'Connecting to Tor…')+(tor.fraction?' '+tor.fraction+'%':'')
   else if(phase==='connected')text=tor.message||'Connected. Web traffic is routed through Tor.'
   else if(phase==='failed')text=tor.message||'Tor could not connect. Web traffic is blocked.'
   else if(tor.blocking)text=tor.message||'Kill switch is on. Web traffic is blocked.'
   else text='Tor is off. Web traffic uses a direct connection.'
   torStatus.textContent=text
  }
  if(s.pageZoom!=null){
   reset.textContent=s.pageZoom+'%'
   reset.setAttribute('aria-label','Page zoom '+s.pageZoom+'%, reset to default')
   less.disabled=s.pageZoom<=50
   more.disabled=s.pageZoom>=300
  }
 }
 menu.refresh(state)
}
function initShell(){
 initQuickSettings()
 buildSettings();buildQuick()
 document.addEventListener('visibilitychange',syncClock)
 for(let i=0;i<32;i++){
  let star=document.createElement(i<30?'i':'b')
  star.style.left=(Math.random()*96)+'%';star.style.top=(Math.random()*46)+'%'
  star.style.animationDelay=-(i<30?Math.random()*5:i===30?6:12)+'s'
  $('.sky').append(star)
 }
 for(const d of ['n','s','e','w','nw','ne','sw','se']){
  let el=document.createElement('div');el.className='edge';el.dataset.edge=d
  el.onmousedown=e=>{if(!e.button){e.preventDefault();send('resize',d)}};document.body.append(el)
 }
 let down=null
 $('#titleRow').onmousedown=$('#strip').onmousedown=e=>{
  if(e.button||e.target.closest('button,.tab'))return
  if(e.detail===2){send('max');return}
  down=[e.screenX,e.screenY]
 }
 document.addEventListener('mousemove',e=>{
  if(!down||!(e.buttons&1))return
  if(Math.hypot(e.screenX-down[0],e.screenY-down[1])>3){down=null;send('drag')}
 })
 document.addEventListener('mouseup',()=>down=null)
}
