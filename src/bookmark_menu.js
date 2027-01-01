// The first level of a Firefox toolbar sits directly in the navigation row.
// Keep the actual paths intact so Library edits and reimports refer to the same folders.
let menuAnchor=null,menuTimer,barEntries=[],extraEntries=[],defaultFolder=[],bmDrag=null,springTimer=null,reopenPaths=[],suppressBmClick=false
let deviceDialog=null,protocolDialog=null
const panels=()=>Array.from(document.querySelectorAll('.bookmarkPopup:not(#devicePanel[data-request]):not(#protocolPanel)'))
const folderEntry=id=>({path:folders[id],title:folders[id].at(-1)})
const isDescendant=(parent,child)=>parent.length<=child.length&&parent.every((v,i)=>child[i]===v)
function clearBmDrop(d){
 clearTimeout(springTimer);springTimer=null
 for(const [el,cls] of d.paint||[])el.classList.remove(cls)
 d.paint=[]
}
// The same edge line indicates an insertion in a popup, the Library or
// the bar. Never insert a placeholder that could move the drop target.
function paintBmDrop(d,el,cls,force=false){
 if(!force&&d.lastEl===el&&d.lastClass===cls)return
 d.lastEl=el;d.lastClass=cls
 const next=[]
 if(el&&cls)next.push([el,cls])
 const drop=d.drop
 if(drop&&cls==='dropInto'&&!drop.group&&!drop.returning){
  const dest=drop.dest
  const toolbar=(drop.bar||equal(dest,defaultFolder))&&!el.closest('#list,#folderActions')
  const container=toolbar?$('#bookmarkBar'):panels().find(p=>equal(p.folderPath,dest))||
    (state?.panel==='bookmarks'&&equal(folder,dest)?$('#list'):null)
  if(container){
   const before=toolbar?'dropLeft':'dropTop',after=toolbar?'dropRight':'dropBottom'
   let last=null,firstLink=null,anchor=null
   for(const row of container.children){
    const item=row._bm?.entry
    if(!item||row===d.el)continue
    if(drop.anchor&&item.path&&equal(item.path,drop.anchor)){anchor=row;break}
    if(d.kind==='folder'&&!item.path){firstLink=row;break}
    last=row
   }
   let line=anchor||last||firstLink
   let edge=anchor?(drop.after?after:before):last?after:before
   if(toolbar&&(!line||line.hidden||d.kind==='mark'&&extraEntries.length)){
    const more=$('#bookmarkOverflow')
    if(more&&!more.hidden){line=more;edge=before}
   }
   if(line&&!line.hidden&&line!==el)next.push([line,edge])
   if(line===el&&drop.out)next.splice(0,1,[line,edge])
  }
 }
 for(const [node,name] of d.paint||[])if(!next.some(([n,k])=>n===node&&k===name))node.classList.remove(name)
 for(const [node,name] of next)node.classList.add(name)
 d.paint=next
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
// The address field stays exposed even if the bookmarks bar is completely
// full. Offer explicit destinations there only while dragging from a list.
function folderDropPlaces(d){
 const parent=d.parent,up=parent.slice(0,-1)
 const tray=document.createElement('div')
 tray.className='bmPlaces'
 function add(label,path,key){
  if(equal(path,parent)||(d.path&&isDescendant(d.path,path)))return
  const el=document.createElement('div')
  el.dataset.bmPlace=key;el.bmPath=path
  el.textContent=label;el.title=pathName(path)
  tray.append(el)
 }
 if(parent.length&&!equal(up,defaultFolder))add('↑ '+(up.at(-1)||'All bookmarks'),up,'up')
 add('Bookmarks bar',defaultFolder,'bar')
 if(!tray.childElementCount)return
 const field=$('#bar').getBoundingClientRect(),strip=$('#strip').getBoundingClientRect()
 const wide=field.width>=tray.childElementCount*115
 const width=Math.min(innerWidth-16,wide?field.width:tray.childElementCount*150)
 Object.assign(tray.style,{left:(wide?field.left:(innerWidth-width)/2)+'px',
  top:(wide?field.top:strip.top+3)+'px',height:(wide?field.height:strip.height-4)+'px',width:width+'px'})
 document.body.append(tray)
 d.places=tray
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
 clearBmDrop(d)
 try{document.documentElement.releasePointerCapture(d.pointerId)}catch{}
 d.places?.remove()
 d.ghost?.remove()
 d.el?.classList.remove('bmDragging')
 document.body.classList.remove('bmMoving')
 if(!d.active)return
 // Ignore only the click generated by this release. A fresh pointerdown
 // starts a new interaction, even if it follows the drop immediately.
 suppressBmClick=true
 if(commit&&d.request&&!d.request.returning){
  if(d.keepOpen)rememberOpenPopups()
  send('bookmarkDrop',JSON.stringify(d.request))
 }
}
function onBmPointerCancel(e){
 if(e.type==='pointercancel'&&e.pointerId!==bmDrag?.pointerId)return
 finishBmDrag(false)
}
function onBmKeyDown(e){if(e.key==='Escape'){e.preventDefault();e.stopImmediatePropagation();finishBmDrag(false)}}
function onBmPointerUp(e){
 if(!bmDrag||e.pointerId!==bmDrag.pointerId)return
 if(bmDrag.active){
  // Use the actual release point, even if the last move was coalesced.
  onBmPointerMove(e)
  e.preventDefault();e.stopImmediatePropagation()
 }
 finishBmDrag(true)
}
function findBmTarget(x,y){
 const hits=document.elementsFromPoint(x,y)
 for(const h of hits){
  if(h.classList?.contains('bmGhost'))continue
  if(h.dataset?.bmPlace)return {type:'place',el:h,path:h.bmPath}
  if(h.closest?.('#bookmarkOverflow'))return {type:'more',el:$('#bookmarkOverflow')}
  const item=h.closest?.('[data-bm-drag]')
  if(item&&item._bm)return {type:'item',el:item,meta:item._bm}
  const popup=h.closest?.('.bookmarkPopup')
  if(popup&&Array.isArray(popup.folderPath))return {type:'popup',el:popup,path:popup.folderPath}
  if(folder.length&&h.closest?.('#up,#currentFolder'))return {type:'up',el:h.closest('#up,#currentFolder')}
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
  // A spring-open submenu can remove the source row mid-drag. Capture on
  // the document so the eventual release still reaches this window.
  try{document.documentElement.setPointerCapture(d.pointerId)}catch{}
  clearTimeout(menuTimer)
  document.body.classList.add('bmMoving')
  d.el.classList.add('bmDragging')
  d.ghost=makeBmGhost(d.entry)
  d.toolbarBottom=$('#toolbar').getBoundingClientRect().bottom
  if(!d.horizontal)folderDropPlaces(d)
  if(d.horizontal&&d.entry.path)closeMenu()
 }
 e.preventDefault()
 // Keep the insertion edge and first row of a newly opened menu visible.
 const above=e.clientY>=40&&e.clientY<=d.toolbarBottom
 const x=e.clientX>innerWidth-255?e.clientX-12:e.clientX+12
 d.ghost.style.transform='translate('+x+'px,'+(above?e.clientY-39:e.clientY+12)+'px)'+(x<e.clientX?' translateX(-100%)':'')
 const hit=findBmTarget(e.clientX,e.clientY)
 const el=hit?.el,meta=hit?.meta,entry=meta?.entry
 let edge=0
 if(entry){
  const r=el.getBoundingClientRect()
  const f=meta.horizontal?(e.clientX-r.left)/Math.max(r.width,1):(e.clientY-r.top)/Math.max(r.height,1)
  const margin=entry.path ? .2 : .25
  edge=f<margin?-1:f>1-margin?1:0
 }
 if(d.hit?.el===el&&d.edge===edge)return
 d.hit=hit;d.edge=edge;d.ticket=++bmTicket
 d.request=d.drop=null;d.keepOpen=false
 clearBmDrop(d)
 d.lastEl=null;d.lastClass=''
 d.ghost.classList.remove('bmGroup')
 delete d.ghost.dataset.hint
 if(!hit)return
 if(hit.type==='more'){
  paintBmDrop(d,el,'dropInto')
  springMenu(d,el,{more:true},0)
  return
 }
 const bar=!!(meta?.horizontal||hit.type==='bar'||el.dataset.bmPlace==='bar'||el.closest('.bookmarkPopup')?.anchor?.id==='bookmarkOverflow')
 const path=hit.type==='up'?folder.slice(0,-1):hit.path??defaultFolder
 const target=entry?bmItem(entry):{kind:'container',path}
 if(el===d.el)return
 // A different menu can replace the original row before the next preview.
 // Compute this even on pointerup, which can beat the Rust preview reply.
 const overFolder=entry?.path??(hit.type==='popup'?path:null)
 if(overFolder&&!equal(overFolder,d.parent)&&(!d.path||!isDescendant(d.path,overFolder)))d.visitedOther=true
 const returning=!!(d.visitedOther&&overFolder&&equal(overFolder,d.parent)&&
  !(entry?.path&&d.kind==='folder'&&edge))
 d.request={source:bmItem(d.entry),target,edge,bar,returning}
 d.keepOpen=hit.type==='popup'||(meta&&!bar&&meta.depth>=0)
 if(e.type!=='pointerup')send('bookmarkPreview',JSON.stringify([d.ticket,d.request]))
}
let bmTicket=0
function bmItem(entry){
 return entry.path?{kind:'folder',path:entry.path}:{kind:'link',url:entry.url,folder:entry.folder||[]}
}
function springMenu(d,el,entry,depth){
 springTimer=setTimeout(()=>{
  springTimer=null
  if(bmDrag!==d||!el.isConnected)return
  const open=panels()
  if(open[depth]?.anchor!==el)showPopup(el,entry,depth)
  else if(d.request?.returning&&open.length>depth+1){trimMenus(depth+1);updateHoles()}
 },380)
}
function bmPreview(ticket,drop){
 const d=bmDrag
 if(!d||ticket!==d.ticket||!drop)return
 const {el,meta}=d.hit,entry=meta?.entry
 d.drop=drop
 if(drop.out)d.keepOpen=false
 let node=el,cls='dropInto'
 if(drop.edge){
  cls=meta.horizontal?(drop.after?'dropRight':'dropLeft'):(drop.after?'dropBottom':'dropTop')
 }else if(drop.group)d.ghost.classList.add('bmGroup')
 else{
  if(!drop.returning&&!el.dataset.bmPlace&&!entry?.path)d.ghost.dataset.hint=drop.bar||equal(drop.dest,defaultFolder)?'To bookmarks bar':'To '+(drop.dest.at(-1)||'All bookmarks')
  if(entry?.path&&!drop.out&&(meta.horizontal||meta.depth>=0))springMenu(d,el,entry,meta.horizontal?0:meta.depth+1)
  if(entry?.url&&d.kind==='folder')node=el.closest('.bookmarkPopup')||el.closest('#bookmarkBar')||el
 }
 paintBmDrop(d,node,cls)
}
function attachBmDrag(el,entry,horizontal,parentFolder,depth=-1){
 if(entry.more)return
 el.dataset.bmDrag='1'
 el._bm={entry,horizontal,parentFolder,depth}
 el.addEventListener('pointerdown',e=>{
  if(e.button!==0||bmDrag||(typeof toolbarEditing!=='undefined'&&toolbarEditing))return
  if(e.target.closest('.x'))return
  bmDrag={
   el,entry,kind:entry.path?'folder':'mark',
   url:entry.url||'',folder:entry.folder||[],path:entry.path||null,
   parent:entry.path?entry.path.slice(0,-1):entry.folder||[],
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
 if(suppressBmClick&&e.detail>0){suppressBmClick=false;e.preventDefault();e.stopImmediatePropagation()}
},true)
function attachSidebarMarkDrag(rowEl,mark){
 attachBmDrag(rowEl,{url:mark.url,title:mark.title,folder:mark.folder||[]},false,folder,-1)
}
function attachSidebarFolderDrag(rowEl,path){
 attachBmDrag(rowEl,{path,title:path.at(-1)},false,folder,-1)
}
let catalogRevision
function catalog([paths,links,visible,primary],revision=state?.revision,match=null){
 if(revision!==state?.revision)return
 catalogRevision=revision
 const reopen=reopenPaths.slice()
 const quick=$('.quickBookmark')
 if(!quick)closeMenu()
 folders=paths;defaultFolder=paths[primary]||[]
 quick?.fillFolders(revision,match)
 if(folder.length&&!paths.some(f=>equal(f,folder)))folder=[]
 barEntries=[...visible.map(folderEntry),...links]
 // The initial toolbar plan can run before the asynchronous catalog arrives.
 // Restore visibility before measuring the freshly populated buttons.
 if(state)$('#bookmarkBar').hidden=!state.prefs.bar||(!toolbarEditing&&!barEntries.length)
 renderBookmarks()
 scheduleToolFit()
 if(reopen.length)restoreOpenPopups(reopen)
 if(state?.panel==='bookmarks')fetchRows()
}
const siteIcons=new Map()
function setIcons(batch){
 if(!batch.length)return
 const changed=new Set(batch)
 for(const site of changed)siteIcons.set(site,(siteIcons.get(site)||0)+1)
 for(const el of all('.siteIcon'))if(changed.has(el.dataset.site))el.replaceWith(siteIcon(el.dataset.site))
}
function siteIcon(url){
 const el=document.createElement('i')
 el.className='siteIcon';el.setAttribute('aria-hidden','true')
 let host
 try{const u=new URL(url);el.dataset.site=u.origin;host=u.hostname.replace(/^www\./,'')}catch{return el}
 const letter=()=>{el.textContent=host[0]?.toUpperCase()||'•';el.classList.add('letter')
  el.style.background='hsl('+([...host].reduce((h,c)=>(h*31+c.charCodeAt(0))%360,0))+' 43% 37%)'}
 const version=siteIcons.get(el.dataset.site)
 if(version){
  const img=new Image();img.alt='';img.draggable=false;img.onerror=letter
  img.src='http://naut.localhost/site-icon?site='+encodeURIComponent(el.dataset.site)+'&v='+version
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
 button.onmouseenter=()=>{if(!bmDrag&&!$('.markMenu')&&menuAnchor?.closest('#bookmarkBar')&&menuAnchor!==button)showPopup(button,entry,0)}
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
  if(e.target.matches('input[type=range]'))return
  const items=[...el.querySelectorAll('button:enabled,input[type=range]')],i=items.indexOf(document.activeElement)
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
  // The old row is detached after a spring-open. Restore its dimmed state
  // if this is the original folder, including nested and overflow menus.
  const d=bmDrag
  if(d?.active&&equal(path,d.parent)&&!d.el.isConnected){
   const original=[...el.children].find(row=>{
    const item=row._bm?.entry
    return d.path?item?.path&&equal(item.path,d.path):item?.url===d.url
   })
   if(original){d.el=original;original.classList.add('bmDragging')}
  }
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
function folderLinks([depth,path,links,children,revision=catalogRevision]){
 if(revision!==catalogRevision||revision!==state?.revision)return
 const el=panels()[depth]
 if(el&&equal(path,el.folderPath)&&el.finish){
  el.finish(links,children);el.finish=null
  if(bmDrag?.active)paintBmDrop(bmDrag,bmDrag.lastEl,bmDrag.lastClass,true)
 }
}
document.addEventListener('pointerdown',e=>{
 suppressBmClick=false
 if(e.target.closest('#downloadsBtn,#extensionsBtn,#scheme,#toolMore,.enginePicker,#customTools,[data-op="bookmark"]'))return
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
 else if(e.key==='Tab'&&menuAnchor&&!e.target.closest('.markMenu form,.quickBookmark form'))closeMenu()
},true)
window.addEventListener('blur',closeMenu)
window.addEventListener('resize',()=>{
 if(bmDrag)finishBmDrag(false)
 if(!$('.quickBookmark'))closeMenu()
 fitBookmarks()
})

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
 desc.textContent='Open this address in another application?'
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
