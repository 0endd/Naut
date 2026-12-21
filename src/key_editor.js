
const shortcutDefinitions=[]/*KEY_DEFINITIONS*/
let recordingShortcut=null
function chordLabel(modifiers,key){
 const names={9:'Tab',33:'Page Up',34:'Page Down',35:'End',36:'Home',37:'Left',38:'Up',39:'Right',40:'Down',107:'Num +',109:'Num −',187:'+',188:',',189:'−',190:'.'}
 const label=names[key]||(key>=112&&key<=123?'F'+(key-111):key>=96&&key<=105?'Num '+(key-96):String.fromCharCode(key))
 return [...(modifiers&1?['Ctrl']:[]),...(modifiers&2?['Shift']:[]),...(modifiers&4?['Alt']:[]),label].join(' + ')
}
function updateShortcutEditor(prefs){
 for(const [id,,defaults] of shortcutDefinitions){
  const row=$('[data-shortcut="'+id+'"]')
  if(!row)continue
  const custom=prefs.key_bindings?.[id]
  row.querySelector('kbd').textContent=custom?chordLabel(custom.modifiers,custom.key):defaults.map(([mod,key])=>chordLabel(mod,key)).join(' / ')
  row.querySelector('[data-reset-bind]').disabled=!custom
 }
}
function finishRecording(){
 if(!recordingShortcut)return
 const {button}=recordingShortcut
 recordingShortcut=null
 button.textContent='Change'
 send('bindCapture','0')
}
function buildShortcutEditor(page){
 const group=document.createElement('div')
 group.className='group'
 group.innerHTML='<div class="row"><div><h3>Keyboard bindings</h3><p>Choose Change, then press a key combination. Escape cancels.</p><p id="shortcutMessage" role="status"></p></div><button class="outline" id="resetBindings">Restore all</button></div>'
 for(const [id,label] of shortcutDefinitions){
  const row=document.createElement('div')
  row.className='row'
  row.dataset.shortcut=id
  row.innerHTML='<div><h3></h3><kbd></kbd></div><div class="wallActions"><button type="button" class="outline">Change</button><button type="button" class="outline" data-reset-bind>Reset</button></div>'
  row.querySelector('h3').textContent=label
  const button=row.querySelector('button')
  button.setAttribute('aria-label','Change '+label)
  button.onclick=()=>{
   finishRecording()
   $('#shortcutMessage').textContent=''
   recordingShortcut={id,button}
   button.textContent='Press keys…'
   send('bindCapture','1')
  }
  button.onblur=()=>{if(recordingShortcut?.button===button)finishRecording()}
  row.querySelector('[data-reset-bind]').onclick=()=>{
   const key_bindings={...state.prefs.key_bindings}
   delete key_bindings[id]
   change('key_bindings',key_bindings)
  }
  group.append(row)
 }
 page.querySelector('h1').after(group)
 $('#resetBindings').onclick=()=>{finishRecording();change('key_bindings',{})}
}
document.addEventListener('keydown',e=>{
 if(!recordingShortcut)return
 e.preventDefault()
 e.stopImmediatePropagation()
 if(e.key==='Escape'){finishRecording();return}
 if(['Control','Alt','Shift','Meta'].includes(e.key))return
 const key=e.keyCode,modifiers=(e.ctrlKey?1:0)|(e.shiftKey?2:0)|(e.altKey?4:0)
 const modRequired=!(key>=112&&key<=123)
 const status=$('#shortcutMessage')
 if(e.metaKey||!key||(modRequired&&!(modifiers&5))||(e.altKey&&[9,115].includes(key))){
  status.textContent='Use Ctrl or Alt with a supported key, or a function key.'
  return
 }
 if(!([9,33,34,35,36,37,38,39,40,107,109,187,188,189,190].includes(key)||(key>=48&&key<=57)||(key>=65&&key<=90)||(key>=96&&key<=105)||(key>=112&&key<=123))){
  status.textContent='That key cannot be assigned.'
  return
 }
 const {id}=recordingShortcut
 const conflict=shortcutDefinitions.find(([action,,defaults])=>{
  if(action===id)return false
  const custom=state.prefs.key_bindings?.[action]
  return custom?custom.key===key&&custom.modifiers===modifiers:defaults.some(([m,k])=>m===modifiers&&k===key)
 })
 if(conflict){status.textContent='Already assigned to '+conflict[1]+'.';return}
 const key_bindings={...state.prefs.key_bindings,[id]:{key,modifiers}}
 finishRecording()
 status.textContent='Shortcut saved.'
 change('key_bindings',key_bindings)
},true)
