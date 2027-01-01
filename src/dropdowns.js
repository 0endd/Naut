// These menus share the toolbar's native clipping and dismissal behaviour.
function smallMenu(anchor,x,y,width,kind,parent=null){
 if(parent)trimMenus(panels().indexOf(parent)+1)
 else closeMenu()
 const box=document.createElement('div')
 box.className='bookmarkPopup '+kind
 box.anchor=anchor
 if(!parent)menuAnchor=anchor
 box.style.width=Math.min(width,innerWidth-16)+'px'
 document.body.append(box)
 box.place=()=>{
  let left=x??(anchor.getBoundingClientRect().right-box.offsetWidth)
  const top=y??($('header').getBoundingClientRect().bottom+4)
  if(parent){
   const r=parent.getBoundingClientRect()
   left=innerWidth-r.right>=box.offsetWidth+10||innerWidth-r.right>=r.left?r.right+2:r.left-box.offsetWidth-2
  }
  box.style.left=Math.max(8,Math.min(left,innerWidth-box.offsetWidth-8))+'px'
  box.style.top=Math.max(4,Math.min(top,innerHeight-box.offsetHeight-8))+'px'
  updateHoles()
 }
 box.action=(label,fn)=>{
  const b=document.createElement('button')
  b.type='button';b.textContent=label;b.onclick=fn
  box.append(b)
  return b
 }
 return box
}
let editSerial=0
function showQuickBookmark(tab,url,id,mark,revision){
 const star=$('#bar [data-op="bookmark"]'),active=state?.tabs[state.active]
 if(!star||active?.id!==tab||active.url!==url)return
 if(menuAnchor===star){closeMenu();star.focus();return}
 const box=smallMenu(star,null,null,316,'quickBookmark')
 const ticket=++editSerial
 box.ticket=ticket
 if(id!==null)box.matchRequest=JSON.stringify([ticket,mark])
 star.setAttribute('aria-expanded','true')
 box.setAttribute('role','dialog')
 box.setAttribute('aria-labelledby','bookmarkHeading')
 box.innerHTML=`<form autocomplete="off">
  <div class="row"><strong id="bookmarkHeading">${id===null?'Add bookmark':'Edit bookmark'}</strong>
   <button type="button" aria-expanded="false" title="Edit address" aria-label="Edit address">${icon('pencil')}</button></div>
  <label>Name<input maxlength="240"></label>
  <label hidden>Address<input spellcheck="false"></label>
  <div class="row"><label>Folder<select></select></label>
   <button type="button" aria-expanded="false" title="New folder" aria-label="New folder">${icon('addfolder')}</button></div>
  <label hidden>New folder name<input maxlength="120"></label>
  <div role="alert"></div>
  <div class="row"><button type="button" class="danger">Remove</button>
   <button type="button" class="cancel">Cancel</button><button class="primary" type="submit">Save</button></div>
 </form>`
 const form=box.firstChild
 const [edit,title,address,dest,add,child,remove,cancel,save]=form.elements
 title.value=mark.title||mark.url
 address.value=mark.url
 edit.title='Edit address · '+mark.url
 let selected=id===null?(folder.length?folder:null):mark.folder||[]
 let busy=false,conflict=false
 function availability(){
  save.disabled=busy||conflict||!dest.value
  remove.disabled=busy||conflict
 }
 dest.onchange=()=>{selected=JSON.parse(dest.value);availability()}
 box.fillFolders=(version,match)=>{
  // Keep the draft across catalog updates. Only Rust can retarget an
  // existing row after checking the original title, URL and full path.
  if(version!==undefined&&version!==revision){
   if(id===null)revision=version
   else if(match?.[0]===ticket&&match[1]!==null){
    id=match[1];revision=version
   }else{
    conflict=true
    box.querySelector('[role=alert]').textContent='This bookmark changed or was removed. Copy your edits before reopening it.'
   }
  }
  dest.replaceChildren()
  for(const path of [[],...folders])dest.add(new Option(pathName(path),JSON.stringify(path)))
  dest.value=JSON.stringify(selected??defaultFolder)
  if(!dest.value){
   const missing=new Option('Choose a folder…','',true,true)
   missing.disabled=true
   dest.prepend(missing)
   dest.selectedIndex=0
  }
  availability()
 }
 box.fillFolders()
 function toggle(button,input){
  const label=input.parentElement
  label.hidden=!label.hidden
  button.setAttribute('aria-expanded',String(!label.hidden))
  box.place()
  if(!label.hidden){input.focus();input.select()}
 }
 edit.onclick=()=>toggle(edit,address)
 add.onclick=()=>toggle(add,child)
 const dismiss=()=>{closeMenu();star.focus({preventScroll:true})}
 cancel.onclick=dismiss
 remove.hidden=id===null
 remove.onclick=()=>{dismiss();send('forget',JSON.stringify(['marks',id,revision]))}
 form.onsubmit=e=>{
  e.preventDefault()
  if(save.disabled||!dest.value)return
  const path=JSON.parse(dest.value),name=child.parentElement.hidden?'':child.value.trim()
  if(name)path.push(name)
  busy=true;availability()
  send('quickBookmarkSave',JSON.stringify([ticket,tab,url,id,{title:title.value.trim(),url:address.value.trim(),folder:path},!!name,revision]))
 }
 box.finish=error=>{
  if(!error){dismiss();return}
  busy=false;availability()
  box.querySelector('[role=alert]').textContent=error
  box.place()
 }
 form.onkeydown=e=>{
  if(e.key!=='Tab')return
  const controls=Array.from(form.elements).filter(x=>!x.disabled&&x.offsetWidth)
  const first=controls[0],last=controls.at(-1)
  if(e.target===(e.shiftKey?first:last)){e.preventDefault();(e.shiftKey?last:first).focus()}
 }
 box.place();title.focus();title.select();title.scrollLeft=0
}
function bookmarkSaved(ticket,error){
 const box=$('.quickBookmark')
 if(box?.ticket===ticket)box.finish(error)
}
function markMenu(b,entry,e){
 const r=b.getBoundingClientRect()
 const parent=b.closest('.bookmarkPopup')||panels().find(p=>p.anchor===b&&!p.classList.contains('markMenu'))
 const box=smallMenu(b,e?.clientX||r.left,parent&&parent.contains(b)?r.top-5:e?.clientY||r.bottom,238,'markMenu',parent)
 const token=++editSerial
 box.dataset.token=token
 box.textContent='Loading…'
 box.place()
 send('editEntry',JSON.stringify({token,...(entry.path?{path:entry.path}:{mark:entry})}))
}
function markActions(token,entry){
 const box=$('.markMenu')
 if(!box||+box.dataset.token!==token)return
 const {mark,path,id}=entry
 const revision=entry.revision??state.revision
 const done=(op,arg)=>{closeMenu();send(op,JSON.stringify(arg))}
 function editor(child=false){
  box.replaceChildren()
  const form=document.createElement('form')
  form.innerHTML='<input required placeholder="Name" aria-label="Name"><input required type="url" aria-label="Address"><select aria-label="Folder"></select><button class="primary">Save</button>'
  const [title,url,parent]=form.elements
  title.value=child?'':path?path.at(-1):mark.title||mark.url
  title.maxLength=path?120:240
  url.hidden=url.disabled=!!path
  url.value=mark?.url||''
  for(const f of [[],...folders]){
   if(path&&!child&&equal(f.slice(0,path.length),path))continue
   parent.add(new Option(pathName(f),JSON.stringify(f)))
  }
  parent.value=JSON.stringify(child?path:path?path.slice(0,-1):mark.folder||[])
  form.onsubmit=ev=>{
   ev.preventDefault()
   const dest=JSON.parse(parent.value)
   if(path)done('folder',[child?null:path,dest,title.value.trim(),revision])
   else done('edit',[id,{title:title.value.trim(),url:url.value.trim(),folder:dest},false,revision])
  }
  box.append(form)
  box.action('Cancel',draw)
  box.style.width='292px';box.place();title.select();title.focus()
 }
 function draw(){
  box.replaceChildren()
  if(mark)box.action('Open in new tab',()=>{closeMenu();send('open',mark.url)})
  box.action(path?'Rename or move folder':'Edit bookmark',()=>editor())
  if(path)box.action('New subfolder',()=>editor(true))
  const remove=box.action(path?'Delete folder…':'Remove bookmark',()=>{
   if(path){
    box.replaceChildren(folderConfirmation(path,revision,draw,closeMenu))
    box.place()
    box.querySelector('button').focus()
    return
   }
   remove.textContent='Confirm removal'
   remove.onclick=()=>done('forget',['marks',id,revision])
  })
  remove.className='danger'
  box.place()
 }
 draw()
}

