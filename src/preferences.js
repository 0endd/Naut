// The controls webview is isolated from web content and has no network access.
const themes={
 Dusk:['#14131e','#36324c','#c2acff'],Ocean:['#0b1c2d','#21435e','#73ccff'],
 Forest:['#0d211e','#28564b','#8ce4ba'],Rose:['#281623','#59314b','#ffa2cc'],
 Graphite:['#141517','#3c3d40','#ced1dc'],Daylight:['#dfe1ee','#fff','#8263de']
}
const filters={Alpine:'none',Aurora:'hue-rotate(-89deg) saturate(1.25)',Sunset:'hue-rotate(68deg) saturate(1.55)',Midnight:'hue-rotate(-34deg) brightness(.63)',Solid:'none'}
// Rust emits the navigation and option markup once at build time.
const groups=Array.from(all('nav button[data-section]'),b=>[b.textContent,b.dataset.section])
let audioContext,audioSleep,customAudio,interfaceGain
const masterFactor=p=>(p.master_volume??100)/100
function note(kind,force=false){
 if(!state||state.muted||(!force&&!state.prefs.sounds)||!state.prefs.volume||!masterFactor(state.prefs))return
 if(state.prefs.tone==='Custom'&&state.sound){
  const level=state.prefs.volume*masterFactor(state.prefs)
  const boost=Math.max(100,Math.round(level))
  const src='http://naut.localhost/interface-sound?v='+state.sound+'&gain='+boost
  if(!customAudio||customAudio.src!==src){
   customAudio?.pause()
   customAudio=new Audio(src)
   customAudio.boost=boost
  }
  customAudio.volume=Math.min(1,level/boost)
  customAudio.currentTime=0
  customAudio.play().catch(()=>{})
  return
 }
 try{
 const ctx=audioContext??=new AudioContext()
 if(ctx.state==='suspended')ctx.resume().catch(()=>{})
 if(!interfaceGain){
  interfaceGain=ctx.createGain()
  interfaceGain.connect(ctx.destination)
 }
 interfaceGain.gain.value=masterFactor(state.prefs)
 const {tone,volume}=state.prefs
 let notes={new:[523,784],close:[587,392],bookmark:[660,830,988],on:[660,880],off:[659,494],tap:[587]}[kind]||[523]
 notes.forEach((f,i)=>{
  const o=ctx.createOscillator(),g=ctx.createGain(),t=ctx.currentTime+i*.063
  o.type=tone==='Arcade'?'triangle':'sine'
  o.frequency.setValueAtTime(tone==='Bubble'?f*.5:f,t)
  o.frequency.exponentialRampToValueAtTime(tone==='Bubble'?f*1.32:f*.99,t+.064)
  g.gain.setValueAtTime(.00001,t);g.gain.exponentialRampToValueAtTime(volume*.0015,t+.009)
  g.gain.exponentialRampToValueAtTime(.00001,t+.19)
  o.connect(g).connect(interfaceGain);o.start(t);o.stop(t+.21)
 })
 clearTimeout(audioSleep)
 audioSleep=setTimeout(()=>{if(audioContext?.state==='running')audioContext.suspend().catch(()=>{})},1500)
 }catch{}
}
function change(key,value){
 send('settings',JSON.stringify({[key]:value}))
}
function openSection(symbol){
 if(symbol==='toolbar'){showGroup(groups.findIndex(g=>g[1]==='palette'));customizeToolbar(true);return}
 showGroup(groups.findIndex(g=>g[1]===symbol))
 const target={palette:'#wallpapers',globe:'[data-pref=recover_tabs]'}[symbol]
 if(target)$(target)?.scrollIntoView({block:symbol==='palette'?'start':'center'})
}
function showGroup(i){
 if(!groups[i])return
 if($('#settings').classList.contains('editing'))customizeToolbar(false)
 finishRecording()
 $('#settingQuery').value=''
 $('#settingResults').hidden=true
 hideAccount()
 all('#pages > section').forEach((page,j)=>page.hidden=j!==i)
 all('nav button[data-section]').forEach((b,j)=>{
  b.classList.toggle('current',i===j)
  if(i===j){b.setAttribute('aria-current','page');b.scrollIntoView({block:'nearest'})}
  else b.removeAttribute('aria-current')
 })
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
 const pages=all('#pages > section')
 const entries=[],labels=[]
 for(const [index,page] of pages.entries()){
  const category=groups[index][0]
  function add(title,target,detail=''){
   if(!target)return
   labels.push([category,title,detail])
   entries.push({index,category,title,target})
  }
  add(category,page)
  for(const summary of page.querySelectorAll('.prefMore > summary'))add(summary.textContent,summary)
  for(const row of page.querySelectorAll('.group > .row')){
   if(row.closest('.group[hidden]')||row.hidden)continue
   const title=row.querySelector('h3')?.textContent
   if(title){
    const heading=row.closest('.group').previousElementSibling
    const section=heading?.matches('.sectionHeading,summary')?heading.textContent:''
    const detail=Array.from(row.querySelectorAll('p,kbd,option,button'),e=>e.textContent).join(' ')
    add(title,row,section+' '+detail)
   }
  }
  if(groups[index][1]==='menu')add('Edit Quick settings',page.querySelector('#quickActive'),'customize menu reorder hide items')
  if(groups[index][1]==='shield'){
   for(const summary of page.querySelectorAll('.dashboard details>summary'))add(summary.textContent,summary)
  }
  if(groups[index][1]==='import')add('Browser profiles',page.querySelector('#scanProfiles'),'import bookmarks tabs history from another browser')
  if(groups[index][1]==='palette'){
   add('Edit site shortcuts',page.querySelector('#quickAdd'),'new tab links tiles favourites')
   add('Toolbar buttons',page.querySelector('#directTools summary'),'drag rearrange toolbar icons')
   add('Themes',page.querySelector('.choices'),Object.keys(themes).join(' '))
   add('Wallpapers',page.querySelector('.desktopCard'),'background desktop wallpaper engine image picture mp4 video webm')
   add('Custom background image',page.querySelector('.pictureCard'),'wallpaper wallpaper image photo dim fit fill')
   add('Custom colours',page.querySelector('#useColours'),'color theme')
  }
 }
 // Collect static labels before preferences are populated. No input values.
 send('settingIndex',JSON.stringify(labels))
 labels.length=0
 let serial=0,pending=false,afterSearch=''
 const category=()=>Math.max(0,Array.from(all('nav button[data-section]')).findIndex(b=>b.classList.contains('current')))
 input.oninput=()=>{
  hideAccount()
  const query=input.value.trim()
  serial++
  pending=!!query
  afterSearch=''
  if(!query){showGroup(category());return}
  send('findSetting',JSON.stringify([serial,query]))
 }
 window.settingMatches=(id,matches)=>{
  if(id!==serial||!pending)return
  pending=false
  if(!input.value.trim())return
  pages.forEach(page=>page.hidden=true)
  syncPreview()
  results.hidden=false
  syncToolbarEditor()
  results.innerHTML='<h1></h1>'
  const box=document.createElement('div')
  box.className='group'
  let shown=0
  for(const row of matches){
   const {index,title,target,category}=entries[row]
   if(!target.isConnected||target.closest('[hidden]:not(section):not(#settings)'))continue
   shown++
   const b=document.createElement('button')
   b.textContent=title
   const sub=document.createElement('small')
   sub.textContent=category===title?'Open section':category
   b.append(sub)
   b.onclick=()=>{
    showGroup(index)
    if(target===pages[index]){$('nav button.current').focus();return}
    for(let node=target;node&&node!==pages[index];node=node.parentElement){
     if(node.matches('details'))node.open=true
    }
    target.scrollIntoView({block:'center'})
    target.classList.add('searchHit')
    setTimeout(()=>target.classList.remove('searchHit'),1200)
    const control=target.matches('button:enabled,summary')?target:target.querySelector('button:enabled,input:enabled,select:enabled,textarea:enabled')
    control?.focus({preventScroll:true})
   }
   box.append(b)
  }
  results.firstChild.textContent=shown+(shown===1?' result':' results')
  if(!shown)box.innerHTML='<div class="emptyMenu">No settings found. Try a different word.</div>'
  results.append(box)
  $('#pages').scrollTop=0
  if(document.activeElement===input&&settingsActive(state)){
   if(afterSearch==='Enter')box.querySelector('button')?.click()
   if(afterSearch==='ArrowDown')box.querySelector('button')?.focus()
  }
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
  if(pending&&input.value.trim()&&(e.key==='Enter'||e.key==='ArrowDown')){
   afterSearch=e.key;e.preventDefault();return
  }
  if(e.key==='Enter'&&!results.hidden){results.querySelector('button')?.click();e.preventDefault()}
  if(e.key==='ArrowDown'&&!results.hidden){results.querySelector('button')?.focus();e.preventDefault()}
 }
}
function bindMaster(row){
 const slider=row.querySelector('input'),reset=row.querySelector('button')
 let timer=0,editing=false
 function display(value){
  slider.value=value
  slider.setAttribute('aria-valuetext',value+'%')
  reset.textContent=value+'%'
  reset.classList.toggle('boosted',value>100)
 }
 function commit(value){
  clearTimeout(timer)
  timer=0
  editing=false
  display(value)
  send('masterVolume',JSON.stringify([value,true]))
 }
 slider.oninput=()=>{
  editing=true
  display(+slider.value)
  // Coalesce drag events before asking Rust to update every window.
  if(!timer)timer=setTimeout(()=>{
   timer=0
   if(slider.isConnected)send('masterVolume',JSON.stringify([+slider.value,false]))
  },40)
 }
 slider.onchange=()=>commit(+slider.value)
 slider.onblur=()=>{if(editing)commit(+slider.value)}
 reset.onclick=()=>commit(100)
 return value=>{if(!editing)display(value)}
}
let showMaster
function masterVolumeRow(page){
 const heading=document.createElement('h2')
 heading.className='sectionHeading'
 heading.textContent='Volume'
 const group=document.createElement('div')
 group.className='group'
 const row=document.createElement('div')
 row.className='row'
 row.innerHTML='<div><h3>Master volume</h3><p>Tabs and interface sounds. Above 100% boosts supported audio.</p></div><div class="wallActions"><input id="masterSlider" type="range" min="0" max="200" value="100" aria-label="Master volume"><button class="outline" id="masterReset" title="Reset to 100%">100%</button></div>'
 group.append(row)
 page.querySelector('h1').after(heading,group)
 showMaster=bindMaster(row)
}
function customToneRow(page){
 const row=document.createElement('div');row.className='row'
 row.innerHTML='<div><h3>Custom interface sound</h3><p>PCM WAV, up to five seconds.</p></div><div class="wallActions"><button class="outline" id="chooseSound">Choose WAV</button><button class="outline" id="removeSound" hidden>Remove</button></div>'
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
 $('#idmToggle').onclick=()=>change('idm',!state.idmEnabled)
 const folderRow=document.createElement('div')
 folderRow.className='row'
 folderRow.innerHTML='<div><h3>Downloads folder</h3></div><button type="button" class="outline" data-op="downloadsFolder">Open folder</button>'
 page.querySelector('[data-pref=auto_clear_downloads_days]').closest('.group').prepend(folderRow)
}
let settingsBuilt=false
function mountSettings(){
 // Generated by the Rust build. Create these controls only on first entry.
 $('#pages').insertAdjacentHTML('beforeend',settingsMarkup)
 settingsMarkup=''
 settingsBuilt=true
 buildSettings()
 buildQuickEditor()
 initToolbarEditor()
 setupSettingsSearch()
 toolbarKey=appliedTools=undefined
 sessionKey=''
 if(desktopInfo)showDesktopInfo(desktopInfo)
}
function buildSettings(){
 const pages=all('#pages > section'),buttons=all('nav button[data-section]')
 for(const [i,[title,symbol]] of groups.entries()){
  const nav=buttons[i],page=pages[i]
  nav.insertAdjacentHTML('afterbegin',icon(symbol))
  nav.onclick=()=>{showGroup(i);note('tap')}
  for(const control of page.querySelectorAll('[data-pref]')){
   const key=control.dataset.pref
   if(control.tagName==='SELECT'){
    control.onchange=()=>{change(key,'number' in control.dataset?+control.value:control.value);note('tap')}
   }else if(key==='volume'){
    control.onchange=()=>change(key,+control.value)
    control.oninput=()=>control.title=control.value+'%'
   }else if(key==='reset'||key==='preview'){
    control.onclick=()=>key==='reset'?send('reset'):note('bookmark',true)
   }else{
    control.onclick=()=>{
     const to=!control.classList.contains('checked')
     if(key==='mute'||key==='stream')send(key)
     else change(key,to)
     if(key!=='mute'&&(key!=='sounds'||to))note(to?'on':'off',key==='sounds')
    }
   }
  }
  if(symbol==='palette'){
   const choices=document.createDocumentFragment()
   const h=document.createElement('h2')
   h.className='sectionHeading';h.textContent='Theme'
   choices.append(h)
   const box=document.createElement('div');box.className='choices'
   for(const [name,[bg,demo,tint]] of Object.entries(themes)){
    const b=document.createElement('button');b.dataset.theme=name;b.className='choice'
    b.innerHTML='<div class="sample" style="background:'+bg+';--demo:'+demo+';--tint:'+tint+'"></div>'+name
    b.onclick=()=>{change('theme',name);note('tap')};box.append(b)
   }
   choices.append(box)
   buildCustom(choices)
   page.firstChild.after(choices)
   page.querySelector('[data-pref=wallpaper]').closest('.row').after(pictureControls())
  }
  if(symbol==='screen'){
   page.querySelector('[data-pref=stream_border]').closest('.group').append(streamBorderColours())
  }
  if(symbol==='sound'){masterVolumeRow(page);customToneRow(page)}
  if(symbol==='palette'){wallpaperControls(page);buildToolbarEditor(page)}
  if(symbol==='download')downloadsSettingsPage(page)
  if(symbol==='shield')dashboardControls(page)
  if(symbol==='globe'){
   // Static settings rows come from the Rust settings template.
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
}
function extensionsPage(page){
 // The extension panel is already part of the settings template.
 $('#storeSearch').onsubmit=e=>{
  e.preventDefault()
  const q=e.target.elements[0].value.trim()
  send('open','https://chromewebstore.google.com/'+(q?'search/'+encodeURIComponent(q):'category/extensions'))
 }
 $('#extArchive').onclick=()=>send('extInstall','file')
 $('#extMeasure').onclick=()=>{
  const ticket=++usageTicket
  $('#extMeasure').disabled=true
  $('#extUsageStatus').textContent='Measuring for one second…'
  $('#extReadings').replaceChildren()
  send('extensionUsage',String(ticket))
  usageTimeout=setTimeout(()=>extensionReport(ticket,null),6000)
 }
 setupToolbarEditor(page)
 $('#extFolder').onclick=()=>send('extInstall','folder')
}
let usageTicket=0,usageTimeout
function extensionReport(ticket,rows){
 if(ticket!==usageTicket||!$('#extMeasure'))return
 clearTimeout(usageTimeout)
 $('#extMeasure').disabled=false
 $('#extReadings').replaceChildren()
 $('#extUsageStatus').textContent=!rows?'This WebView2 runtime could not report usage.':!rows.length?'No active extensions found.':
  'Total RAM includes private and shared memory. Shared renderers include other frames. Scripts in tabs and workers may have no separate reading.'
 for(const [name,value] of rows||[]){
  const line=document.createElement('div')
  line.className='row'
  const label=document.createElement('span'),metric=document.createElement('strong')
  label.textContent=name
  metric.textContent=value
  line.append(label,metric)
  $('#extReadings').append(line)
 }
}
function extStatus(msg){
 const el=$('#extStatus')
 if(el)el.textContent=msg||''
}
function refreshExtensions(s){
 const box=$('#extList')
 if(!box)return
 $('#extUsage').hidden=!!s.incognito
 if(state?.extensions!==s.extensions||state?.ubo!==s.ubo){
  ++usageTicket
  clearTimeout(usageTimeout)
  $('#extMeasure').disabled=false
  $('#extReadings').replaceChildren()
  $('#extUsageStatus').textContent='Measure memory and CPU on demand.'
 }
 const items=s.extensions||[]
 box.replaceChildren()
 if(!items.length){
  box.innerHTML='<div class="row"><div><h3>No custom extensions installed</h3></div></div>'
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
    input.closest('.prefMore').open=true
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
 row.innerHTML='<div><h3>Border colour</h3></div><div class="swatches"></div>'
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
function appearance(s,firstSettings=false){
 const p=s.prefs,b=document.body
 renderCustomTools(p.toolbar_config||'')
 for(const picker of all('.enginePicker')){
  picker.title='Search engine: '+p.engine+' (click to switch)'
  const src=engineIcons.get(p.engine)
  if(src){
   const badge=picker.querySelector('.pickerLogo')||document.createElement('span')
   badge.className='pickerLogo'
   let img=badge.querySelector('img')
   if(!img){img=document.createElement('img');img.alt='';img.width=img.height=14;badge.append(img)}
   if(img.src!==src)img.src=src
   if(!badge.isConnected){
    const searchSpan=picker.querySelector('span:first-child')
    if(searchSpan&&picker.closest('#search'))searchSpan.replaceWith(badge)
    else picker.prepend(badge)
   }
  }
 }
 applyToolbar(p)
 const showRing=p.stream_border&&((p.stream_border_mode==='Protected'&&s.stream)||(p.stream_border_mode==='Unprotected'&&!s.stream))
 b.classList.toggle('streamRing',!!showRing)
 b.style.setProperty('--stream-ring',p.stream_border_colour)
 b.style.setProperty('--stream-ring-w',p.stream_border_width+'px')
 if(settingsBuilt){
 applyQuickEditor(p)
 updateShortcutEditor(p)
 if($('#streamHex'))$('#streamHex').textContent=p.stream_border_colour.toUpperCase()
 for(const sw of all('.swatch'))sw.classList.toggle('chosen',sw.dataset.swatch.toLowerCase()===p.stream_border_colour.toLowerCase())
 for(const key of ['stream_border_mode','stream_border_width','stream_border_colour']){
  const el=document.querySelector('[data-pref='+key+']')
  if(el)el.disabled=!p.stream_border
 }
 for(const sw of all('.swatch'))sw.disabled=!p.stream_border
 $('#idmToggle').disabled=!s.idmAvailable||s.incognito||p.protect_downloads
 const usingIdm=!!s.idmEnabled&&!$('#idmToggle').disabled
 $('#idmToggle').classList.toggle('checked',usingIdm)
 $('#idmToggle').setAttribute('aria-checked',String(usingIdm))
 const idmMb=p.idm_min_mb??500
 const idmLimitText=idmMb===0?'all web downloads':('downloads over '+idmSize(idmMb))
 $('#idmInfo').textContent=s.incognito?'IDM is off in Incognito.':p.protect_downloads?'Download protection keeps transfers in Naut.':!s.idmAvailable?'IDM not detected. Naut handles downloads.':!usingIdm?'IDM is off. Naut handles downloads.':'Send '+idmLimitText+' to IDM.'+(idmMb>0?' Smaller files stay in Naut.':'')
 $('#sessionNote').textContent=s.incognito?'Incognito uses a separate temporary profile. Downloads stay on this PC.':(s.savedProfile?'Using your saved profile.':'Temporary site data is removed on normal exit. Bookmarks, settings and downloads stay on this PC.')+(p.remember_sites!==!!s.savedProfile?' Open a new window to use the changed setting.':'')
 $('#removeSound').hidden=!s.sound
 $('#chooseSound').textContent=s.sound?'Change WAV':'Choose WAV'
 }
 b.dataset.theme=p.theme
 applyCustom(s)
 if(settingsBuilt)wallpaperSettings(s)
 if(interfaceGain)interfaceGain.gain.value=s.muted?0:masterFactor(p)
 if(s.muted||p.tone!=='Custom'||s.sound!==state?.sound||!masterFactor(p))customAudio?.pause()
 else if(customAudio)customAudio.volume=Math.min(1,p.volume*masterFactor(p)/customAudio.boost)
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
 if(s.update)syncUpdateUI(s)
 if(state?.prefs.compact!==p.compact)landscape()
 if(!settingsBuilt)return
 all('.choice').forEach(el=>{
  const selected=p.theme===el.dataset.theme
  el.classList.toggle('chosen',selected)
  el.setAttribute('aria-pressed',String(selected))
 })
 for(const c of all('[data-pref]')){
  const k=c.dataset.pref
  const v=k==='mute'?s.muted:k==='stream'?s.stream:k==='ublock'?s.ubo:p[k]
  if(c.classList.contains('switch')){
   c.classList.toggle('checked',v);c.setAttribute('aria-checked',String(v))
  }else if(v!==undefined&&c.value!==String(v))c.value=v
  if(k==='save_previews'||k==='unload_idle'||k==='music_memory'||k==='video_low_memory'||k==='popout_quality')c.disabled=!p.saver
  if(k==='steady_playback')c.disabled=!p.saver||(!p.video_low_memory&&!p.music_memory)
  if(k==='volume')c.title=v+'%'
  if(k==='tone')c.querySelector('option[value=Custom]').disabled=!s.sound
  if(k==='remember_sites'||k==='recover_tabs'||k==='startup_restore'||k==='background'||k==='auto_clear_downloads_days'||k==='auto_clear_history_days'||k==='auto_update')c.disabled=!!s.incognito
  if(k==='idm_min_mb')c.disabled=$('#idmToggle').disabled||!s.idmEnabled
  if(k==='winrar_extract')c.disabled=!s.winrarAvailable||!!s.incognito||p.protect_downloads
  if(k==='winrar_delete')c.disabled=!s.winrarAvailable||!!s.incognito||!p.winrar_extract||p.protect_downloads
  if(k==='wallpaper_motion')c.disabled=!p.motion
  if(k==='preview')c.disabled=s.muted||!p.volume||!masterFactor(p)
 }
 const wrNote=$('[data-pref=winrar_extract]')?.closest('.row')?.querySelector('p')
 if(wrNote)wrNote.textContent=s.incognito?'Auto-extraction is off in Incognito.':p.protect_downloads?'Download protection disables automatic extraction.':s.winrarAvailable?'Using '+(s.extractorName||'WinRAR')+'. Unpacks ZIP, RAR and 7z files into separate folders. Excludes IDM downloads.':'Install WinRAR or 7-Zip to extract archives.'
 if(firstSettings||!state||state.extensions!==s.extensions||state.ubo!==s.ubo||state.incognito!==s.incognito)refreshExtensions(s)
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
  else noteEl.textContent=''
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
 const template=$('#quickTemplate')
 if(!template.iconsReady){
  for(const el of template.content.querySelectorAll('[data-symbol]'))el.insertAdjacentHTML('afterbegin',icon(el.dataset.symbol))
  template.iconsReady=true
 }
 menu.id='quickSettings'
 menu.setAttribute('aria-label','Quick settings')
 menu.append(template.content.cloneNode(true))
 const bindings=menuPlan(state.prefs).shortcuts
 for(const button of menu.querySelectorAll('[data-open]')){
  const label=bindings?.[button.dataset.open]
  if(label)button.querySelector('kbd').textContent=label
 }
 const torStatus=menu.querySelector('.torStatus')
 const zoom=menu.querySelector('.quickZoom')
 const [less,reset,more]=zoom.querySelectorAll('button')
 const hidden=new Set(state.prefs.quick_hidden||[])
 if(state.pageZoom==null)hidden.add('pageZoom')
 const items=new Map()
 for(const el of menu.querySelectorAll('[data-quick-display]')){
  const key=el.dataset.quickDisplay
  if(hidden.has(key))el.remove()
  else items.set(key,el)
 }
 const volume=items.get('masterVolume')
 const syncVolume=volume&&bindMaster(volume)
 const links=menu.querySelector('.quickLinks')
 const custom=state.prefs.quick_order?.length
 const footer=menu.querySelector('.customizeAction')
 if(custom){
  for(const key of menuPlan(state.prefs).quick)if(items.has(key))menu.insertBefore(items.get(key),footer)
 }
 if(!links.childElementCount)links.remove()
 for(const line of menu.querySelectorAll('.quickSection')){
  if(custom||!line.nextElementSibling?.dataset.toggle)line.remove()
 }
 const torAnchor=items.get('tor_kill_switch')||items.get('tor')
 if(torAnchor)torAnchor.after(torStatus)
 else torStatus.remove()
 const toggles=menu.querySelectorAll('[data-toggle]')
 menu.onclick=e=>{
  const button=e.target.closest('button:enabled')
  if(!button)return
  const {toggle,zoom,section,open}=button.dataset
  if(toggle){
   const on=button.getAttribute('aria-checked')!=='true'
   send('quickToggle',toggle)
   if(toggle!=='sounds'||on)note(on?'on':'off',toggle==='sounds')
  }else if(zoom)send(zoom)
  else if(section){closeMenu();send('settingsSection',section)}
  else if(open){closeMenu();send(open)}
 }
 menu.refresh=s=>{
  syncVolume?.(s.prefs.master_volume??100)
  const tor=s.tor||{}
  for(const b of toggles){
   const key=b.dataset.toggle
   if(key==='background')b.disabled=!!s.incognito
   if(key==='tor'||key==='tor_kill_switch')b.disabled=!tor.available
   b.setAttribute('aria-checked',String(!!s.prefs[key]))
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
   else text=''
   torStatus.hidden=!text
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
 buildQuick();initRestorePrompt()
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
 // Keep the gesture when a fast drag leaves the narrow strip and crosses
 // into the separate site WebView. Tab drags own their own pointer.
 const caption=e=>!e.button&&!e.target.closest('button,.slot,.tab')
 for(const row of [$('#titleRow'),$('#strip')]){
  let down=null
  row.onpointerdown=e=>{
   if(!caption(e)||!e.isPrimary)return
   if(e.isTrusted)row.setPointerCapture(e.pointerId)
   down={id:e.pointerId,x:e.screenX,y:e.screenY,
    origin:[Math.round(e.clientX*devicePixelRatio),Math.round(e.clientY*devicePixelRatio)]}
  }
  row.onpointermove=e=>{
   if(!down||down.id!==e.pointerId)return
   if(!(e.buttons&1)){down=null;return}
   if(Math.hypot(e.screenX-down.x,e.screenY-down.y)<=3)return
   const origin=down.origin
   down=null
   if(row.hasPointerCapture(e.pointerId))row.releasePointerCapture(e.pointerId)
   send('drag',JSON.stringify(origin))
  }
  row.onpointerup=row.onpointercancel=row.onlostpointercapture=e=>{
   if(down?.id===e.pointerId)down=null
  }
  row.ondblclick=e=>{if(caption(e))send('max')}
 }
}
