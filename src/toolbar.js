// Existing buttons retain their handlers while they move between the toolbar and palette.
const toolbarItems=[
 ['back','Back','back','#toolNav [data-op=back]','nav'],
 ['forward','Forward','forward','#toolNav [data-op=forward]','nav'],
 ['reload','Reload','reload','#reload','nav'],
 ['extensions','Extensions','puzzle','#extensionsBtn'],
 ['downloads','Downloads','download','#downloadsBtn'],
 ['incognito','Incognito tab','incognito','#privateBtn'],
 ['stream','Streamproof','screen','#stream'],
 ['player','Media player','player','#toolButtons [data-op=player]'],
 ['history','History','history','#toolHistory'],
 ['library','Bookmarks library','star','#toolLibrary'],
 ['volume','Volume settings','sound','#toolVolume'],
 ['boost','Volume boost','speed','#toolBoost'],
 ['mute','Mute browser','quiet','#toolMute'],
 ['zoom','Zoom in','plus','#toolZoom'],
 ['zoomout','Zoom out','min'],['zoomreset','Reset zoom','search'],
 ['new','New tab','plus'],['reopen','Reopen closed tab','reopen'],
 ['duplicate','Duplicate tab','restore'],['fullscreen','Full screen','fullscreen'],
 ['prev','Previous tab','tabPrev'],['next','Next tab','tabNext'],
 ['togglebar','Toggle bookmarks','folder'],['hardreload','Reload without cache','hardRefresh'],
 ['lockPlayer','Lock media player','lock'],['privacy','Settings','gear']
]
const toolDefaults=['back','forward','reload','extensions','downloads','incognito','stream','player']
const toolNodes=new Map()
let toolbarEditing=false, toolbarKey, toolbarDrag, quickDrag
const quickEntries=()=>[['pageZoom','search','Page zoom'],...quickToggles,['history','history','History'],...quickSections]
const completeOrder=(order,keys)=>[...new Set([...(order||[]),...keys])].filter(key=>keys.includes(key))
function moveWithin(order,key,before){
 const next=order.filter(item=>item!==key)
 const index=next.indexOf(before)
 next.splice(index<0?next.length:index,0,key)
 return next
}
Object.assign(paths,{
 tabPrev:'M3 4h18v16H3zM3 8h18m-8 3-3 3 3 3',
 tabNext:'M3 4h18v16H3zM3 8h18m-10 3 3 3-3 3',
 hardRefresh:'M19 7a8 8 0 1 0 1 9M19 3v5h-5M8 12h8m-4-4v8',
 grip:'M8 5h.1M16 5h.1M8 12h.1M16 12h.1M8 19h.1M16 19h.1',
 reopen:'M4 10a8 8 0 1 1 1 7M4 4v6h6',
 fullscreen:'M4 9V4h5m6 0h5v5m0 6v5h-5m-6 0H4v-5',
 space:'M2 5v14M22 5v14M6 12h12m-9-3-3 3 3 3m6-6 3 3-3 3'
})
let toolLayout,toolUndo,toolResize
const spareSlots=Array.from({length:8},(_,i)=>'space:'+i)
function toolbarLayout(p){
 const entries=new Map(toolbarItems.map(([id,label,symbol])=>[id,{label,symbol}]))
 const links=p.toolbar_links||[]
 links.forEach(({name},i)=>entries.set('link:'+i,{label:name,symbol:'globe'}))
 const order=p.toolbar_order||[],hidden=new Set(p.toolbar_hidden||['history','library','volume','boost','mute','zoom'])
 const overflow=(p.toolbar_overflow||[]).filter(id=>entries.has(id))
 for(const id of spareSlots)if(order.includes(id))entries.set(id,{label:'Flexible Space',symbol:'space'})
 const listed=completeOrder(order,[...entries.keys(),'address']).filter(id=>id==='address'||!hidden.has(id)&&!overflow.includes(id))
 // Older layouts used fixed navigation and action groups. Preserve their order on upgrade.
 const nav=id=>toolbarItems.some(item=>item[0]===id&&item[4]==='nav')
 const visible=listed.filter(id=>toolDefaults.includes(id)||id.startsWith('link:')||order.includes(id)||toolbarItems.some(item=>item[0]===id&&item[3]))
 const split=listed.indexOf('address'),legacy=!order.includes('address')
 const left=legacy?visible.filter(nav):listed.slice(0,split).filter(id=>visible.includes(id))
 const right=legacy?visible.filter(id=>!nav(id)):listed.slice(split+1).filter(id=>visible.includes(id))
 // Keep the real bookmarks row intact, including its folder menus. Its
 // position survives hiding and re-enabling the bookmarks toolbar.
 const marker=order.indexOf('bookmarksBar')
 const side=marker>=0&&!legacy&&marker>order.indexOf('address')?right:left
 const after=marker<0?[]:order.slice(marker+1)
 const pos=side.findIndex(id=>after.includes(id))
 side.splice(pos<0?side.length:pos,0,'bookmarksBar')
 const palette=completeOrder(order,[...entries.keys()]).filter(id=>!left.includes(id)&&!right.includes(id)&&!overflow.includes(id)&&!id.startsWith('space:'))
 const spare=spareSlots.find(id=>!order.includes(id))
 if(spare){entries.set(spare,{label:'Flexible Space',symbol:'space'});palette.unshift(spare)}
 return {entries,toolNav:left,toolButtons:right,toolOverflow:overflow,toolbarPalette:palette,automatic:[]}
}
function makeToolTile(id){
 const {label,symbol}=toolLayout.entries.get(id)
 const tile=document.createElement('button')
 tile.type='button';tile.className='customTile';tile.dataset.tool=id
 tile.innerHTML=icon(symbol);tile.append(label)
 return tile
}
function applyToolbar(p,force=false){
 $('#toolBoost').setAttribute('aria-pressed',String((p.master_volume??100)>100))
 $('#toolBoost').title=(p.master_volume??100)>100?'Reset volume to 100%':'Boost volume to 150%'
 const key=JSON.stringify([p.toolbar_order,p.toolbar_hidden,p.toolbar_overflow,p.toolbar_links,p.compact,p.touch_density,p.toolbar_title,p.bar])
 if(key===toolbarKey&&!force)return
 toolbarDrag?.cancel()
 toolbarKey=key
 const title=$('#titleRow')
 title.hidden=!p.toolbar_title
 document.body.classList.toggle('withTitle',!!p.toolbar_title)
 document.body.classList.toggle('touch',!!p.touch_density&&!p.compact)
 ;(p.toolbar_title?title:$('#strip')).append($('.caption'))
 $('#showTitle').checked=!!p.toolbar_title
 $('#toolDensity').value=p.compact?'compact':p.touch_density?'touch':'normal'
 $('#showBookmarks').value=p.bar?'on':'off'
 toolLayout=toolbarLayout(p)
 for(const [id,node] of toolNodes)if(id.includes(':')){node.remove();toolNodes.delete(id)}
 for(const [id,node] of toolNodes){
  node.hidden=true
  node.draggable=false
 }
 for(const lane of ['toolNav','toolButtons']){
  const target=$('#'+lane)
  target.classList.toggle('spaced',toolLayout[lane].some(id=>id.startsWith('space:')))
  for(const id of toolLayout[lane]){
   let node=toolNodes.get(id)
   if(!node){
    node=makeToolTile(id)
    if(id.startsWith('link:')){
     const {name,url}=p.toolbar_links[+id.slice(5)]
     node.className='icon userTool'
     node.title=name+' · '+url
     node.setAttribute('aria-label',name)
     const caption=document.createElement('span')
     caption.textContent=name
     node.lastChild.replaceWith(caption)
     node.onclick=()=>send('open',url)
    }else{
     node.className='flexibleSpace';node.textContent='';node.title='Flexible Space'
     node.tabIndex=toolbarEditing?0:-1
    }
    toolNodes.set(id,node)
   }
   node.hidden=id==='bookmarksBar'&&(!p.bar||(!toolbarEditing&&!barEntries.length))
   node.draggable=false
   target.append(node)
  }
 }
 for(const node of toolNodes.values())if(node.hidden&&node.id!=='bookmarkBar')node.parentElement.append(node)
 for(const lane of ['toolbarPalette','toolOverflow']){
  const target=$('#'+lane)
  target.replaceChildren()
  for(const id of toolLayout[lane]){
   const tile=makeToolTile(id)
   const add=lane==='toolbarPalette'
   tile.title=(add?'Add to toolbar':'Remove from menu')+' · Alt + '+(add?'Down for overflow':'Up for toolbar')
   tile.onclick=()=>assignToolbar(id,add?'toolButtons':'toolbarPalette')
   target.append(tile)
  }
 }
 $('#toolMore').hidden=!toolLayout.toolOverflow.length&&!toolbarEditing
 const links=$('#toolbarLinksList')
 links.replaceChildren()
 ;(p.toolbar_links||[]).forEach(({name},i)=>{
  const edit=document.createElement('button')
  edit.innerHTML=icon('pencil');edit.append(name);edit.title='Edit '+name
  edit.onclick=()=>showToolLink(i);links.append(edit)
 })
 $('#toolbarAddLink').disabled=links.childElementCount>=6
 scheduleToolFit()
}
function scheduleToolFit(){
 if(toolResize)return
 toolResize=requestAnimationFrame(()=>{
  toolResize=null
  if(!toolLayout)return
  const more=$('#toolMore')
  for(const id of toolLayout.automatic)toolNodes.get(id).hidden=false
  const auto=[]
  if(!toolbarEditing){
   // Let flexbox shrink the address field first. Measure any remaining
   // overflow at the menu edge with the actual bookmarks, links and density.
   more.hidden=!toolLayout.toolOverflow.length
   const toolbar=$('#toolbar'),style=getComputedStyle(toolbar)
   const menu=$('#toolbar [data-op=privacy]').getBoundingClientRect()
   const right=toolbar.getBoundingClientRect().right-parseFloat(style.paddingRight)
   let excess=menu.right-right
   if(excess>0){
    const gap=parseFloat(style.columnGap)
    if(more.hidden)excess+=menu.width+gap
    for(const lane of ['toolButtons','toolNav']){
     const keys=toolLayout[lane]
     for(let i=keys.length-1;i>=0&&excess>0;i--){
      if(keys[i]==='bookmarksBar')continue
      auto.unshift(keys[i])
      excess-=toolNodes.get(keys[i]).getBoundingClientRect().width+(i?gap:0)
     }
    }
   }
   for(const id of auto)toolNodes.get(id).hidden=true
  }
  toolLayout.automatic=auto
  more.hidden=!toolbarEditing&&!overflowIds().length
 })
}
function overflowIds(){
 return [...toolLayout.toolOverflow,...toolLayout.automatic.filter(id=>!id.startsWith('space:'))]
}
function fillToolOverflow(menu){
 menu.id='overflowPopup'
 menu.setAttribute('aria-label','Overflow Menu')
 for(const id of overflowIds()){
  const button=makeToolTile(id),node=toolNodes.get(id)
  button.draggable=false;button.className='';button.disabled=!!node?.disabled
  button.setAttribute('role','menuitem')
  button.onclick=()=>{
   closeMenu()
   if(id.startsWith('link:'))send('open',state.prefs.toolbar_links[+id.slice(5)].url)
   else node.click()
  }
  menu.append(button)
 }
}
function assignToolbar(id,lane,before){
 if(!toolbarEditing||id===before)return
 if(id==='address'||id==='bookmarksBar'){
  if(lane!=='toolNav'&&lane!=='toolButtons')return
 }else if(!toolLayout.entries.has(id))return
 if(lane==='toolOverflow'&&id.startsWith('space:'))return
 const next=name=>lane===name?moveWithin(toolLayout[name],id,before):toolLayout[name].filter(k=>k!==id)
 const toolbar_order=id==='address'
  ?moveWithin([...toolLayout.toolNav,...toolLayout.toolButtons],id,before??(lane==='toolNav'?toolLayout.toolButtons[0]:undefined))
  :[...next('toolNav'),'address',...next('toolButtons')]
 const toolbar_hidden=next('toolbarPalette').filter(k=>!k.startsWith('space:'))
 // Keep removed tools in palette order across restarts.
 toolbar_order.push(...toolbar_hidden)
 saveTools({toolbar_order,toolbar_hidden,toolbar_overflow:next('toolOverflow')})
}
function saveTools(values){
 toolUndo=null
 $('#toolUndo').hidden=true
 send('settings',JSON.stringify({...state.prefs,...values}))
}
function showToolLink(index=null){
 const form=$('#toolbarLinkForm')
 const item=index===null?null:state.prefs.toolbar_links[index]
 form.hidden=false
 form.dataset.index=index??''
 $('#toolName').value=item?.name||''
 $('#toolUrl').value=item?.url||''
 $('#toolRemove').hidden=!item
 $('#toolLinkError').textContent=''
 $('#toolName').focus()
}
function customizeToolbar(open){
 toolbarDrag?.cancel()
 const settings=$('#settings')
 settings.classList.toggle('editing',open)
 $('#toolbarEditor').hidden=!open
 $('#overflowCard').hidden=false
 $('#toolMore').setAttribute('aria-expanded',String(open))
 $('#pages').inert=$('nav').inert=open
 ;(open?$('#toolShelf'):$('#toolbarInline')).append($('#toolbarContents'))
 $('#toolbarLinkForm').hidden=true
 if(open)$('#toolDone').focus()
 else if(!settings.hidden)$('#startCustomize').focus({preventScroll:true})
}
function syncToolbarEditor(){
 const page=$('#appearancePage')
 const editing=!!page&&!page.hidden&&!$('#settings').hidden&&$('#settingResults').hidden
 if(editing===toolbarEditing)return
 if(!editing&&$('#settings').classList.contains('editing'))customizeToolbar(false)
 toolbarEditing=editing
 toolbarDrag?.cancel()
 document.body.classList.toggle('customizeTools',editing)
 if(state){
  applyToolbar(state.prefs,true)
  const blank=!state.tabs[state.active].url||settingsActive(state)
  toolNodes.get('back').disabled=!editing&&!state.back
  toolNodes.get('forward').disabled=!editing&&!state.forward
  $('#reload').disabled=!editing&&blank
  toolNodes.get('player').disabled=!editing&&blank&&!state.floating
 }
}
function buildToolbarEditor(page){
 const inline=document.createElement('div')
 inline.className='group'
 inline.id='toolbarInline'
 inline.innerHTML='<div class="row"><div><h3>Toolbar</h3><p>Drag buttons to the toolbar above or back here to remove them.</p></div><button class="outline" id="startCustomize">Customize toolbar</button></div>'+
 '<div id="toolbarContents"><div id="toolbarPalette" aria-label="Available toolbar tools"></div>'+
 '<div id="toolLinks"><button id="toolbarAddLink">'+icon('plus')+'Add shortcut</button><div id="toolbarLinksList"></div></div>'+
 '<form id="toolbarLinkForm" class="customLinkForm" hidden><label>Name<input id="toolName" maxlength="32" required></label><label>Web address<input id="toolUrl" maxlength="2048" placeholder="https://example.org" required></label><button class="outline" id="toolRemove" type="button">Remove</button><button class="outline" id="toolCancel" type="button">Cancel</button><button class="outline primary">Save</button><p id="toolLinkError" role="status"></p></form></div>'
 page.querySelector('h1').after(inline)
 const editor=document.createElement('div')
 editor.hidden=true;editor.id='toolbarEditor'
 editor.innerHTML='<div id="toolShelf"><h2>Drag items onto the toolbar or back here to remove them.</h2></div>'+
 '<div id="overflowCard"><h3>'+icon('more')+' Overflow Menu</h3><p>Drop buttons here to keep them in the » menu instead of on the toolbar.</p><div id="toolOverflow"></div></div>'+
 '<div id="toolFooter"><label><input id="showTitle" type="checkbox"> Title Bar</label><label>Toolbars<select aria-label="Bookmarks toolbar" id="showBookmarks"><option value="on">Show bookmarks</option><option value="off">Hide bookmarks</option></select></label>'+
 '<label>Density<select id="toolDensity"><option value="compact">Compact</option><option value="normal">Normal</option><option value="touch">Touch</option></select></label>'+
 '<button id="manageThemes">Manage themes</button><div class="toolFinish"><button id="toolUndo" hidden>Undo</button><button id="toolbarDefaults">Restore Defaults</button><button id="toolDone" class="primary">Done</button></div></div>'
 $('#settings').append(editor)
 $('#startCustomize').onclick=()=>customizeToolbar(true)
 $('#toolDone').onclick=()=>customizeToolbar(false)
 $('#manageThemes').onclick=()=>{customizeToolbar(false);$('.choices').scrollIntoView({block:'center'});$('.choice').focus({preventScroll:true})}
 $('#showTitle').onchange=e=>saveTools({toolbar_title:e.target.checked})
 $('#toolDensity').onchange=e=>saveTools({compact:e.target.value==='compact',touch_density:e.target.value==='touch'})
 $('#showBookmarks').onchange=e=>saveTools({bar:e.target.value==='on'})
 $('#toolbarAddLink').onclick=()=>showToolLink()
 $('#toolCancel').onclick=()=>$('#toolbarLinkForm').hidden=true
 $('#toolRemove').onclick=()=>{
  const form=$('#toolbarLinkForm'),index=Number(form.dataset.index),p=state.prefs
  const values={toolbar_links:p.toolbar_links.filter((_,i)=>i!==index)}
  for(const field of ['toolbar_order','toolbar_hidden','toolbar_overflow']){
   values[field]=(p[field]||[]).filter(id=>id!=='link:'+index).map(id=>id.startsWith('link:')&&+id.slice(5)>index?'link:'+(+id.slice(5)-1):id)
  }
  form.hidden=true
  saveTools(values)
 }
 $('#toolbarLinkForm').onsubmit=e=>{
  e.preventDefault()
  const form=e.currentTarget,name=$('#toolName').value.trim(),raw=$('#toolUrl').value.trim()
  try{
   const url=new URL(/^[a-z][a-z0-9+.-]*:/i.test(raw)?raw:'https://'+raw)
   if(!name||!['http:','https:'].includes(url.protocol)||url.username||url.password||url.href.length>2048)throw Error()
   const links=[...state.prefs.toolbar_links||[]]
   if(form.dataset.index===''){if(links.length>=6)return;links.push({name,url:url.href})}
   else links[Number(form.dataset.index)]={name,url:url.href}
   form.hidden=true
   saveTools({toolbar_links:links})
  }catch{$('#toolLinkError').textContent='Enter an HTTP or HTTPS web address.'}
 }
 $('#toolbarDefaults').onclick=()=>{
  const p=state.prefs
  const defaults={toolbar_order:[],toolbar_hidden:[...toolLayout.entries.keys()].filter(id=>!toolDefaults.includes(id)&&!id.startsWith('space:')),toolbar_overflow:[],bar:true,toolbar_title:false,touch_density:false,compact:false}
  if(!toolUndo)toolUndo=Object.fromEntries(Object.keys(defaults).map(key=>[key,p[key]]))
  $('#toolUndo').hidden=false
  send('settings',JSON.stringify({...p,...defaults}))
 }
 $('#toolUndo').onclick=()=>saveTools(toolUndo)
}
function initToolbar(){
 const bookmarks=$('#bookmarkBar')
 bookmarks.dataset.tool='bookmarksBar'
 toolNodes.set('bookmarksBar',bookmarks)
 for(const [id,label,symbol,selector] of toolbarItems){
  const button=selector?$(selector):document.createElement('button')
  if(!selector){
   button.className='icon';button.hidden=true;button.title=label
   button.innerHTML=icon(symbol);button.onclick=()=>send(id)
   $('#toolButtons').append(button)
  }
  button.dataset.tool=id
  toolNodes.set(id,button)
 }
 $('#toolVolume').onclick=()=>send('settingsSection','sound')
 $('#toolBoost').onclick=()=>send('masterVolume',JSON.stringify([(state.prefs.master_volume??100)>100?100:150,true]))
 const bar=$('#toolbar'),more=$('#toolMore')
 more.onclick=()=>{
  if(toolbarEditing){
   if($('#toolbarEditor').hidden)customizeToolbar(true)
   else{
    const card=$('#overflowCard')
    card.hidden=!card.hidden
    more.setAttribute('aria-expanded',String(!card.hidden))
   }
   return
  }
  const open=menuAnchor===more
  closeMenu()
  if(!open)showPopup(more,{toolOverflow:true},0,true)
 }
 const resize=new ResizeObserver(scheduleToolFit)
 for(const item of [$('#bookmarkBar'),$('#closeExtension'),bar])resize.observe(item)
 window.addEventListener('resize',scheduleToolFit)
 bar.addEventListener('click',e=>{
  if(bookmarks.contains(e.target)&&$('#toolbarEditor').hidden)return
  if(toolbarEditing&&e.target.closest('[data-tool]')){e.preventDefault();e.stopImmediatePropagation()}
 },true)
 document.addEventListener('keydown',e=>{
  if(!toolbarEditing)return
  if(e.key==='Escape'&&toolbarDrag){
   e.stopImmediatePropagation();e.preventDefault();toolbarDrag.cancel();return
  }
  if(e.key==='Escape'&&!menuAnchor&&(!$('#toolbarLinkForm').hidden||!$('#toolbarEditor').hidden)){
   e.stopImmediatePropagation();e.preventDefault()
   if(!$('#toolbarLinkForm').hidden)$('#toolbarLinkForm').hidden=true
   else customizeToolbar(false)
   return
  }
  const tool=e.target.closest?.('[data-tool]')
  if(!tool)return
  let lane=tool.parentElement.id,before
  const id=tool.dataset.tool
  if(e.key==='Delete')lane='toolbarPalette'
  else if(e.altKey&&e.key==='ArrowDown')lane='toolOverflow'
  else if(e.altKey&&e.key==='ArrowUp')lane='toolButtons'
  else if(e.altKey&&['ArrowLeft','ArrowRight'].includes(e.key)&&bar.contains(tool)){
   const keys=toolLayout[lane],i=keys.indexOf(id)
   if(e.key==='ArrowLeft'&&i===0||e.key==='ArrowRight'&&i===keys.length-1)return
   before=keys[e.key==='ArrowLeft'?i-1:i+2]
  }else return
  e.preventDefault();e.stopImmediatePropagation()
  assignToolbar(id,lane,before)
 },true)
 // Handle internal moves with pointer capture. System drag-and-drop is
 // disabled for the controls WebView so external files cannot be dropped.
 const gap=document.createElement('span')
 gap.className='toolGap'
 gap.setAttribute('aria-hidden','true')
 const ghost=document.createElement('div')
 ghost.className='toolGhost'
 ghost.setAttribute('aria-hidden','true')
 const palette=$('#toolbarPalette'),overflow=$('#toolOverflow'),card=$('#overflowCard')
 const special=id=>id==='address'||id==='bookmarksBar'
 function destination(d,x,y){
  const hit=document.elementFromPoint(x,y)
  if(!hit)return
  if(more.contains(hit)||card.contains(hit)){
   if(special(d.id)||d.id.startsWith('space:'))return
   if(card.hidden||$('#toolbarEditor').hidden)return {lane:'toolOverflow',target:more}
   const next=[...overflow.children].find(n=>{
    const r=n.getBoundingClientRect()
    return n!==d.node&&y<r.top+r.height/2
   })
   return {lane:'toolOverflow',target:card,next}
  }
  if(palette.contains(hit)||hit.closest('#toolShelf')&&!hit.closest('#toolLinks,#toolbarLinkForm')){
   if(special(d.id))return
   const tile=hit.closest('[data-tool]')
   let next=tile
   if(tile){
    const r=tile.getBoundingClientRect()
    if(x>r.left+r.width/2)next=tile.nextElementSibling
   }
   return {lane:'toolbarPalette',target:palette,next}
  }
  if(!bar.contains(hit))return
  if(gap.contains(hit))return d.drop
  const field=$('#bar').getBoundingClientRect()
  const lane=x<field.left+field.width/2?'toolNav':'toolButtons'
  const target=$('#'+lane)
  // Test the full row, including the address field, gaps and empty ends.
  // Keep hit zones stable while the visible buttons move out of the way.
  const next=d.slots[lane].find(slot=>x<slot.mid)?.node
  return {lane,target,next}
 }
 function clearDrop(d){
  gap.remove()
  d.drop?.target.classList.remove('toolDrop')
  d.drop?.next?.classList.remove('insertBefore')
  d.drop=null
  d.node.classList.remove('toolMoving')
 }
 function move(e){
  const d=toolbarDrag
  if(!d||e.pointerId!==d.pointer)return
  const x=e.clientX,y=e.clientY
  if(!d.active){
   if(Math.hypot(x-d.x,y-d.y)<4)return
   d.active=true
   const root=document.documentElement
   if(e.isTrusted)root.setPointerCapture(d.pointer)
   d.slots={}
   for(const lane of ['toolNav','toolButtons']){
    d.slots[lane]=toolLayout[lane].map(id=>toolNodes.get(id)).filter(n=>!n.hidden&&n!==d.node).map(node=>{
     const rect=node.getBoundingClientRect()
     return {node,mid:rect.left+rect.width/2}
    })
   }
   const entry=toolLayout.entries.get(d.id)??(d.id==='address'?{symbol:'search',label:'Address bar'}:{symbol:'folder',label:'Bookmarks toolbar'})
   ghost.innerHTML=icon(entry.symbol)
   ghost.append(entry.label)
   document.body.append(ghost)
   document.body.classList.add('movingTool')
   d.node.classList.add('toolSource')
   gap.style.width=d.id.startsWith('link:')||d.id==='bookmarksBar'?d.node.offsetWidth+'px':''
   gap.classList.toggle('marker',special(d.id))
  }
  ghost.style.transform='translate('+(x+12)+'px,'+(y+14)+'px)'
  const drop=destination(d,x,y)
  if(d.drop?.target===drop?.target&&d.drop?.next===drop?.next)return
  clearDrop(d)
  if(!drop)return
  d.drop=drop
  drop.target.classList.add('toolDrop')
  if(drop.lane==='toolNav'||drop.lane==='toolButtons'){
   if(bar.contains(d.node)&&!special(d.id))d.node.classList.add('toolMoving')
   drop.target.insertBefore(gap,drop.next||null)
  }else drop.next?.classList.add('insertBefore')
 }
 function endDrag(){
  const d=toolbarDrag
  if(!d)return
  toolbarDrag=null
  clearDrop(d)
  d.node.classList.remove('toolSource')
  document.body.classList.remove('movingTool')
  ghost.remove()
  const root=document.documentElement
  if(root.hasPointerCapture(d.pointer))root.releasePointerCapture(d.pointer)
  document.removeEventListener('pointermove',move,true)
  document.removeEventListener('pointerup',release,true)
  document.removeEventListener('pointercancel',cancel,true)
  root.removeEventListener('lostpointercapture',cancel)
  window.removeEventListener('blur',endDrag)
 }
 function cancel(e){
  if(e.pointerId===toolbarDrag?.pointer)endDrag()
 }
 function release(e){
  const d=toolbarDrag
  if(!d||d.pointer!==e.pointerId)return
  if(d.active)move(e)
  const drop=d.drop
  endDrag()
  if(!d.active)return
  e.preventDefault()
  // The release of a drag must never activate the underlying button.
  const swallow=click=>{if(click.isTrusted){click.stopImmediatePropagation();click.preventDefault()}}
  document.addEventListener('click',swallow,{capture:true,once:true})
  setTimeout(()=>document.removeEventListener('click',swallow,true),0)
  if(drop)assignToolbar(d.id,drop.lane,drop.next?.dataset.tool)
 }
 document.addEventListener('pointerdown',e=>{
  if(!toolbarEditing||e.button!==0||toolbarDrag)return
  const node=e.target.closest('[data-tool],#bar')
  if(!node||!bar.contains(node)&&!palette.contains(node)&&!overflow.contains(node))return
  const id=node.id==='bar'?'address':node.dataset.tool
  if(special(id)&&$('#toolbarEditor').hidden)return
  e.preventDefault()
  toolbarDrag={node,id,x:e.clientX,y:e.clientY,pointer:e.pointerId,cancel:endDrag}
  document.addEventListener('pointermove',move,true)
  document.addEventListener('pointerup',release,true)
  document.addEventListener('pointercancel',cancel,true)
  document.documentElement.addEventListener('lostpointercapture',cancel)
  window.addEventListener('blur',endDrag)
 },true)
}
function applyQuickEditor(prefs){
 const editor=$('#quickEditor')
 if(!editor)return
 const hidden=new Set(prefs.quick_hidden||[])
 const items=new Map(quickEntries().map(([id,,label])=>[id,label]))
 const ordered=completeOrder(prefs.quick_order,[...items.keys()])
 const current=$('#quickActive'),available=$('#quickPalette')
 if(editor.quickKey===JSON.stringify([ordered,[...hidden]]))return
 editor.quickKey=JSON.stringify([ordered,[...hidden]])
 const focused=document.activeElement?.dataset.quickItem
 for(const id of ordered){
  const tile=editor.quickTiles.get(id)
  const inMenu=!hidden.has(id)
  tile.setAttribute('aria-pressed',String(inMenu))
  tile.querySelector('i').innerHTML=icon(inMenu?'min':'plus')
  tile.title=(inMenu?'Drag to reorder or click to remove ':'Drag to add or click to add ')+items.get(id)
  ;(inMenu?current:available).append(tile)
 }
 if(focused)editor.quickTiles.get(focused)?.focus({preventScroll:true})
}
function editQuickMenu(id,include,before=null){
 const keys=quickEntries().map(item=>item[0])
 if(!keys.includes(id))return
 const p=state.prefs,hidden=new Set(p.quick_hidden||[])
 if(include)hidden.delete(id)
 else hidden.add(id)
 const quick_order=include?moveWithin(completeOrder(p.quick_order,keys),id,before):p.quick_order
 send('settings',JSON.stringify({...p,quick_order,quick_hidden:[...hidden]}))
}
function quickMenuEditor(page){
 const editor=document.createElement('div')
 editor.id='quickEditor'
 editor.innerHTML='<div class="row quickIntro"><p>Drag to reorder or move between lists. Click to add or remove. Use Alt + ↑ or ↓ to reorder with the keyboard.</p><button class="outline" id="quickDefaults">Restore defaults</button></div>'+
 '<div class="quickColumns"><div class="customZone"><h3>In the menu</h3><div id="quickActive"></div></div><div class="customZone"><h3>Available items</h3><div id="quickPalette"></div></div></div>'
 page.append(editor)

 const active=$('#quickActive'),palette=$('#quickPalette')
 editor.quickTiles=new Map()
 for(const [id,symbol,label] of quickEntries()){
  const tile=document.createElement('button')
  tile.type='button';tile.className='customTile';tile.draggable=true;tile.dataset.quickItem=id;tile.innerHTML=icon('grip')+icon(symbol)
  tile.append(label,document.createElement('i'))
  tile.onclick=()=>editQuickMenu(id,tile.parentElement===palette)
  tile.onkeydown=e=>{
   if(!e.altKey||tile.parentElement!==active||!['ArrowUp','ArrowDown'].includes(e.key))return
   e.preventDefault()
   const before=e.key==='ArrowUp'?tile.previousElementSibling:tile.nextElementSibling?.nextElementSibling
   if(e.key==='ArrowUp'&&!before)return
   editQuickMenu(id,true,before?.dataset.quickItem)
  }
  editor.quickTiles.set(id,tile)
 }
 let marker
 function clearQuickDrop(){
  marker?.classList.remove('insertBefore','insertAfter')
  marker=null
 }
 for(const target of [active,palette]){
  target.addEventListener('dragstart',e=>{
   quickDrag=e.target.closest('[data-quick-item]')?.dataset.quickItem
   if(quickDrag){e.dataTransfer.effectAllowed='move';e.dataTransfer.setData('text/plain',quickDrag)}
  })
  target.addEventListener('dragover',e=>{
   if(!quickDrag)return
   e.preventDefault()
   clearQuickDrop()
   marker=e.target.closest('[data-quick-item]')
   if(marker&&target===active){
    const box=marker.getBoundingClientRect()
    marker.classList.add(e.clientY<box.top+box.height/2?'insertBefore':'insertAfter')
   }
  })
  target.addEventListener('drop',e=>{
   if(!quickDrag)return
   e.preventDefault()
   clearQuickDrop()
   const item=e.target.closest('[data-quick-item]')
   if(item?.dataset.quickItem!==quickDrag){
    const before=item&&e.clientY<item.getBoundingClientRect().top+item.offsetHeight/2?item:item?.nextElementSibling
    editQuickMenu(quickDrag,target===active,before?.dataset.quickItem)
   }
   quickDrag=null
  })
  target.addEventListener('dragend',()=>{quickDrag=null;clearQuickDrop()})
 }
 $('#quickDefaults').onclick=()=>send('settings',JSON.stringify({...state.prefs,quick_hidden:[],quick_order:[]}))
}
