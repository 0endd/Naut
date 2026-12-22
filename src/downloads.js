const downloadsBtn=$('#downloadsBtn')
const DL_RING_CIRC=2*Math.PI*11.5
downloadsBtn.insertAdjacentHTML('beforeend','<svg class="dlRing" viewBox="0 0 28 28" aria-hidden="true"><circle class="ringTrack" cx="14" cy="14" r="11.5"/><circle class="ringFill" cx="14" cy="14" r="11.5"/></svg>')
downloadsBtn.onclick=toggleDownloads
function toggleDownloads(){
 const anchor=downloadsBtn.hidden?($('#toolMore').hidden?$('#toolbar [data-op="privacy"]'):$('#toolMore')):downloadsBtn
 const open=!!$('#downloadsMenu')
 closeMenu()
 closeQuickMenu()
 if(open||!state)return
 downloadsBtn.classList.remove('unread')
 showPopup(anchor,{downloads:true},0,true)
}
let dlRingPoll
function updateDownloadRing(rows){
 clearTimeout(dlRingPoll)
 const active=rows.filter(r=>r.status==='Downloading'||r.status==='Extracting')
 if(!active.length){
  downloadsBtn.classList.remove('downloading','indeterminate')
  downloadsBtn.style.removeProperty('--dl-offset')
  return
 }
 downloadsBtn.classList.add('downloading')
 const extracting=active.some(r=>r.status==='Extracting')
 const total=active.reduce((sum,r)=>sum+(r.total>0?r.total:0),0)
 const bytes=active.reduce((sum,r)=>sum+(r.total>0?Math.min(r.bytes,r.total):0),0)
 if(extracting||total<=0){
  downloadsBtn.classList.add('indeterminate')
  downloadsBtn.style.removeProperty('--dl-offset')
 }else{
  downloadsBtn.classList.remove('indeterminate')
  const pct=Math.max(0.03,Math.min(1,bytes/total))
  downloadsBtn.style.setProperty('--dl-offset',(DL_RING_CIRC*(1-pct)).toFixed(2))
 }
 if(!$('#downloadsMenu'))dlRingPoll=setTimeout(()=>send('downloadList'),500)
}
function downloadStarted(id=0,name='',total=0){
 if(typeof id==='string'){total=typeof name==='number'?name:0;name=id;id=0}
 if($('#downloadsMenu'))send('downloadList')
 else{
  downloadsBtn.classList.add('unread')
  if(id>0)send('downloadList')
 }
}
function downloadSize(n){
 if(n<1024)return Math.max(n,0)+' B'
 const i=Math.min(3,Math.floor(Math.log(n)/Math.log(1024)))
 return (n/1024**i).toFixed(1)+' '+['B','KB','MB','GB'][i]
}
function idmSize(mb){return mb>=1024?(mb/1024)+' GB':mb+' MB'}
function idmLimitLabel(mb){
 return mb===0?'Use IDM for all downloads':'Use IDM over '+idmSize(mb??500)
}
function fillDownloads(menu,place){
 menu.id='downloadsMenu'
 menu.setAttribute('aria-label','Downloads')
 menu.innerHTML='<div class="quickHeading downloadsHeader"><span>Downloads</span><button type="button" class="clearDownloads" hidden>Clear</button></div><div class="files"><div class="emptyMenu">No downloads in this window</div></div>'
 const clearBtn=menu.querySelector('.clearDownloads')
 clearBtn.title='Clear finished downloads from this list'
 clearBtn.onclick=()=>send('downloadList','clear')
 const idm=document.createElement('button')
 idm.className='idmSwitch'
 idm.setAttribute('role','menuitemcheckbox')
 idm.innerHTML=icon('download')+'<span class="idmLabel">Use IDM over 500 MB</span><i aria-hidden="true"></i>'
 idm.onclick=()=>send('quickToggle','idm')
 menu.refresh=s=>{
  const blocked=s.incognito||s.tabs[s.active].private
  const mb=s.prefs.idm_min_mb??500
  idm.querySelector('.idmLabel').textContent=idmLimitLabel(mb)
  idm.disabled=!!blocked||!s.idmAvailable||s.prefs.protect_downloads
  idm.title=blocked?'IDM is off in Incognito':s.prefs.protect_downloads?'Download protection keeps transfers in Naut.':!s.idmAvailable?'IDM not installed — using Naut downloads.':mb===0?'Send all web downloads to IDM.':'Send downloads over '+idmSize(mb)+' to IDM. Smaller files use Naut.'
  idm.setAttribute('aria-checked',String(!blocked&&!!s.idmEnabled))
 }
 menu.refresh(state)
 menu.querySelector('.files').before(idm)
 const folder=document.createElement('button')
 folder.setAttribute('role','menuitem')
 folder.className='openDownloads'
 folder.innerHTML=icon('folder')+'Open Downloads folder'
 folder.onclick=()=>{closeMenu();send('downloadsFolder')}
 menu.append(folder)
 const list=menu.querySelector('.files')
 let timer,layout=''
 list.onscroll=()=>{if(panels().length>1){trimMenus(1);updateHoles()}}
 menu.dispose=()=>clearTimeout(timer)
 menu.update=rows=>{
  clearTimeout(timer)
  clearBtn.hidden=!rows.some(r=>!['Downloading','Paused','Extracting'].includes(r.status))
  const key=rows.map(r=>r.id+':'+r.status+':'+r.resume+':'+r.pending).join(',')
  const changed=key!==layout
  if(changed){
   layout=key
   const focused=document.activeElement?.dataset.action
   if(menu.contains(panels()[1]?.anchor||null))trimMenus(1)
   list.replaceChildren()
   if(!rows.length){
    const empty=document.createElement('div')
    empty.className='emptyMenu'
    empty.textContent='No downloads in this window'
    list.append(empty)
   }
   for(const r of rows){
    const row=document.createElement('div')
    row.className='downloadItem'
    row.innerHTML='<div class="downloadInfo"><b dir="auto"></b><small></small><div class="progressTrack" hidden><div class="progressFill"></div></div></div>'
    const add=(cmd,symbol,name)=>{
     const b=document.createElement('button')
     b.title=name
     b.setAttribute('aria-label',name+' '+r.name)
     b.setAttribute('role','menuitem')
     b.dataset.action=cmd+':'+r.id
     b.innerHTML=icon(symbol)
     b.onclick=()=>{
      if(cmd!=='show')for(const sibling of row.querySelectorAll('button'))sibling.disabled=true
      send('downloadList',b.dataset.action)
     }
     row.append(b)
     return b
    }
    if(r.status==='Complete'||r.status==='Saved on disk'||r.status==='Extracted'||r.status==='Extract failed'){
     add('show','folder',r.status==='Extracted'?'Open extracted folder':'Show in folder')
     const del=add('delete','trash','Delete file')
     del.className='deleteBtn'
    }
    if(r.status==='Blocked'){
     const cfg=document.createElement('button')
     cfg.type='button'
     cfg.className='blockedSettings'
     cfg.textContent='Settings'
     cfg.title='Open Download settings'
     cfg.onclick=()=>{closeMenu();send('settingsSection','download')}
     row.append(cfg)
    }
    if(!r.pending&&r.status==='Downloading')add('pause','pause','Pause')
    if(!r.pending&&r.resume&&r.status!=='Downloading')add('resume','play','Resume')
    if(!r.pending&&(r.status==='Downloading'||r.status==='Paused'||((r.status==='Interrupted'||r.status==='Network error')&&r.resume))){
     const cancel=add('cancel','x','Cancel')
     cancel.className='cancelBtn'
     cancel.innerHTML=icon('x')+'<span>Cancel</span>'
    }
    row.tabIndex=0
    row.oncontextmenu=e=>{
     e.preventDefault()
     const box=smallMenu(row,0,row.getBoundingClientRect().top-5,212,'markMenu',menu)
     const action=(label,cmd)=>box.action(label,()=>{
      trimMenus(1);updateHoles()
      send('downloadList',cmd+':'+r.id)
     })
     action('Copy download link','copy')
     action('Copy file name','name')
     for(const btn of row.querySelectorAll('[data-action]'))action(btn.title,btn.dataset.action.split(':')[0])
     if(!r.resume&&!['Downloading','Paused','Extracting'].includes(r.status))action('Remove from list','forget')
     box.place()
     box.firstChild.focus({preventScroll:true})
    }
    list.append(row)
   }
   if(focused)menu.querySelector('[data-action="'+focused+'"]')?.focus({preventScroll:true})
  }
  rows.forEach((r,i)=>{
   const info=list.children[i].firstChild
   const name=info.querySelector('b')
   const meta=info.querySelector('small')
   const track=info.querySelector('.progressTrack')
   const fill=track.firstChild
   name.textContent=r.name||'Download'
   name.title=name.textContent
   const progress=r.status==='Downloading'||r.status==='Paused'||r.status==='Extracting'
   const label=r.pending||(r.status==='Downloading'&&r.total>0&&r.bytes>=r.total?'Finishing':r.status)
   if(r.status==='Extracting')meta.textContent='Extracting…'
   else if(r.status==='Blocked')meta.textContent='Blocked · Risky file type'
   else if(r.status==='Sent to IDM')meta.textContent='Sent to IDM'+(r.total>0?' · '+downloadSize(r.total):'')
   else meta.textContent=label+' · '+downloadSize(r.bytes)+(progress&&r.total>0?' / '+downloadSize(r.total):'')
   track.hidden=!progress
   if(progress){
    if(r.status==='Extracting'){
     track.dataset.indeterminate='true'
     fill.style.width=''
    }else if(r.total>0){
     track.dataset.indeterminate=''
     fill.style.width=Math.min(100,100*r.bytes/r.total).toFixed(1)+'%'
    }else if(r.status==='Downloading'){
     track.dataset.indeterminate='true'
     fill.style.width=''
    }else{
     track.dataset.indeterminate=''
     fill.style.width='0%'
    }
   }
  })
  if(changed)place()
  if(rows.some(r=>r.pending||r.status==='Downloading'||r.status==='Extracting')){
   timer=setTimeout(()=>send('downloadList'),400)
  }
 }
 send('downloadList')
}
function updateDownloads(rows){updateDownloadRing(rows);$('#downloadsMenu')?.update(rows)}
