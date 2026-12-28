// Keep a conservative record of edits without collecting field values.
(()=>{
 if(window!==window.top)return
 let interacted=false
 // A feed can remove entire comment editors as it scrolls. Don't retain
 // a detached editor and all its descendants for the lifetime of the tab.
 const seenEditors=new WeakSet(),editedEditables=new Set()
 const navKeys=new Set(['ArrowUp','ArrowDown','ArrowLeft','ArrowRight','PageUp','PageDown','Home','End',' ','Shift','Control','Alt','Meta','Escape'])
 const editable=el=>el instanceof Element&&(el.matches('input,textarea,select')||el.isContentEditable)
 const isSearchBox=el=>el.type==='search'||el.name==='search_query'||el.name==='q'||el.getAttribute('role')==='combobox'||el.closest('[role="search"]')!==null
 const interactive='a,button,input,textarea,select,summary,details,label,form,[role=button],[role=tab],[role=menuitem],[role=checkbox],[role=radio],[role=switch],[role=textbox],[tabindex]:not([tabindex="-1"]),[onclick],[contenteditable]:not([contenteditable="false"])'
 const recordEditable=e=>{
  if(!e.isTrusted||!(e.target instanceof Element))return
  const host=e.target.closest('[contenteditable]:not([contenteditable="false"])')
  if(host&&!seenEditors.has(host)){
   seenEditors.add(host)
   editedEditables.add(new WeakRef(host))
  }
 }
 const mark=e=>{if(e.isTrusted){interacted=true;recordEditable(e)}}
 for(const name of ['input','change','submit','drop','paste']){
  window.addEventListener(name,mark,{capture:true,passive:true})
 }
 window.addEventListener('keydown',e=>{
  if(!e.isTrusted)return
  if(!editable(e.target)&&(navKeys.has(e.key)||/^F([1-9]|1[0-2])$/.test(e.key)))return
  interacted=true
  if(editable(e.target)&&!navKeys.has(e.key)&&!/^F([1-9]|1[0-2])$/.test(e.key))recordEditable(e)
 },{capture:true,passive:true})
 window.addEventListener('pointerdown',e=>{
  if(!e.isTrusted||interacted)return
  if(e.target instanceof Element&&e.target.closest(interactive))interacted=true
 },{capture:true,passive:true})
 Object.defineProperty(document,Symbol.for('naut.idlePage'),{value:()=>{
  if(interacted||!document.hidden||document.readyState!=='complete'||window.onbeforeunload||history.length>1)return null
  if(document.querySelector('textarea,[contenteditable]:not([contenteditable="false"]),iframe,object,embed,canvas,video,audio,input[type=password],input[type=file]'))return null
  for(const el of document.querySelectorAll('input')){
   if(el.value!==el.defaultValue||el.checked!==el.defaultChecked)return null
  }
  for(const el of document.querySelectorAll('select')){
   if(el.selectedOptions.length&&[...el.options].some(o=>o.selected!==o.defaultSelected))return null
  }
  return [Math.round(scrollX),Math.round(scrollY)]
 }})
 Object.defineProperty(document,Symbol.for('naut.discardSafe'),{value:()=>{
  if(!document.hidden||document.readyState!=='complete'||window.onbeforeunload)return null
  if(navigator.mediaSession?.playbackState==='playing')return null
  if([...document.querySelectorAll('audio,video')].some(m=>!m.paused&&!m.ended))return null
  for(const ref of editedEditables){
   const el=ref.deref()
   if(!el){editedEditables.delete(ref);continue}
   if(el.isConnected&&el.textContent.trim().length>0)return null
  }
  for(const el of document.querySelectorAll('input')){
   if(el.type==='file'&&el.files?.length>0)return null
   if(isSearchBox(el))continue
   if(el.value!==el.defaultValue||el.checked!==el.defaultChecked)return null
  }
  for(const el of document.querySelectorAll('textarea')){
   if(el.value!==el.defaultValue)return null
  }
  for(const el of document.querySelectorAll('select')){
   if(el.selectedOptions.length&&[...el.options].some(o=>o.selected!==o.defaultSelected))return null
  }
  return [Math.round(scrollX),Math.round(scrollY)]
 }})
})()
