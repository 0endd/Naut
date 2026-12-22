// The first level of a Firefox toolbar sits directly in the navigation row.
// Keep the actual paths intact so Library edits and reimports refer to the same folders.
let menuAnchor=null,menuTimer,barEntries=[],extraEntries=[],defaultFolder=[],bmDrag=null,springTimer=null,springTarget=null,reopenPaths=[],suppressBmClick=false
let deviceDialog=null,protocolDialog=null
const panels=()=>Array.from(document.querySelectorAll('.bookmarkPopup:not(#devicePanel[data-request]):not(#protocolPanel)'))
const folderEntry=id=>({path:folders[id],title:folders[id].at(-1)})
const isDescendant=(parent,child)=>parent.length<=child.length&&parent.every((v,i)=>child[i]===v)
function clearBmDrop(){
 clearTimeout(springTimer);springTimer=null;springTarget=null
 for(const el of all('.drop,.dropLeft,.dropRight,.dropTop,.dropBottom,.dropInto'))el.classList.remove('drop','dropLeft','dropRight','dropTop','dropBottom','dropInto')
}
function rememberOpenPopups(){
 reopenPaths=panels().filter(p=>Array.isArray(p.folderPath)).map(p=>p.folderPath)
}
function restoreOpenPopups(chain){
 if(!chain?.length)return
 const bar=$('#bookmarkBar')
 const first=chain[0]
 const btn=[...bar.children].find(b=>!b.hidden&&b._bm?.entry?.path&&equal(b._bm.entry.path,first))
 if(!btn)return
 showPopup(btn,btn._bm.entry,0)
 if(chain.length>1)window._reopenChain=chain.slice(1)
}
function makeBmGhost(entry){
 const g=document.createElement('div')
 g.className='bmGhost'
 if(entry.path)g.innerHTML=icon('folder')
 else g.append(siteIcon(entry.url))
 const label=document.createElement('span')
 label.textContent=entry.title||(entry.url?(()=>{try{return new URL(entry.url).hostname}catch{return entry.url}})():'')
 g.append(label)
 document.body.append(g)
 return g
}
function finishBmDrag(commit){
 const d=bmDrag
 if(!d)return
 bmDrag=null
 window.removeEventListener('pointermove',onBmPointerMove,true)
 window.removeEventListener('pointerup',onBmPointerUp,true)
 window.removeEventListener('pointercancel',onBmPointerCancel,true)
 window.removeEventListener('blur',onBmPointerCancel)
 window.removeEventListener('keydown',onBmKeyDown,true)
 clearBmDrop()
 try{d.el?.releasePointerCapture(d.pointerId)}catch{}
 d.ghost?.remove()
 d.el?.classList.remove('bmDragging')
 document.body.classList.remove('bmMoving')
 if(!d.active)return
 suppressBmClick=true
 setTimeout(()=>suppressBmClick=false,120)
 if(!commit||!d.drop)return
 const drop=d.drop
 if(drop.keepOpen)rememberOpenPopups()
 if(drop.orderPaths){
  send('order',JSON.stringify(drop.orderPaths))
  return
 }
 if(d.kind==='mark'){
  send('moveBookmark',JSON.stringify({
   url:d.url,from:d.folder||[],dest:drop.dest||[],
   targetUrl:drop.target?.url||null,targetFolder:drop.target?(drop.target.folder||[]):null,after:!!drop.after
  }))
 }else if(d.kind==='folder'){
  if(isDescendant(d.path,drop.dest||[]))return
  send('moveFolder',JSON.stringify({
   source:d.path,destParent:drop.dest||[],targetFolder:drop.target?.path||null,after:!!drop.after
  }))
 }
}
function onBmPointerCancel(){finishBmDrag(false)}
function onBmKeyDown(e){if(e.key==='Escape'){e.preventDefault();e.stopImmediatePropagation();finishBmDrag(false)}}
function onBmPointerUp(e){
 if(!bmDrag||e.pointerId!==bmDrag.pointerId)return
 if(bmDrag.active){e.preventDefault();e.stopImmediatePropagation()}
 finishBmDrag(true)
}
function findBmTarget(x,y){
 const hits=document.elementsFromPoint(x,y)
 for(const h of hits){
  if(h.classList?.contains('bmGhost'))continue
  const item=h.closest?.('[data-bm-drag]')
  if(item&&item._bm)return {type:'item',el:item,meta:item._bm}
  const popup=h.closest?.('.bookmarkPopup')
  if(popup&&Array.isArray(popup.folderPath))return {type:'popup',el:popup,path:popup.folderPath}
  if(h.id==='up'&&folder.length)return {type:'up',el:h}
  if(h.id==='bookmarkBar')return {type:'bar',el:h}
 }
 return null
}
function onBmPointerMove(e){
 const d=bmDrag
 if(!d||e.pointerId!==d.pointerId)return
 if(!d.active){
  if(Math.hypot(e.clientX-d.startX,e.clientY-d.startY)<5)return
  d.active=true
  try{d.el.setPointerCapture(d.pointerId)}catch{}
  document.body.classList.add('bmMoving')
  d.el.classList.add('bmDragging')
  d.ghost=makeBmGhost(d.entry)
  if(d.horizontal&&d.entry.path)closeMenu()
 }
 e.preventDefault()
 d.ghost.style.transform='translate('+(e.clientX+12)+'px,'+(e.clientY+12)+'px)'
 const hit=findBmTarget(e.clientX,e.clientY)
 d.drop=null
 let highlightEl=null,highlightCls='',springEl=null,springEntry=null,springDepth=0
 if(hit?.type==='item'){
  const {el,meta}=hit
  const {entry,horizontal,parentFolder,depth}=meta
  const sameMark=d.kind==='mark'&&!entry.path&&d.url===entry.url&&equal(d.folder,entry.folder||[])
  const badFolder=d.kind==='folder'&&entry.path&&isDescendant(d.path,entry.path)
  if(!sameMark&&!badFolder){
   const r=el.getBoundingClientRect()
   const frac=horizontal?(e.clientX-r.left)/Math.max(1,r.width):(e.clientY-r.top)/Math.max(1,r.height)
   const into=!!entry.path&&(d.kind==='mark'||(frac>=0.25&&frac<=0.75))
   const after=!into&&frac>=0.5
   const keepOpen=!horizontal&&depth>=0
   if(into&&entry.path){
    highlightEl=el;highlightCls='dropInto'
    d.drop={dest:entry.path,target:null,after:false,keepOpen}
    if(horizontal||depth>=0){springEl=el;springEntry=entry;springDepth=horizontal?0:depth+1}
   }else if(entry.path&&d.kind==='folder'){
    highlightEl=el;highlightCls=horizontal?(after?'dropRight':'dropLeft'):(after?'dropBottom':'dropTop')
    let orderPaths=null
    if(horizontal){
     const paths=barEntries.filter(m=>m.path).map(m=>m.path)
     const from=paths.findIndex(p=>equal(p,d.path)),to=paths.findIndex(p=>equal(p,entry.path))
     if(from>=0&&to>=0&&equal(d.path.slice(0,-1),entry.path.slice(0,-1))){
      const [moved]=paths.splice(from,1)
      let ins=paths.findIndex(p=>equal(p,entry.path))
      if(after)ins++
      paths.splice(ins,0,moved)
      orderPaths=paths
     }
    }
    d.drop={dest:entry.path.slice(0,-1),target:entry,after,keepOpen,orderPaths}
   }else if(!entry.path&&d.kind==='mark'){
    highlightEl=el;highlightCls=horizontal?(after?'dropRight':'dropLeft'):(after?'dropBottom':'dropTop')
    const dest=entry.folder||[]
    d.drop={dest,target:entry,after,keepOpen}
   }else if(!entry.path&&d.kind==='folder'&&!horizontal){
    const dest=entry.folder||parentFolder||defaultFolder||[]
    if(!isDescendant(d.path,dest)){
     highlightEl=el.closest('.bookmarkPopup')||el;highlightCls='dropInto'
     d.drop={dest,target:null,after:false,keepOpen}
    }
   }
  }
 }else if(hit?.type==='popup'){
  if(!(d.kind==='folder'&&isDescendant(d.path,hit.path))){
   highlightEl=hit.el;highlightCls='dropInto'
   d.drop={dest:hit.path,target:null,after:false,keepOpen:true}
  }
 }else if(hit?.type==='bar'){
  const dest=defaultFolder||[]
  if(!(d.kind==='folder'&&isDescendant(d.path,dest))){
   highlightEl=hit.el;highlightCls='dropInto'
   d.drop={dest,target:null,after:false,keepOpen:false}
  }
 }else if(hit?.type==='up'){
  const dest=folder.slice(0,-1)
  if(!(d.kind==='folder'&&isDescendant(d.path,dest))){
   highlightEl=hit.el;highlightCls='dropInto'
   d.drop={dest,target:null,after:false,keepOpen:false}
  }
 }
 for(const prev of all('.drop,.dropLeft,.dropRight,.dropTop,.dropBottom,.dropInto')){
  if(prev!==highlightEl)prev.classList.remove('drop','dropLeft','dropRight','dropTop','dropBottom','dropInto')
 }
 if(highlightEl&&highlightCls&&!highlightEl.classList.contains(highlightCls)){
  highlightEl.classList.remove('drop','dropLeft','dropRight','dropTop','dropBottom','dropInto')
  highlightEl.classList.add(highlightCls)
 }
 if(springEl&&springEntry){
  if(springTarget!==springEl){
   clearTimeout(springTimer)
   springTarget=springEl
   springTimer=setTimeout(()=>{
    springTimer=null
    if(!bmDrag?.active||!springEl.isConnected)return
    const existing=panels()[springDepth]
    if(!existing||!equal(existing.folderPath,springEntry.path))showPopup(springEl,springEntry,springDepth)
   },380)
  }
 }else if(springTimer){clearTimeout(springTimer);springTimer=null;springTarget=null}
}
function attachBmDrag(el,entry,horizontal,parentFolder,depth=-1){
 if(entry.more)return
 el.dataset.bmDrag='1'
 el._bm={entry,horizontal,parentFolder,depth}
 el.addEventListener('pointerdown',e=>{
  if(e.button!==0||bmDrag||(typeof toolbarEditing!=='undefined'&&toolbarEditing))return
  if(e.target.closest('.x'))return
  suppressBmClick=false
  bmDrag={
   el,entry,kind:entry.path?'folder':'mark',
   url:entry.url||'',folder:entry.folder||[],path:entry.path||null,
   horizontal,parentFolder,depth,
   startX:e.clientX,startY:e.clientY,active:false,ghost:null,drop:null,pointerId:e.pointerId
  }
  window.addEventListener('pointermove',onBmPointerMove,true)
  window.addEventListener('pointerup',onBmPointerUp,true)
  window.addEventListener('pointercancel',onBmPointerCancel,true)
  window.addEventListener('blur',onBmPointerCancel)
  window.addEventListener('keydown',onBmKeyDown,true)
 })
}
document.addEventListener('click',e=>{
 if(suppressBmClick){suppressBmClick=false;e.preventDefault();e.stopImmediatePropagation()}
},true)
function attachSidebarMarkDrag(rowEl,mark){
 attachBmDrag(rowEl,{url:mark.url,title:mark.title,folder:mark.folder||[]},false,folder,-1)
}
function attachSidebarFolderDrag(rowEl,path){
 attachBmDrag(rowEl,{path,title:path.at(-1)},false,folder,-1)
}
function catalog([paths,links,visible,primary]){
 const reopen=reopenPaths.slice()
 closeMenu()
 folders=paths;defaultFolder=paths[primary]||[]
 if(folder.length&&!paths.some(f=>equal(f,folder)))folder=[]
 barEntries=[...visible.map(folderEntry),...links]
 renderBookmarks()
 if(reopen.length)restoreOpenPopups(reopen)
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
  attachBmDrag(b,entry,true,defaultFolder,0)
  if(entry.path)connectMenu(b,entry)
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
 reopenPaths=[];window._reopenChain=[]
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
  attachBmDrag(row,child,false,entry.path||defaultFolder,depth)
  row.onmouseenter=()=>{
   if($('.markMenu')||bmDrag)return
   clearTimeout(menuTimer)
   menuTimer=setTimeout(()=>{
    if(!row.isConnected||bmDrag)return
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
  if(!el.firstChild){const empty=document.createElement('div');empty.className='emptyMenu';empty.textContent='(Empty — drop bookmarks here)';el.append(empty)}
  place()
  if(window._reopenChain?.length){
   const nextPath=window._reopenChain.shift()
   const match=[...el.children].find(r=>r._bm?.entry?.path&&equal(r._bm.entry.path,nextPath))
   if(match)showPopup(match,match._bm.entry,depth+1)
   else window._reopenChain=[]
  }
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
