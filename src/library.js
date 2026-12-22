const categories=['marks','history','tabs']
const importCategories=['marks','history','tabs','cookies','logins']
const importLabels=['Bookmarks','History','Saved tabs','Cookies & sessions','Saved logins']
let category='marks',pageNo=0,queryText='',previewId='',clearTimer,detectedProfiles=[]
function importPage(page){
 page.insertAdjacentHTML('beforeend',
  '<div class="importNotice" id="importNotice">'+
   '<b>Import from your browsers</b>'+
   '<p>Each profile lists the data Naut can import. Chrome, Edge, Brave and other browsers can share bookmarks, history and saved tabs even when Windows protects their cookies and logins.</p>'+
  '</div>'+
  '<div class="group" id="profileList">'+
   '<div class="row"><div><h3>Quick import (2 clicks)</h3><p>Check the browser(s) you want — check multiple to stack them together — then click <b>Import selected</b>.</p></div>'+
   '<div class="linkTools"><button class="outline" id="selectAllProfiles" hidden>Select all</button><button class="outline" id="scanProfiles">Refresh</button><button class="outline" id="customScan">Scan folder</button></div></div>'+
   '<div id="profileRows" hidden></div>'+
   '<div class="quickCats" id="quickCats" hidden>'+
    importCategories.map((k,i)=>'<label><input type="checkbox" id="qcat-'+k+'" checked> '+importLabels[i]+'</label>').join('')+
   '</div>'+
   '<div class="row" id="profileChoice" hidden><span id="profileSummary" role="status"></span><div class="linkTools"><button class="outline primary" id="quickImportBtn">Import selected</button></div></div>'+
   '<p id="profileEmpty" role="status">Looking for supported browsers on this PC\u2026</p>'+
  '</div>'+
  '<div id="pending" class="group" hidden>'+
   '<div class="row"><div><h3 id="progress"></h3><p id="storage" hidden></p><div id="importNotes" hidden></div></div></div>'+
   '<div id="appBoundBox" hidden><div><h3>Chrome / Edge / Brave logins are locked by Windows</h3><p>Export cookies in that browser using <b>Get cookies.txt LOCALLY</b> (Export All Cookies) or <b>Cookie-Editor</b> (Export \u2192 JSON), then paste or pick the file below.</p></div><div class="linkTools"><button class="outline primary" id="openPasteFromPending">Paste cookies</button></div></div>'+
   '<div class="row" id="primaryPassRow" hidden><input type="password" id="primaryPass" placeholder="Enter Firefox / LibreWolf primary password" autocomplete="off"><button class="outline primary" id="unlockPrimary">Unlock &amp; import</button></div>'+
   '<div class="row" id="options" hidden></div>'+
   '<div class="row" id="confirm" hidden><div class="linkTools"><button class="outline" id="stackFolder">Add another folder…</button><button class="outline" id="stackFile">Add another file…</button></div><div class="linkTools"><button class="outline" data-op="cancel_import">Cancel</button><button class="outline primary" id="keep">Import selected</button></div></div>'+
  '</div>'+
  '<h2 class="sectionHeading">Import from file or paste (Chrome / Edge / Brave)</h2>'+
  '<div class="group">'+
   '<div class="row"><div><h3>Manual file or cookie paste</h3><p>Import exported <code>cookies.txt</code>, Cookie-Editor JSON, bookmarks HTML/JSON, Firefox backups, or password CSVs (Chrome, Edge, Brave, Firefox, Bitwarden, 1Password).</p></div><div class="linkTools"><button class="outline" id="togglePasteCookies">Paste cookies…</button><button class="outline" id="file">Choose file…</button><button class="outline" id="folder">Choose folder…</button><button class="outline" id="loginImport">Password CSV…</button></div></div>'+
   '<div id="pasteCookieBox" hidden><textarea id="pasteCookieText" rows="5" placeholder="Paste Cookie-Editor JSON ([{&quot;domain&quot;:&quot;.youtube.com&quot;,...}]) or Netscape cookies.txt here…"></textarea><div class="linkTools"><button class="outline" id="cancelPasteCookies">Cancel</button><button class="outline primary" id="stagePasteCookies">Import cookies</button></div></div>'+
   '<div class="row" id="exportRow" hidden><div><h3>Detected password exports</h3><p id="exportNote"></p></div><div class="linkTools"><select id="loginExport" aria-label="Password export"></select><button id="useExport" class="outline primary">Import logins</button></div></div>'+
   '<p id="exportHelp"></p>'+
  '</div>'+
  '<h2 class="sectionHeading">Saved logins &amp; local library</h2>'+
  '<div class="group">'+
   '<div class="row"><div><h3><span id="loginSource">Saved logins</span></h3><p>Reveals one matching login for 20 seconds. Avoid showing passwords while sharing your screen.</p></div><div class="linkTools"><select id="savedLoginSite" aria-label="Saved login site" hidden></select><button class="outline" id="showLogin">Show login</button></div></div>'+
   '<div id="account" hidden><h3 id="loginSite"></h3><label>Username<input readonly autocomplete="off" id="loginName"></label><label>Password<input readonly autocomplete="off" id="loginSecret"></label><div class="linkTools"><button id="nextLogin" class="outline"></button><button id="hideLogin" class="outline">Hide</button></div></div>'+
   '<div class="row"><div><h3>Local library</h3><p id="counts"></p><p role="status" id="loginStatus"></p></div><div class="linkTools"><button class="outline" data-op="library">Open library</button><button id="erase" class="outline">Clear history &amp; tabs</button><button class="outline" id="clearLogins">Remove all logins</button></div></div>'+
  '</div>')
 $('#scanProfiles').onclick=detectProfiles
 $('#customScan').onclick=()=>send('detectProfiles','custom')
 $('#selectAllProfiles').onclick=()=>{
  const boxes=[...all('#profileRows input[type=checkbox]:enabled')]
  const allOn=boxes.length&&boxes.every(b=>b.checked)
  boxes.forEach(b=>b.checked=!allOn)
  syncProfileSelection()
 }
 const quickSel=()=>importCategories.map(k=>$('#qcat-'+k).matches(':checked:enabled'))
 for(const k of importCategories)$('#qcat-'+k).onchange=syncProfileSelection
 $('#quickImportBtn').onclick=()=>{
  hideAccount()
  const chosen=[...all('#profileRows input[type=checkbox]:checked:enabled')].map(b=>Number(b.value))
  const selection=quickSel()
  if(!chosen.length||!selection.some(Boolean))return
  previewId=''
  send('quickImport',JSON.stringify({indices:chosen,selection}))
 }
 $('#folder').onclick=()=>{previewId='';send('pick','folder')}
 $('#file').onclick=()=>{previewId='';send('pick','file')}
 $('#stackFolder').onclick=()=>{previewId='';send('pick','add_folder')}
 $('#stackFile').onclick=()=>{previewId='';send('pick','add_file')}
 const openPaste=()=>{
  $('#pasteCookieBox').hidden=false
  $('#pasteCookieText').focus()
  $('#pasteCookieBox').scrollIntoView({block:'nearest',behavior:'smooth'})
 }
 $('#togglePasteCookies').onclick=()=>{
  if($('#pasteCookieBox').hidden)openPaste()
  else $('#pasteCookieBox').hidden=true
 }
 $('#openPasteFromPending').onclick=openPaste
 $('#cancelPasteCookies').onclick=()=>{$('#pasteCookieText').value='';$('#pasteCookieBox').hidden=true}
 $('#stagePasteCookies').onclick=()=>{
  const raw=$('#pasteCookieText').value.trim()
  if(!raw)return
  previewId=''
  send('pasteCookies',raw)
  $('#pasteCookieText').value=''
  $('#pasteCookieBox').hidden=true
 }
 $('#unlockPrimary').onclick=()=>{
  const pw=$('#primaryPass').value
  $('#primaryPass').value=''
  previewId=''
  send('pick','unlock:'+pw)
 }
 $('#primaryPass').onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();$('#unlockPrimary').click()}}
 $('#loginImport').onclick=()=>{hideAccount();send('loginImport')}
 $('#showLogin').onclick=()=>{
  hideAccount()
  const picked=$('#savedLoginSite')
  if(picked&&!picked.hidden&&picked.value)send('showLogin',JSON.stringify([picked.value,0]))
  else send('showLogin',0)
 }
 $('#hideLogin').onclick=hideAccount
 $('#clearLogins').onclick=e=>{
  hideAccount()
  const b=e.currentTarget
  if(b.textContent==='Confirm removal'){send('clearLogins');b.textContent='Remove all logins'}
  else{b.textContent='Confirm removal';setTimeout(()=>b.textContent='Remove all logins',3500)}
 }
 $('#erase').onclick=e=>{
  if(e.target.textContent==='Confirm'){send('clear_imported');e.target.textContent='Clear history & tabs';clearTimeout(clearTimer)}
  else{e.target.textContent='Confirm';clearTimer=setTimeout(()=>e.target.textContent='Clear history & tabs',3500)}
 }
 $('#keep').onclick=()=>send('import',JSON.stringify(importCategories.map(k=>!!$('#check-'+k)?.checked)))
}
function syncProfileSelection(){
 const boxes=[...all('#profileRows input[type=checkbox]:enabled')]
 const checked=boxes.filter(b=>b.checked)
 const protectedOnly=checked.length>0&&checked.every(b=>detectedProfiles[+b.value].protected)
 for(const key of ['cookies','logins'])$('#qcat-'+key).disabled=protectedOnly
 const anyCat=importCategories.some(k=>$('#qcat-'+k).matches(':checked:enabled'))
 $('#quickImportBtn').disabled=!checked.length||!anyCat
 $('#quickImportBtn').textContent=checked.length>1?'Import '+checked.length+' browsers':'Import selected'
 const btn=$('#selectAllProfiles')
 if(btn){
  btn.hidden=boxes.length<2
  btn.textContent=boxes.length&&checked.length===boxes.length?'Clear selection':'Select all'
 }
 $('#profileSummary').textContent=checked.length
  ?(checked.length===1?'1 browser ready — imports stack onto your existing Naut data.':checked.length+' browsers selected — all data will be stacked together.')
  :'Check one or more supported browsers above, or use Scan folder / manual import below.'
}
function detectProfiles(){
 if($('#scanProfiles').disabled)return
 scanningProfiles()
 send('detectProfiles')
}
function scanningProfiles(){
 hideAccount()
 $('#exportRow').hidden=true
 $('#loginExport').replaceChildren()
 $('#exportHelp').textContent=''
 $('#scanProfiles').disabled=$('#customScan').disabled=true
 $('#selectAllProfiles').hidden=true
 $('#profileRows').hidden=true
 $('#quickCats').hidden=true
 $('#profileChoice').hidden=true
 $('#profileEmpty').hidden=false
 $('#profileEmpty').textContent='Looking for supported browsers on this PC\u2026'
}
function setLoginSites(sites=[]){
 const sel=$('#savedLoginSite')
 if(!sel)return
 const prev=sel.value
 sel.replaceChildren()
 if(sites.length){
  sel.add(new Option('Current / previous tab',''))
  for(const site of sites)sel.add(new Option(site.replace(/^https?:\/\//,''),site,false,site===prev))
  sel.hidden=false
 }else{
  sel.hidden=true
 }
 updateShowLoginButton()
}
function updateShowLoginButton(){
 const sel=$('#savedLoginSite'),btn=$('#showLogin')
 if(!btn)return
 const hasPick=sel&&!sel.hidden&&!!sel.value
 btn.disabled=!hasPick&&!state?.loginOrigin
}
function showProfiles(profiles,exports=[],scanId=0,loginSites){
 if(Array.isArray(loginSites))setLoginSites(loginSites)
 detectedProfiles=profiles||[]
 const choices=$('#loginExport')
 choices.replaceChildren()
 $('#exportRow').hidden=!exports.length
 if(exports.length){
  $('#exportNote').textContent='Found in Downloads, Desktop or Documents. Delete readable CSV files after importing.'
  for(const [i,file] of exports.entries()){
   const when=new Date(file.modified*1000).toLocaleString()
   const label=file.name+' / '+file.folder+' / '+when
   choices.add(new Option(label,String(i)))
  }
  const detail=()=>{
   choices.title=choices.selectedOptions[0]?.textContent||''
   $('#exportHelp').textContent=choices.title
  }
  choices.onchange=detail
  detail()
  $('#useExport').onclick=()=>{
   if(choices.selectedIndex<0||$('#exportRow').hidden)return
   hideAccount()
   send('loginImport',JSON.stringify([scanId,choices.selectedIndex]))
  }
 }else{
  $('#exportHelp').textContent=''
 }

 $('#scanProfiles').disabled=$('#customScan').disabled=false
 const list=$('#profileRows')
 const prevChecked=new Set([...all('#profileRows input[type=checkbox]:checked')].map(b=>b.dataset.label))
 list.replaceChildren()
 if(!detectedProfiles.length){
  list.hidden=true
  $('#selectAllProfiles').hidden=true
  $('#quickCats').hidden=true
  $('#profileChoice').hidden=true
  $('#profileEmpty').hidden=false
  $('#profileEmpty').textContent='No browser profiles found. Use Scan folder for a portable or custom installation, or choose an exported file below.'
  return
 }
 $('#profileEmpty').hidden=true
 list.hidden=false
 $('#quickCats').hidden=false
 $('#profileChoice').hidden=false
 const first=detectedProfiles.findIndex(p=>!p.protected||p.data?.length)
 detectedProfiles.forEach((p,i)=>{
  const label=p.browser+' \u00b7 '+p.name
  const row=document.createElement('label')
  row.className='profileRow'
  const cb=document.createElement('input')
  cb.type='checkbox'
  cb.value=String(i)
  cb.dataset.label=label
  cb.disabled=!!p.protected&&!p.data?.length
  cb.checked=!cb.disabled&&(prevChecked.size?prevChecked.has(label):i===first)
  cb.onchange=syncProfileSelection
  const info=document.createElement('span')
  info.className='profileInfo'
  const title=document.createElement('b')
  title.textContent=label
  const meta=document.createElement('small')
  const items=[...(p.data||[])]
  if(p.cookies&&!items.includes('Cookies'))items.push('Cookies')
  if(p.logins&&!items.includes('Logins'))items.push('Logins')
  if(p.protected)items.push('Windows protects cookies and logins')
  meta.textContent=items.length?items.join(' \u00b7 '):'Profile folder'
  info.append(title,meta)
  row.append(cb,info)
  list.append(row)
 })
 syncProfileSelection()
}
let loginTimer
function hideAccount(){
 clearTimeout(loginTimer)
 if(!$('#account'))return
 $('#account').hidden=true
 $('#loginSite').textContent=$('#loginName').value=$('#loginSecret').value=''
 $('#nextLogin').onclick=null
}
function loginStatus(msg){
 hideAccount()
 $('#loginStatus').textContent=msg
}
function showAccount(entry,index,count){
 if($('#settings').hidden||$('#account').closest('section').hidden)return
 loginStatus('')
 $('#loginName').value=entry.username
 $('#loginSecret').value=entry.password
 $('#loginSite').textContent=entry.site
 $('#nextLogin').hidden=count<=1
 $('#nextLogin').textContent='Next account ('+(index+1)+' of '+count+')'
 $('#nextLogin').onclick=()=>{
  hideAccount()
  const picked=$('#savedLoginSite')
  if(picked&&!picked.hidden&&picked.value)send('showLogin',JSON.stringify([picked.value,(index+1)%count]))
  else send('showLogin',(index+1)%count)
 }
 $('#account').hidden=false
 loginTimer=setTimeout(hideAccount,20000)
}
window.addEventListener('blur',hideAccount)
function refreshImport(s){
 if(!settingsActive(s)||s.panel||s.loginOrigin!==state?.loginOrigin||s.active!==state?.active)hideAccount()
 if(settingsActive(s)){
  $('#loginSource').textContent=s.loginOrigin?'Saved logins (active site: '+s.loginOrigin+')':'Saved logins'
  const sel=$('#savedLoginSite')
  if(sel)sel.onchange=updateShowLoginButton
  updateShowLoginButton()
 }
 const lc=s.loginCount||0
 $('#counts').textContent=s.counts[0]+(s.counts[0]===1?' bookmark \u00b7 ':' bookmarks \u00b7 ')+s.counts[1]+' history \u00b7 '+s.counts[2]+' saved tabs \u00b7 '+lc+(lc===1?' saved login':' saved logins')
 $('#erase').disabled=!s.counts[1]&&!s.counts[2]
 $('#clearLogins').disabled=!lc
 const prev=s.preview||[0,0,0,0,0]
 const notes=Array.isArray(s.importNotes)?s.importNotes:[]
 const ab=s.appBoundCookies||0
 const id=JSON.stringify([prev,s.status,notes,ab,!!s.needsImportPassword,!!s.savedProfile,!!s.prefs?.remember_sites])
 if(id!==previewId){
  previewId=id
  const pending=prev.some(n=>n>0)
  $('#pending').hidden=!s.status&&!pending&&!s.needsImportPassword&&!ab&&!notes.length
  $('#progress').textContent=s.status||''
  const noteBox=$('#importNotes')
  noteBox.replaceChildren()
  for(const line of notes){
   const p=document.createElement('p');p.textContent=line;noteBox.append(p)
  }
  noteBox.hidden=!notes.length
  $('#appBoundBox').hidden=!(ab>0)
  $('#primaryPassRow').hidden=!s.needsImportPassword
  $('#options').hidden=$('#confirm').hidden=$('#storage').hidden=!pending
  $('#storage').textContent='Selected items stack cleanly onto your existing Naut data without erasing anything.'
  $('#options').replaceChildren()
  for(let i=0;i<importCategories.length;i++){
   if(!prev[i])continue
   const label=document.createElement('label'),c=document.createElement('input')
   c.type='checkbox';c.id='check-'+importCategories[i];c.checked=true
   c.onchange=()=>$('#keep').disabled=!$('#options input:checked')
   label.append(c,document.createTextNode(' '+importLabels[i]+' ('+prev[i]+')'))
   $('#options').append(label)
  }
  $('#keep').disabled=!$('#options input:checked')
 }
 if(s.panel==='bookmarks'&&(state?.panel!=='bookmarks'||state.revision!==s.revision)){
  fetchRows()
 }
}
function fetchRows(){
 send('rows',JSON.stringify([category,queryText,pageNo,folder]))
}
function showRows([kind,q,page,rows,more,dir]){
 if(!equal(dir,folder)||kind!==category||q!==queryText||page!==pageNo)return
 if(!rows.length&&pageNo){pageNo--;fetchRows();return}
 $('#list').replaceChildren()
 const folderCount=folderRows()
 if(!rows.length&&!folderCount)$('#list').textContent=queryText?'No matches.':({marks:'Use Ctrl+D to bookmark a page.',history:'Only imported history appears here.',tabs:'Import saved tabs from Settings.'})[kind]
 for(const [i,m] of rows){
  let el=document.createElement('div');el.className='row'
  el.innerHTML='<button class="mark"><div dir="auto"></div><div class="host"></div></button><button class="x" title="Remove link">'+icon('x')+'</button>'
  el.querySelector('.mark div').textContent=m.title||m.url;el.querySelector('.host').textContent=m.url
  el.querySelector('.mark').onclick=()=>send('go',m.url);el.querySelector('.x').onclick=()=>send('forget',JSON.stringify([kind,i]))
  if(kind==='marks'){
    el.prepend(siteIcon(m.url))
    const edit=document.createElement('button');edit.className='x';edit.title='Edit bookmark';edit.innerHTML=icon('pencil')
    edit.onclick=()=>editBookmark(i,m);el.replaceChild(edit,el.lastChild)
    if(q&&m.folder?.length)el.querySelector('.host').textContent=pathName(m.folder)+' \u00b7 '+m.url
    if(!q&&typeof attachSidebarMarkDrag==='function')attachSidebarMarkDrag(el,m)
  }
  $('#list').append(el)
 }
 $('#older').disabled=!more;$('#newer').disabled=!pageNo;$('#number').textContent='Page '+(pageNo+1)
 $('#paging').hidden=!more&&!pageNo
}
function libraryControls(){
 $('#bookmarks').innerHTML='<div class="row" id="categories"></div><input type="search" id="filter" placeholder="Search links" aria-label="Search links"><div id="list"></div><div id="paging" class="row"><button id="newer" class="icon">'+icon('back')+'</button><span id="number"></span><button id="older" class="icon">'+icon('forward')+'</button></div>'
 categories.forEach((k,i)=>{
  const b=document.createElement('button');b.textContent=['Bookmarks','Imported history','Saved tabs'][i];b.classList.toggle('on',!i)
  b.onclick=()=>{category=k;pageNo=0;queryText='';$('#filter').value='';all('#categories button').forEach(el=>el.classList.toggle('on',el===b));fetchRows()}
  $('#categories').append(b)
 })
 $('#filter').oninput=e=>{queryText=e.target.value;pageNo=0;fetchRows()}
 $('#older').onclick=()=>{pageNo++;fetchRows();$('aside').scrollTop=0}
 $('#newer').onclick=()=>{pageNo--;fetchRows();$('aside').scrollTop=0}
}
