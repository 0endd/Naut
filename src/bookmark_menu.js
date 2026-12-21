// The first level of a Firefox toolbar sits directly in the navigation row.
// Keep the actual paths intact so Library edits and reimports refer to the same folders.
let menuAnchor=null,menuTimer,barEntries=[],extraEntries=[],defaultFolder=[],barDrag=null
let deviceDialog=null,protocolDialog=null
const panels=()=>Array.from(document.querySelectorAll('.bookmarkPopup:not(#devicePanel[data-request]):not(#protocolPanel)'))
const folderEntry=id=>({path:folders[id],title:folders[id].at(-1)})
function catalog([paths,links,visible,primary]){
 closeMenu()
 folders=paths;defaultFolder=paths[primary]||[]
 if(folder.length&&!paths.some(f=>equal(f,folder)))folder=[]
 barEntries=[...visible.map(folderEntry),...links]
 renderBookmarks()
 if(state?.panel==='bookmarks')fetchRows()
}
const siteIcons=new Map()
function setIcons(batch){
 for(const [key,data] of Object.entries(batch))siteIcons.set(key,data)
 for(const el of all('.siteIcon'))if(Object.hasOwn(batch,el.dataset.site))el.replaceWith(siteIcon(el.dataset.site))
}
function siteIcon(url){
 const el=document.createElement('i')
 el.className='siteIcon';el.setAttribute('aria-hidden','true')
 let host
 try{const u=new URL(url);el.dataset.site=u.origin;host=u.hostname.replace(/^www\./,'')}catch{return el}
 const letter=()=>{el.textContent=host[0]?.toUpperCase()||'•';el.classList.add('letter')
  el.style.background='hsl('+([...host].reduce((h,c)=>(h*31+c.charCodeAt(0))%360,0))+' 43% 37%)'}
 const png=siteIcons.get(el.dataset.site)
 if(png){
  const img=new Image();img.alt='';img.draggable=false;img.onerror=letter
  img.src='data:image/png;base64,'+png
  el.append(img)
 }else letter()
 return el
}
function entryButton(entry){
 const b=document.createElement('button')
 b.innerHTML=icon(entry.path?'folder':entry.more?'more':'globe')+'<span dir="auto"></span>'
 const title=entry.title||new URL(entry.url).hostname
 b.lastChild.textContent=entry.more?'':title
 b.title=title;b.setAttribute('aria-label',title)
 if(!entry.more){
  const edit=e=>markMenu(b,entry,e)
  b.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();edit(e)}
  b.addEventListener('keydown',e=>{if(e.key==='F2'){e.preventDefault();edit()}})
 }
 if(entry.path||entry.more){
  b.setAttribute('aria-haspopup','menu')
  b.setAttribute('aria-expanded','false')
 }else{
  b.firstChild.replaceWith(siteIcon(entry.url))
  b.onclick=e=>{closeMenu();send(e.ctrlKey||e.shiftKey?'open':'go',entry.url)}
  b.onauxclick=e=>{if(e.button===1){closeMenu();send('open',entry.url)}}
 }
 return b
}
let barMetrics
function renderBookmarks(){
 barMetrics=null
 const bar=$('#bookmarkBar')
 bar.replaceChildren()
 for(const entry of barEntries.slice(0,100)){
  const b=entryButton(entry)
  if(entry.path){
   b.draggable=true
   b.ondragstart=e=>{closeMenu();barDrag=entry.path;e.dataTransfer.effectAllowed='move';e.dataTransfer.setData('text/plain','Naut folder')}
   b.ondragover=e=>{if(barDrag){e.preventDefault();b.classList.add('drop')}}
   b.ondragleave=()=>b.classList.remove('drop')
   b.ondragend=()=>{barDrag=null;bar.querySelectorAll('.drop').forEach(el=>el.classList.remove('drop'))}
   b.ondrop=e=>{
    if(!barDrag)return
    e.preventDefault()
    const paths=barEntries.filter(m=>m.path).map(m=>m.path)
    const from=paths.indexOf(barDrag),to=paths.indexOf(entry.path)
    if(from>=0&&to>=0){paths.splice(from,1);paths.splice(to,0,barDrag);send('order',JSON.stringify(paths))}
    b.ondragend()
   }
   connectMenu(b,entry)
  }
  bar.append(b)
 }
 const more={title:'More bookmarks',more:true}
 const overflow=entryButton(more);overflow.id='bookmarkOverflow';overflow.hidden=true
 connectMenu(overflow,more);bar.append(overflow)
 fitBookmarks()
}
function fitBookmarks(){
 const bar=$('#bookmarkBar'),overflow=$('#bookmarkOverflow')
 if(!overflow||bar.hidden)return
 const small=innerWidth<=850
 if(!barMetrics||barMetrics.small!==small||barMetrics.dpi!==devicePixelRatio){
  const items=[...bar.children].slice(0,-1)
  items.forEach(item=>item.hidden=false)
  overflow.hidden=true
  const widths=items.map(item=>item.getBoundingClientRect().width)
  barMetrics={small,dpi:devicePixelRatio,items,widths,total:widths.reduce((a,b)=>a+b,0),count:items.length}
 }
 const {items,widths,total,count}=barMetrics
 const available=Math.min(parseFloat(getComputedStyle(bar).maxWidth),small?innerWidth-560:Infinity)
 let n=items.length
 if(total>available||items.length<barEntries.length){
  let used=28;n=0
  while(n<items.length&&used+widths[n]<=available)used+=widths[n++]
 }
 if(n!==count||overflow.hidden!==(n===barEntries.length)){
  for(let i=Math.min(count,n);i<Math.max(count,n);i++)items[i].hidden=i>=n
  barMetrics.count=n
  overflow.hidden=n===barEntries.length
  extraEntries=barEntries.slice(n)
 }
}
function connectMenu(button,entry){
 button.onclick=()=>{if(menuAnchor===button)closeMenu();else showPopup(button,entry,0)}
 button.onmouseenter=()=>{if(!$('.markMenu')&&menuAnchor?.closest('#bookmarkBar')&&menuAnchor!==button)showPopup(button,entry,0)}
 button.onkeydown=e=>{if(e.key==='ArrowDown'){e.preventDefault();showPopup(button,entry,0,true)}}
}
function updateHoles(){
 if(!state?.extensionPanel&&(!state?.tabs[state.active].url||settingsActive(state)))return
 const els=panels()
 if(deviceDialog)els.unshift(deviceDialog)
 if(protocolDialog)els.unshift(protocolDialog)
 const rects=els.map(el=>{
  const r=el.getBoundingClientRect()
  const rad=parseFloat(getComputedStyle(el).borderTopLeftRadius)||0
  return [r.left,r.top,r.right,r.bottom,rad].map(x=>Math.round(x*devicePixelRatio))
 })
 send('popupBounds',JSON.stringify(rects))
}
function trimMenus(depth){
 clearTimeout(menuTimer)
 for(const el of panels().slice(depth)){if(!el.classList.contains('markMenu'))el.anchor?.setAttribute('aria-expanded','false');el.dispose?.();el.remove()}
}
function closeMenu(){
 if(menuAnchor){
  trimMenus(0);menuAnchor=null
  if(!deviceDialog&&!protocolDialog)send('popupBounds','[]')
 }
 if(deviceDialog)deviceDialog.place()
 if(protocolDialog)protocolDialog.place()
}
function showPopup(anchor,entry,depth,focus=false){
 trimMenus(depth)
 if(!depth&&!entry.devices?.device&&!entry.protocol)menuAnchor=anchor
 const el=document.createElement('div')
 el.className='bookmarkPopup';el.setAttribute('role','menu');el.anchor=anchor
 anchor.setAttribute('aria-expanded','true')
 document.body.append(el)
 function add(child){
  const row=entryButton(child);row.setAttribute('role','menuitem')
  if(child.path){
   row.insertAdjacentHTML('beforeend',icon('chevron'))
   row.onclick=()=>showPopup(row,child,depth+1,true)
  }
  row.onmouseenter=()=>{
   if($('.markMenu'))return
   clearTimeout(menuTimer)
   menuTimer=setTimeout(()=>{
    if(!row.isConnected)return
    if(child.path)showPopup(row,child,depth+1)
    else{trimMenus(depth+1);updateHoles()}
   },160)
  }
  el.append(row)
 }
 function place(){
  const a=anchor.getBoundingClientRect(),w=el.offsetWidth,h=el.offsetHeight
  let x=depth?a.right+2:a.left,y=depth?a.top-5:a.bottom+3
  if(x+w>innerWidth-7)x=depth?a.left-w-2:innerWidth-w-7
  el.style.left=Math.max(6,x)+'px'
  el.style.top=Math.max(4,Math.min(y,innerHeight-h-6))+'px'
  updateHoles()
  if(focus){el.querySelector('button:enabled')?.focus({preventScroll:true});focus=false}
 }
 el.onkeydown=e=>{
  const items=[...el.querySelectorAll('button:enabled')],i=items.indexOf(document.activeElement)
  if(e.key==='ArrowLeft'&&depth){trimMenus(depth);anchor.focus();updateHoles()}
  else if(e.key==='ArrowRight'&&items[i]?.hasAttribute('aria-haspopup'))items[i].click()
  else if(e.key==='ArrowUp'||e.key==='ArrowDown')items[(i+(e.key==='ArrowUp'?-1:1)+items.length)%items.length]?.focus()
  else if(e.key==='Home')items[0]?.focus()
  else if(e.key==='End')items.at(-1)?.focus()
  else return
  e.preventDefault()
 }
 el.onscroll=()=>{if(panels().length>depth+1){trimMenus(depth+1);updateHoles()}}
 if(entry.devices){
  if(entry.devices.device){
   deviceDialog=el
   el.dataset.request=entry.devices.token
   el.place=place
   el.onscroll=null
  }
  fillDevices(el,entry.devices);place();return
 }
 if(entry.protocol){
  protocolDialog=el
  el.dataset.request=entry.protocol.token
  el.place=place
  el.onscroll=null
  fillProtocol(el,entry.protocol);place();return
 }
 if(entry.extensions){fillExtensions(el);place();return}
 if(entry.downloads){
  fillDownloads(el,place)
  place()
  return
 }
 if(entry.toolOverflow){fillToolOverflow(el);place();return}
 if(entry.quickSettings){
  fillQuickSettings(el)
  place()
  return
 }
 if(entry.more){
  extraEntries.forEach(add);place();return
 }
 const path=entry.path
 el.finish=(marks,children)=>{
  children.forEach(id=>add(folderEntry(id)))
  marks.forEach(add)
  if(!el.firstChild){const empty=document.createElement('div');empty.className='emptyMenu';empty.textContent='(Empty)';el.append(empty)}
  place()
 }
 el.oncontextmenu=e=>{e.preventDefault();markMenu(anchor,entry,e)}
 el.folderPath=path
 send('folderLinks',JSON.stringify([depth,path]))
}
function folderLinks([depth,path,links,children]){
 const el=panels()[depth]
 if(el&&equal(path,el.folderPath)&&el.finish){el.finish(links,children);el.finish=null}
}
document.addEventListener('pointerdown',e=>{
 if(e.target.closest('#downloadsBtn,#extensionsBtn,#scheme,#toolMore,.enginePicker,#customTools'))return
 if(e.button===2&&e.target.closest('#toolbar [data-op="privacy"]'))return
 const actions=$('.markMenu')
 if(actions&&!actions.contains(e.target)&&e.target.closest('.bookmarkPopup')){
  trimMenus(panels().indexOf(actions));updateHoles()
 }
 if(!e.target.closest('#bookmarkBar,.bookmarkPopup,#protocolPanel'))closeMenu()
},true)
document.addEventListener('keydown',e=>{
 if(e.key==='Escape'&&!menuAnchor&&protocolDialog){
  protocolDialog.cancel()
  e.stopImmediatePropagation();e.preventDefault()
  return
 }
 if(!menuAnchor)return
 if(e.key==='Escape'){
  const actions=$('.markMenu')
  if(actions&&panels().indexOf(actions)>0){
   trimMenus(panels().indexOf(actions));updateHoles()
   actions.anchor.focus({preventScroll:true})
  }else{const b=menuAnchor;closeMenu();b?.focus()}
  e.stopImmediatePropagation();e.preventDefault()
 }
 else if(e.key==='Tab'&&menuAnchor&&!e.target.closest('.markMenu form'))closeMenu()
},true)
window.addEventListener('blur',closeMenu)
window.addEventListener('resize',()=>{closeMenu();fitBookmarks()})

