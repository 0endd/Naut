// Keep a conservative record of edits without collecting field values.
(()=>{
 if(window!==window.top)return
 let interacted=false
 // A feed can remove entire comment editors as it scrolls. Don't retain
 // a detached editor and all its descendants for the lifetime of the tab.
 const seenEditors=new WeakSet(),editedEditables=new Set()
 const navKeys=new Set(['ArrowUp','ArrowDown','ArrowLeft','ArrowRight','PageUp','PageDown','Home','End',' ','Shift','Control','Alt','Meta','Escape'])
 const editable=el=>el instanceof Element&&(el.matches('input,textarea,select')||el.isContentEditable)
 // Compare against browser defaults at discard time. Do not cache field
 // values. A search field or combobox can contain an unsent draft too.
 function changedFields(){
  for(const el of document.querySelectorAll('input')){
   if(el.type==='checkbox'||el.type==='radio'){
    if(el.indeterminate||el.checked!==el.defaultChecked)return true
   }else if(el.type==='file'){
    if(el.files?.length)return true
   }else if(el.value!==el.defaultValue)return true
  }
  for(const el of document.querySelectorAll('select')){
   if(el.multiple){
    for(const o of el.options)if(o.selected!==o.defaultSelected)return true
   }else{
    // Without an explicit default, single-line selects pick the first
    // enabled option. The user can also clear the selection entirely.
    let first=-1,lastDefault=-1
    for(const o of el.options){
     if(o.defaultSelected)lastDefault=o.index
     if(first<0&&el.size<=1&&!o.matches(':disabled'))first=o.index
    }
    if(el.selectedIndex!==(lastDefault<0?first:lastDefault))return true
   }
  }
  return false
 }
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
  if(changedFields())return null
  return [Math.round(scrollX),Math.round(scrollY)]
 }})
 // Run once at the sleep deadline. A silent, paused player can still be
 // controlled via the Windows media session or a Bluetooth headset.
 Object.defineProperty(document,Symbol.for('naut.checkIdle'),{value:checkMedia=>{
  if(checkMedia){
   const session=navigator.mediaSession
   if(session?.playbackState==='playing'||session?.playbackState==='paused')return true
   for(const m of document.querySelectorAll('audio,video')){
    if(!m.ended&&(!m.paused||(m.currentTime>0&&(m.tagName==='AUDIO'||session?.metadata))))return true
   }
  }
  const s=document[Symbol.for('naut.idlePage')]()
  if(s)return [1,...s]
  const d=document[Symbol.for('naut.discardSafe')]()
  return d?[0,...d]:null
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
  if(changedFields())return null
  for(const el of document.querySelectorAll('textarea')){
   if(el.value!==el.defaultValue)return null
  }
  return [Math.round(scrollX),Math.round(scrollY)]
 }})
})()
