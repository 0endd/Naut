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
  let left=x
  if(parent){
   const r=parent.getBoundingClientRect()
   left=innerWidth-r.right>=box.offsetWidth+10||innerWidth-r.right>=r.left?r.right+2:r.left-box.offsetWidth-2
  }
  box.style.left=Math.max(8,Math.min(left,innerWidth-box.offsetWidth-8))+'px'
  box.style.top=Math.max(4,Math.min(y,innerHeight-box.offsetHeight-8))+'px'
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
   if(path)done('folder',[child?null:path,dest,title.value.trim()])
   else done('edit',[id,{title:title.value.trim(),url:url.value.trim(),folder:dest},false])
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
  const remove=box.action(path?'Delete empty folder':'Remove bookmark',()=>{
   remove.textContent='Confirm removal'
   remove.onclick=()=>path?done('dropfolder',path):done('forget',['marks',id])
  })
  remove.className='danger'
  box.place()
 }
 draw()
}

let suggestionId=0,suggestTimer,suggestInline=false,suggestTyped=''
function initSuggestions(input){
 const ask=(e)=>{
  clearTimeout(suggestTimer)
  const n=++suggestionId
  if($('.suggestions'))closeMenu()
  if(!state||state.incognito||state.tabs[state.active].private)return
  const isInput=e&&e.type==='input'
  const raw=input.value
  const q=raw===state.tabs[state.active].url?'':raw.trim()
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
 input.addEventListener('blur',()=>{++suggestionId;suggestInline=false;if($('.suggestions'))closeMenu()})
}
function suggestions(n,id,rows){
 const input=document.getElementById(id)
 if(!input||document.activeElement!==input||n!==suggestionId||!rows.length||state.incognito||state.tabs[state.active].private)return
 // Inline host completion (like Chrome/Firefox) when typing forward into a host prefix match.
 if(suggestInline&&suggestTyped&&input.value===suggestTyped&&input.selectionStart===input.value.length&&input.selectionEnd===input.value.length){
  const top=rows[0]
  if(top&&top[2]!=='search'){
   try{
    const host=new URL(top[1]).hostname.replace(/^www\./,'')
    const typedLower=suggestTyped.toLowerCase()
    if(host.startsWith(typedLower)&&host.length>typedLower.length){
     input.value=suggestTyped+host.slice(typedLower.length)
     input.setSelectionRange(suggestTyped.length,input.value.length)
    }
   }catch{}
  }
  suggestInline=false
 }
 const r=input.form.getBoundingClientRect()
 const box=smallMenu(input,r.left,r.bottom+4,r.width,'suggestions')
 box.selected=-1
 box.style.maxHeight=Math.max(65,innerHeight-r.bottom-12)+'px'
 box.onmousedown=e=>e.preventDefault()
 for(const [name,url,kind] of rows){
  const item=box.action('',()=>{closeMenu();input.value=url;input.blur();send('go',url)})
  item.dataset.url=url
  item.dataset.name=name
  item.dataset.kind=kind
  const lead=kind==='search'?(()=>{const s=document.createElement('span');s.innerHTML=icon('search');return s.firstChild})():siteIcon(url)
  const label=document.createElement('span')
  label.textContent=name
  const hint=document.createElement('small')
  if(kind==='search')hint.textContent='Recent search'
  else{
   try{
    const u=new URL(url)
    const host=u.hostname.replace(/^www\./,'')
    const path=u.pathname&&u.pathname!=='/'?u.pathname:''
    const suffix=kind==='bookmark'?' · Bookmark':kind==='tab'?' · Open tab':''
    hint.textContent=host+path.slice(0,32)+suffix
   }catch{hint.textContent=url}
  }
  item.replaceChildren(lead,label,hint)
 }
 box.place()
}
for(const id of ['query','url'])initSuggestions(document.getElementById(id))
