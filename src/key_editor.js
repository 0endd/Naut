// The Rust build generates the rows and default labels. At runtime only
// changed bindings need DOM edits, including restoring the original label.
let recordingShortcut=null,bindingTicket=0,shownBindings={}
const bindingRows=new Map()
function updateShortcutEditor(prefs){
 const labels=menuPlan(prefs).shortcuts
 if(labels===shownBindings)return
 for(const id of new Set([...Object.keys(shownBindings),...Object.keys(labels)])){
  const row=bindingRows.get(id)
  if(!row||labels[id]===shownBindings[id])continue
  row.key.textContent=labels[id]??row.original
  row.reset.disabled=!labels[id]
 }
 shownBindings=labels
}
function finishRecording(){
 if(!recordingShortcut)return
 const {button}=recordingShortcut
 recordingShortcut=null
 button.textContent='Change'
 send('bindCapture','0')
}
function buildShortcutEditor(page){
 for(const row of page.querySelectorAll('[data-shortcut]')){
  const id=row.dataset.shortcut,key=row.querySelector('kbd'),reset=row.querySelector('[data-reset-bind]')
  bindingRows.set(id,{key,reset,original:key.textContent})
 }
 page.addEventListener('click',e=>{
  const button=e.target.closest('button'),row=button?.closest('[data-shortcut]')
  if(!row)return
  const id=row.dataset.shortcut
  if(button.hasAttribute('data-reset-bind')){
   const key_bindings={...state.prefs.key_bindings}
   delete key_bindings[id]
   change('key_bindings',key_bindings)
   return
  }
  finishRecording()
  $('#shortcutMessage').textContent=''
  recordingShortcut={id,button}
  button.textContent='Press keys…'
  send('bindCapture','1')
 })
 page.addEventListener('focusout',e=>{if(recordingShortcut?.button===e.target)finishRecording()})
 $('#resetBindings').onclick=()=>{finishRecording();change('key_bindings',{})}
}
function checkedBinding(ticket,reason){
 if(recordingShortcut?.ticket!==ticket)return
 const status=$('#shortcutMessage')
 if(reason){status.textContent=reason;return}
 const {id,chord}=recordingShortcut
 finishRecording()
 status.textContent='Shortcut saved.'
 change('key_bindings',{...state.prefs.key_bindings,[id]:chord})
}
document.addEventListener('keydown',e=>{
 if(!recordingShortcut)return
 e.preventDefault()
 e.stopImmediatePropagation()
 if(e.key==='Escape'){finishRecording();return}
 if(['Control','Alt','Shift','Meta'].includes(e.key)||e.repeat)return
 const key=e.keyCode,modifiers=(e.ctrlKey?1:0)|(e.shiftKey?2:0)|(e.altKey?4:0)|(e.metaKey?8:0)
 recordingShortcut.ticket=++bindingTicket
 recordingShortcut.chord={key,modifiers}
 send('checkBinding',JSON.stringify([bindingTicket,recordingShortcut.id,recordingShortcut.chord]))
},true)