// Prepare only the blank, active site view. The address stays in the controls
// until the user confirms the action, including for a bookmark that is dragged.
function blankSiteTab(){
 const tab=state?.tabs[state.active]
 if(!tab||tab.url||tab.private||state.incognito||!state.prefs.prepare_input||toolbarEditing)return
 return tab.id
}
function sitePressTarget(e){
 if(e.button!==0||e.pointerType!=='mouse'||e.ctrlKey||e.shiftKey||e.altKey||e.metaKey)return
 if(e.target.closest('.x'))return
 const button=e.target.closest('#quick .shortcut:not(.addShortcut),button[data-bm-drag]')
 if(button&&(button.classList.contains('shortcut')||button._bm?.entry.url))return button
}
function startSitePress(e){
 const id=blankSiteTab()
 if(id==null)return
 // Start only an empty renderer for a deliberate click in a blank tab.
 // Rust releases it after 750 ms unless typing or navigation takes over.
 if(e.button===0&&e.target.matches('#url,#query')){
  send('prepareSite','press:'+id)
  return
 }
 const button=sitePressTarget(e)
 if(!button)return
 send('prepareSite','press:'+id)
 const pointer=e.pointerId
 function finish(ev){
  if(ev.type!=='blur'&&ev.pointerId!==pointer)return
  window.removeEventListener('pointerup',finish,true)
  window.removeEventListener('pointercancel',finish,true)
  window.removeEventListener('blur',finish)
  if(ev.type!=='pointerup'||bmDrag?.active||!button.contains(ev.target)||ev.ctrlKey||ev.shiftKey||ev.altKey||ev.metaKey)
   send('prepareSite','cancel:'+id)
 }
 window.addEventListener('pointerup',finish,true)
 window.addEventListener('pointercancel',finish,true)
 window.addEventListener('blur',finish)
}
window.addEventListener('pointerdown',e=>{if(e.isTrusted)startSitePress(e)},true)

