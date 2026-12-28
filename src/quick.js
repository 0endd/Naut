function quickLinks(p){
 return p.quick_links??[{name:'Vencord',url:'https://discord.com/channels/@me'},{name:'FMHY',url:'https://fmhy.net/'}]
}
function saveLinks(links){
 change('quick_links',links)
}
function validateQuickUrl(raw){
 const text=raw.trim()
 const url=new URL(text.includes('://')?text:'https://'+text)
 if(!['http:','https:'].includes(url.protocol)||url.username||url.password||url.href.length>2048)throw Error()
 return url.href
}
function closeQuickMenu(){
 const menu=$('#quickMenu')
 if(menu)menu.hidden=true
}
function closeQuickModal(){
 const modal=$('#quickModal')
 if(modal)modal.hidden=true
}
function openQuickModal(index){
 closeQuickMenu()
 const links=quickLinks(state.prefs)
 const link=links[index]
 const modal=$('#quickModal'),form=$('#homeQuickForm'),nameIn=$('#homeQuickName'),urlIn=$('#homeQuickUrl'),rem=$('#homeQuickRemove')
 $('#homeQuickTitle').textContent=link?'Edit shortcut':'Add shortcut'
 nameIn.value=link?.name||''
 urlIn.value=link?.url||''
 urlIn.setCustomValidity('')
 rem.hidden=!link
 rem.onclick=()=>{saveLinks(links.filter((_,j)=>j!==index));closeQuickModal();note('close')}
 form.onsubmit=e=>{
  e.preventDefault()
  const name=nameIn.value.trim()
  let href
  try{href=validateQuickUrl(urlIn.value)}catch{
   urlIn.setCustomValidity('Enter a web address without account details.')
   urlIn.reportValidity()
   return
  }
  if(!name){nameIn.focus();return}
  const updated=links.slice()
  updated[index]={name,url:href}
  saveLinks(updated)
  closeQuickModal()
  note('bookmark')
 }
 modal.hidden=false
 nameIn.focus()
 nameIn.select()
}
function openQuickMenu(e,index){
 e.preventDefault()
 e.stopPropagation()
 closeQuickModal()
 const links=quickLinks(state.prefs)
 const menu=$('#quickMenu')
 menu.replaceChildren()
 const edit=document.createElement('button')
 edit.setAttribute('role','menuitem')
 edit.innerHTML=icon('pencil')+'Edit shortcut'
 edit.onclick=()=>openQuickModal(index)
 const del=document.createElement('button')
 del.className='danger'
 del.setAttribute('role','menuitem')
 del.innerHTML=icon('x')+'Remove shortcut'
 del.onclick=()=>{closeQuickMenu();saveLinks(links.filter((_,j)=>j!==index));note('close')}
 menu.append(edit,del)
 menu.hidden=false
 const x=Math.min(e.clientX,Math.max(8,innerWidth-menu.offsetWidth-8))
 const y=Math.min(e.clientY,Math.max(8,innerHeight-menu.offsetHeight-8))
 menu.style.left=x+'px'
 menu.style.top=y+'px'
}
function editLink(index){
 showGroup(groups.findIndex(g=>g[1]==='palette'))
 const links=quickLinks(state.prefs)
 const link=links[index]
 const form=$('#quickForm')
 form.hidden=false
 $('#quickName').value=link?.name||''
 $('#quickUrl').value=link?.url||''
 $('#quickRemove').hidden=!link
 $('#quickRemove').onclick=()=>{saveLinks(links.filter((_,j)=>j!==index));form.hidden=true}
 $('#quickUrl').setCustomValidity('')
 form.onsubmit=e=>{
  e.preventDefault()
  const name=$('#quickName').value.trim()
  let href
  try{href=validateQuickUrl($('#quickUrl').value)}catch{
   $('#quickUrl').setCustomValidity('Enter a web address without account details.')
   $('#quickUrl').reportValidity()
   return
  }
  if(!name){$('#quickName').focus();return}
  const updated=links.slice()
  updated[index]={name,url:href}
  saveLinks(updated)
  form.hidden=true
 }
 form.scrollIntoView({block:'nearest'})
 $('#quickName').focus()
 $('#quickName').select()
}
function buildQuickEditor(){
 const block=document.createElement('div')
 block.id='siteLinkEditor'
 block.innerHTML='<div id="quickList"></div><div class="linkTools"><button class="outline" id="quickAdd">Add shortcut</button><button id="quickReset">Restore defaults</button></div><form id="quickForm" hidden><input id="quickName" aria-label="Shortcut name" placeholder="Name" maxlength="32" required><input id="quickUrl" aria-label="Shortcut address" placeholder="example.org" maxlength="2048" required><div class="linkTools"><button type="button" id="quickRemove">Remove</button><button type="button" id="quickCancel">Cancel</button><button class="outline primary">Save</button></div></form>'
 $('[data-pref=shortcuts]').closest('.row').after(block)
 $('#quickUrl').oninput=e=>e.target.setCustomValidity('')
 $('#quickCancel').onclick=()=>$('#quickForm').hidden=true
 $('#quickAdd').onclick=()=>editLink(quickLinks(state.prefs).length)
 $('#quickReset').onclick=()=>{saveLinks(null);$('#quickForm').hidden=true}
}
function buildQuick(){
 $('#homeQuickUrl').oninput=e=>e.target.setCustomValidity('')
 $('#homeQuickCancel').onclick=closeQuickModal
 $('#quickModal').onmousedown=e=>{if(e.target===$('#quickModal'))closeQuickModal()}
 document.addEventListener('pointerdown',e=>{if(!e.target.closest('#quickMenu'))closeQuickMenu()},true)
 document.addEventListener('keydown',e=>{
  if(e.key==='Escape'&&(!$('#quickMenu').hidden||!$('#quickModal').hidden)){
   closeQuickMenu();closeQuickModal();e.stopImmediatePropagation();e.preventDefault()
  }
 },true)
 window.addEventListener('blur',closeQuickMenu)
 window.addEventListener('resize',closeQuickMenu)
}
let homeLinksKey,editLinksKey
function refreshLinks(s){
 const key=JSON.stringify(s.prefs.quick_links??null)
 const home=(homeLinksKey!==undefined||!$('#home').hidden)&&homeLinksKey!==key
 const editor=settingsBuilt&&editLinksKey!==key
 if(!home&&!editor)return
 closeQuickMenu()
 const links=quickLinks(s.prefs)
 if(editor){
  editLinksKey=key
  $('#quickList').replaceChildren()
  $('#quickAdd').disabled=links.length>=10
  $('#quickReset').disabled=!s.prefs.quick_links
  links.forEach(({name,url},i)=>{
   const row=document.createElement('button')
   row.title=url;row.innerHTML=icon('pencil');row.append(document.createTextNode(name))
   row.onclick=()=>editLink(i)
   $('#quickList').append(row)
  })
 }
 if(!home)return
 homeLinksKey=key
 $('#quick').replaceChildren()
 links.forEach(({name,url},i)=>{
  const b=document.createElement('button')
  b.className='shortcut';b.title=url+' · Right-click to edit or remove'
  const tile=document.createElement('span')
  tile.className='tile'
  const domain=new URL(url).hostname.replace(/^www\./,'')
  const match=quick.find(([,host])=>domain===host.replace(/^www\./,''))
  if(domain==='discord.com'||domain==='fmhy.net'){
   const img=new Image()
   img.alt='';img.draggable=false;img.className='bundledIcon'
   img.src=domain==='discord.com'?'data:image/svg+xml;base64,/*DISCORD_TILE*/':'data:image/png;base64,/*FMHY_TILE*/'
   tile.append(img)
  }else if(domain==='open.spotify.com'||domain==='spotify.com'){
   tile.innerHTML='<svg viewBox="0 0 32 32" aria-hidden="true"><circle cx="16" cy="16" r="16" fill="#1ed760"/><g fill="none" stroke="#090909" stroke-linecap="round"><path stroke-width="2.9" d="M6 11Q16 7.5 26 12.7"/><path stroke-width="2.4" d="M7.5 16Q16 13 24.4 17.6"/><path stroke-width="2" d="M9 20.7Q16 18.5 22.5 22"/></g></svg>'
  }else if(match)tile.innerHTML='<svg viewBox="0 0 24 24">'+match[2]+'</svg>'
  else tile.append(siteIcon(url))
  const label=document.createElement('span');label.textContent=name
  b.append(tile,label)
  b.onclick=()=>{closeQuickMenu();note('tap');send('go',url)}
  b.oncontextmenu=e=>openQuickMenu(e,i)
  $('#quick').append(b)
 })
 if(links.length<10){
  const add=document.createElement('button')
  add.className='shortcut addShortcut';add.title='Add shortcut'
  const tile=document.createElement('span')
  tile.className='tile';tile.innerHTML=icon('plus')
  const label=document.createElement('span');label.textContent='Add shortcut'
  add.append(tile,label)
  add.onclick=()=>{note('tap');openQuickModal(links.length)}
  $('#quick').append(add)
 }
}
function syncQuick(s){
 if($('#home').hidden){closeQuickMenu();closeQuickModal()}
 refreshLinks(s)
}
function wheelVolume(e){
 const slot=e.target.closest('.slot')
 if(e.ctrlKey||e.altKey||!e.deltaY)return
 if(!slot||e.shiftKey){$('#tabs').scrollLeft+=e.deltaY;return}
 e.preventDefault()
 const t=state.tabs.find(t=>String(t.id)===slot.dataset.id)
 if(!t||t.url===settingsUrl)return
 const now=performance.now()
 if(now-(slot.wheelTime||-500)>220)slot.wheelPixels=0
 slot.wheelTime=now
 slot.wheelPixels=(slot.wheelPixels||0)+e.deltaY*(e.deltaMode?40:1)
 if(Math.abs(slot.wheelPixels)<24)return
 const delta=slot.wheelPixels<0?5:-5
 slot.wheelPixels=0
 const level=Math.max(0,Math.min(100,(slot.level??t.volume??100)+delta))
 slot.level=level
 if(!slot.pendingVolume){
  slot.pendingVolume=true
  // The timer covers hidden or occluded WebViews where RAF may pause.
  const flush=()=>{
   if(!slot.pendingVolume)return
   slot.pendingVolume=false
   clearTimeout(slot.volumeTimeout)
   cancelAnimationFrame(slot.volumeFrame)
   const target=state.tabs.find(tab=>tab.id===t.id)
   if(!target)return
   target.volume=slot.level
   send('volume',JSON.stringify([t.id,slot.level,t.url]))
  }
  slot.volumeFrame=requestAnimationFrame(flush)
  slot.volumeTimeout=setTimeout(flush,35)
 }
 let meter=slot.querySelector('.level')
 if(!meter){
  meter=document.createElement('div');meter.className='level'
  meter.innerHTML='<span></span><b></b><output></output>'
  slot.append(meter)
 }
 if(!meter.dataset.icon||meter.dataset.icon!==(level?'sound':'quiet')){
  meter.dataset.icon=level?'sound':'quiet'
  meter.querySelector('span').innerHTML=icon(meter.dataset.icon)
 }
 meter.querySelector('output').textContent=level+'%'
 meter.style.setProperty('--level',level+'%')
 meter.style.setProperty('--fraction',level/100)
 meter.classList.add('show')
 clearTimeout(slot.hideLevel)
 slot.hideLevel=setTimeout(()=>{meter.classList.remove('show');delete slot.level},940)
}