function devicePrompt(request){
 if(deviceDialog?.dataset.request===String(request.token))return
 if(deviceDialog||!state||state.tabs[state.active].id!==request.id){
  send('deviceDecision',JSON.stringify([request.token,'block']))
  return
 }
 closeMenu()
 showPopup($('#scheme'),{devices:request},0)
}
function protocolPrompt(request){
 if(protocolDialog)protocolDialog.cancel()
 if(!state||state.tabs[state.active].id!==request.id){
  send('protocolDecision',JSON.stringify([request.token,false]))
  return
 }
 closeMenu()
 showPopup($('#scheme'),{protocol:request},0)
}
function fillProtocol(el,{token,app,scheme,preview}){
 el.id='protocolPanel'
 el.setAttribute('role','dialog')
 const heading='Open '+app+'?'
 el.setAttribute('aria-label',heading)
 const title=document.createElement('strong')
 title.innerHTML=icon('globe')
 title.append(heading)
 const desc=document.createElement('p')
 desc.textContent='This website wants to open an external application.'
 const link=document.createElement('b')
 link.textContent=preview||(scheme+':')
 const buttons=document.createElement('div')
 const cancel=document.createElement('button'),open=document.createElement('button')
 cancel.type='button';open.type='button'
 cancel.textContent='Cancel'
 open.textContent='Open '+app
 open.className='grant'
 buttons.append(cancel,open)
 function decide(allow){
  if(protocolDialog!==el)return
  protocolDialog=null
  el.remove()
  el.anchor.setAttribute('aria-expanded','false')
  updateHoles()
  send('protocolDecision',JSON.stringify([token,allow]))
 }
 el.cancel=()=>decide(false)
 cancel.onclick=()=>decide(false)
 open.onclick=()=>decide(true)
 el.append(title,desc,link,buttons)
}
$('#scheme').onclick=()=>{
 if(deviceDialog){closeMenu();deviceDialog.querySelector('button').focus();return}
 if(protocolDialog){closeMenu();protocolDialog.querySelector('button').focus();return}
 const open=menuAnchor===$('#scheme')
 closeMenu()
 if(open||!state)return
 const tab=state.tabs[state.active]
 if(/^https?:/.test(tab.url))showPopup($('#scheme'),{devices:{site:new URL(tab.url).origin,id:tab.id}},0,true)
}
function fillDevices(el,{site,device,token,id,remember,temporary}){
 el.id='devicePanel'
 el.setAttribute('role','dialog')
 el.setAttribute('aria-label','Site permissions')
 const title=document.createElement('strong')
 title.innerHTML=icon(device?device.toLowerCase():'lock')
 title.append(device?'Allow '+device.toLowerCase()+' access?':'Site permissions')
 const origin=document.createElement('b')
 origin.textContent=site
 el.append(title,origin)
 el.setAttribute('aria-label',title.textContent+' '+site)
 if(!device){
  const description=document.createElement('p')
  el.append(description)
  description.textContent='Reset a saved decision, then reload to ask again.'
  for(const name of ['Camera','Microphone']){
   const row=document.createElement('button')
   row.innerHTML=icon(name.toLowerCase())+name+'<span>Reset</span>'
   row.onclick=()=>{closeMenu();send('resetSiteDevice',JSON.stringify([id,site,name]))}
   el.append(row)
  }
  return
 }
 const buttons=document.createElement('div')
 const block=document.createElement('button'),allow=document.createElement('button')
 block.textContent='Block'
 allow.textContent='Allow once'
 allow.className='grant'
 buttons.append(block,allow)
 function decide(decision){
  if(deviceDialog!==el)return
  deviceDialog=null
  el.remove()
  el.anchor.setAttribute('aria-expanded','false')
  updateHoles()
  send('deviceDecision',JSON.stringify([token,decision]))
 }
 el.cancel=()=>decide('block')
 if(remember){
  if(temporary){
   const note=document.createElement('p')
   note.textContent='“Always allow” lasts until this temporary session ends.'
   el.append(note)
  }
  const always=document.createElement('button')
  always.textContent='Always allow'
  always.title='Remember '+device.toLowerCase()+' access for '+site
  always.className='always'
  always.onclick=()=>decide('always')
  buttons.className='withAlways'
  buttons.append(always)
 }
 el.append(buttons)
 block.onclick=el.cancel
 allow.onclick=()=>decide('once')
}
