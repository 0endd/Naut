let installingId=null
const storeButton=$('#storeAdd')
function storeProgress(id){
 installingId=id
 updateStore(state)
}
function updateStore(s){
 const tab=s.tabs[s.active]
 const id=!s.incognito&&!tab.private&&/^https:\/\/chromewebstore\.google\.com\/detail\/(?:[^/?#]+\/)?([a-p]{32})\/*(?:[?#]|$)/.exec(tab.url)?.[1]
 const risk=$('#storeRisk')
 storeButton.hidden=!id
 if(!id){risk.hidden=true;storeButton.onclick=null;return}
 const installed=s.extensions?.find(ext=>ext.runtime_id===id)
 const open=installed&&s.extensionPanel===installed.id
 let label='Add to Naut',op='storeInstall',arg=id
 if(installed){
  arg=installed.id
  if(!installed.enabled){label='Enable';op='extToggle';arg=JSON.stringify([installed.id,true])}
  else if(installed.action){label=open?'Close panel':'Open panel';op='extAction'}
  else if(installed.options){label='Options';op='extOptions'}
  else{label='Installed';op=null}
 }else if(installingId){
  label=installingId===id?'Installing...':'Install in progress'
  op=null
 }
 risk.hidden=!!installed||!!installingId
 storeButton.disabled=!op
 storeButton.textContent=label
 storeButton.title=op==='storeInstall'?'Install and enable immediately. Extensions can read and change site data. Only add extensions you trust.':label
 storeButton.onclick=e=>{
  if(!e.isTrusted||!op||storeButton.disabled)return
  closeMenu()
  send(op,arg)
 }
}
const extensionsBtn=$('#extensionsBtn')
$('#closeExtension').onclick=()=>{if(state.extensionPanel)send('extAction',state.extensionPanel)}
extensionsBtn.onclick=()=>{
 const open=menuAnchor===extensionsBtn
 closeMenu()
 if(!open&&state)showPopup(extensionsBtn.hidden?$('#toolMore'):extensionsBtn,{extensions:true},0,true)
}
function fillExtensions(box){
 box.id='extensionsMenu'
 box.setAttribute('aria-label','Extensions')
 box.innerHTML='<div class="quickHeading">Extensions</div>'
 const sendAndClose=(op,arg='')=>{closeMenu();send(op,arg)}
 const action=(parent,label,glyph,callback)=>{
  const btn=document.createElement('button')
  btn.type='button'
  btn.setAttribute('role','menuitem')
  btn.innerHTML=icon(glyph)+'<span></span>'
  btn.lastChild.textContent=label
  btn.onclick=callback
  parent.append(btn)
  return btn
 }
 const message=text=>{
  const el=document.createElement('div')
  el.className='emptyMenu'
  el.textContent=text
  box.append(el)
 }
 const addToggle=(row,name,enabled,change)=>{
  const toggle=document.createElement('button')
  toggle.className='switch'+(enabled?' checked':'')
  toggle.setAttribute('role','menuitemcheckbox')
  toggle.setAttribute('aria-checked',String(!!enabled))
  toggle.setAttribute('aria-label','Enable '+name)
  toggle.onclick=change
  row.append(toggle)
 }
 const blocker=document.createElement('div')
 blocker.className='extRow'
 box.append(blocker)
 const ubo=action(blocker,'uBlock Origin','shield',()=>sendAndClose('settingsSection','puzzle'))
 ubo.title='Manage uBlock Origin in Extensions'
 const hint=document.createElement('small')
 hint.textContent='Built in · Reload tabs after changes'
 ubo.lastChild.append(hint)
 addToggle(blocker,'uBlock Origin',state.ubo,()=>sendAndClose('quickToggle','ublock'))
 const privateTab=state.incognito||state.tabs[state.active].private
 if(privateTab){
  message('Custom extensions are off in Incognito.')
  return
 }
 const items=state.extensions||[]
 for(const ext of items){
  const row=document.createElement('div')
  row.className='extRow'
  box.append(row)
  const ready=ext.enabled&&ext.runtime_id
  const opened=state.extensionPanel===ext.id
  const op=ext.action?'extAction':ext.options?'extOptions':null
  const main=action(row,ext.name,opened?'x':'puzzle',()=>sendAndClose(op,ext.id))
  main.title=ext.name
  main.disabled=!ready||!op
  const desc=document.createElement('small')
  desc.textContent=!ext.enabled?'Off':!ready?'Failed to load':opened?'Close panel':ext.action?'Open panel':ext.options?'Open options':'Active on supported sites'
  main.lastChild.append(desc)
  addToggle(row,ext.name,ext.enabled,()=>sendAndClose('extToggle',JSON.stringify([ext.id,!ext.enabled])))
 }
 if(!$('#storeAdd').hidden){
  if(!$('#storeRisk').hidden)message('Installs immediately with access to site data.')
  const install=action(box,storeButton.textContent,'download',e=>storeButton.onclick?.(e))
  install.title=storeButton.title
  install.disabled=storeButton.disabled
 }
 action(box,'Chrome Web Store','search',()=>sendAndClose('open','https://chromewebstore.google.com/category/extensions')).className='extStore'
 action(box,'Manage extensions','gear',()=>sendAndClose('settingsSection','puzzle'))
}