let suggestionId=0,suggestTimer,suggestInline=false,suggestTyped=''
function initSuggestions(input){
 let requestedFor,lastPrepared=0
 const ask=(e)=>{
  clearTimeout(suggestTimer)
  const n=++suggestionId
  if($('.suggestions'))closeMenu()
  if(!state||state.incognito||state.tabs[state.active].private)return
  const isInput=e&&e.type==='input'
  const raw=input.value
  const q=raw===state.tabs[state.active].url?'':raw.trim()
  // Don't wait for the autocomplete debounce on a fast paste and Enter.
  if(isInput&&e.isTrusted&&!e.isComposing&&q){
   const id=blankSiteTab()
   // Refresh the eight-second blank renderer reservation during longer
   // edits. No timer, URL or keystroke content is sent to the preparer.
   const now=performance.now()
   if(id!=null&&(requestedFor!==id||now-lastPrepared>=3000)){
    requestedFor=id
    lastPrepared=now
    send('prepareSite','input:'+id)
   }
  }
  suggestTyped=q
  // Keep pasted, dropped and IME-provided text verbatim. A late suggestion
  // may still populate the dropdown, but only typing can complete a host.
  suggestInline=isInput&&e.inputType==='insertText'&&!e.isComposing&&q.length>=2&&!q.includes(' ')&&input.selectionStart===raw.length&&input.selectionEnd===raw.length
  suggestTimer=setTimeout(()=>{
   if(document.activeElement===input&&n===suggestionId)send('suggest',JSON.stringify([n,input.id,q.slice(0,160)]))
  },45)
 }
 input.addEventListener('input',ask)
 input.addEventListener('click',ask)
 input.addEventListener('keydown',e=>{
  const box=$('.suggestions')
  if(e.key==='Escape'&&box){
   e.preventDefault();e.stopPropagation()
   closeMenu()
   if(suggestTyped)input.value=suggestTyped
   return
  }
  if(!box){if(e.key==='ArrowDown')ask();return}
  const items=[...box.children]
  if(e.key==='Enter'&&box.selected>=0){e.preventDefault();items[box.selected].click();return}
  if(e.key==='Tab'&&items.length){
   e.preventDefault()
   const pick=items[box.selected>=0?box.selected:0]
   if(pick?.dataset.url){
    input.value=pick.dataset.url
    input.setSelectionRange(input.value.length,input.value.length)
   }
   return
  }
  if(e.key==='ArrowDown'||e.key==='ArrowUp'){
   e.preventDefault()
   const delta=e.key==='ArrowUp'?-1:1
   box.selected=box.selected<0?(delta===1?0:items.length-1):(box.selected+delta+items.length)%items.length
   items.forEach((v,i)=>v.classList.toggle('picked',i===box.selected))
   const chosen=items[box.selected]
   if(chosen){
    chosen.scrollIntoView({block:'nearest'})
    if(chosen.dataset.url){
     input.value=chosen.dataset.kind==='search'?chosen.dataset.name:chosen.dataset.url
    }
   }
  }
 })
 input.addEventListener('blur',()=>{requestedFor=undefined;++suggestionId;suggestInline=false;if($('.suggestions'))closeMenu()})
}
function suggestions(n,id,rows){
 const input=document.getElementById(id)
 if(!input||document.activeElement!==input||n!==suggestionId||!rows.length||state.incognito||state.tabs[state.active].private)return
 // Inline host completion (like Chrome/Firefox) when typing forward into a host prefix match.
 if(suggestInline&&suggestTyped&&input.value===suggestTyped&&input.selectionStart===input.value.length&&input.selectionEnd===input.value.length){
  const top=rows[0]
  if(top[4]>suggestTyped.length&&top[3].startsWith(suggestTyped.toLowerCase())){
   input.value=suggestTyped+top[3].slice(suggestTyped.length,top[4])
   input.setSelectionRange(suggestTyped.length,input.value.length)
  }
  suggestInline=false
 }
 const r=input.form.getBoundingClientRect()
 const box=smallMenu(input,r.left,r.bottom+4,r.width,'suggestions')
 box.selected=-1
 box.style.maxHeight=Math.max(65,innerHeight-r.bottom-12)+'px'
 box.onmousedown=e=>e.preventDefault()
 for(const [name,url,kind,detail] of rows){
  const item=box.action('',()=>{closeMenu();input.value=url;input.blur();send('go',url)})
  item.dataset.url=url
  item.dataset.name=name
  item.dataset.kind=kind
  const lead=kind==='search'?(()=>{const s=document.createElement('span');s.innerHTML=icon('search');return s.firstChild})():siteIcon(url)
  const label=document.createElement('span')
  label.textContent=name
  const hint=document.createElement('small')
  hint.textContent=detail
  item.replaceChildren(lead,label,hint)
 }
 box.place()
}
for(const id of ['query','url'])initSuggestions(document.getElementById(id))
