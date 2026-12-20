const categories=['marks','history','tabs']
let category='marks',pageNo=0,queryText='',previewId='',clearTimer
function importPage(page){
 page.insertAdjacentHTML('beforeend','<div class="group"><div class="row"><div><h3>From a browser profile</h3><p>Choose any compatible Firefox or Chromium profile. Use Scan folder above for portable installs or folders with several profiles. Close the source browser first for the most complete snapshot. The Windows file picker may appear on stream.</p></div><button id="folder" class="outline">Choose folder</button></div><div class="row"><div><h3>From a file</h3><p>Bookmarks HTML or JSON, Firefox JSONLZ4, history CSV or JSON, or one tab URL per line in a TXT file.</p></div><button id="file" class="outline">Choose file</button></div></div>'+
 '<div id="pending" class="group" hidden><div class="row"><div><h3 id="progress"></h3><p id="storage"></p></div></div><div class="row" id="options"></div><div class="row" id="confirm"><button class="outline" data-op="cancel_import">Cancel</button><button class="outline primary" id="keep">Import selected</button></div></div>'+
 '<div class="group"><div class="row"><div><h3>Local library</h3><p id="counts"></p></div><button class="outline" data-op="library">Open library</button></div><div class="row"><div><h3>Clear imported history and saved tabs</h3><p>Bookmarks stay in your library.</p></div><button id="erase" class="outline">Clear</button></div></div>'+
 '<p>Imports web links with titles and available bookmark folders. History includes up to 100,000 recent database entries. Firefox and LibreWolf session files can supply saved tabs. For Chromium tabs, use a URL list. Imported links never open automatically. Profile imports exclude account data. Use Import logins for passwords. Active sessions and cookies stay in your source browser.</p>')
 page.insertAdjacentHTML('afterbegin','<div class="group"><div class="row"><div><h3>Saved logins</h3><p id="exportNote">Looking for browser password exports...</p></div><button class="outline" id="loginImport">Choose CSV...</button></div><div class="row" id="exportRow" hidden><select id="loginExport" aria-label="Password export"></select><button id="useExport" class="outline primary">Import logins</button></div><p id="exportHelp">Only import a CSV you exported yourself. Delete the readable file after checking the import.</p>'+
 '<div class="row"><div><h3><span id="loginSource">Login for the previous tab</span></h3><p>Shows one matching login for 20 seconds. Avoid revealing passwords while sharing your screen. Sign in manually.</p></div><button class="outline" id="showLogin">Show login</button></div>'+
 '<div id="account" hidden><h3 id="loginSite"></h3><label>Username<input readonly autocomplete="off" id="loginName"></label><label>Password<input readonly autocomplete="off" id="loginSecret"></label><div class="linkTools"><button id="nextLogin" class="outline"></button><button id="hideLogin" class="outline">Hide</button></div></div>'+
 '<div class="row"><div><h3>Local login storage</h3><p>Windows protects imported logins under your account. Other apps running as you may also access them. They stay on disk even in temporary browsing mode.</p><p role="status" id="loginStatus"></p></div><button class="outline" id="clearLogins">Remove all</button></div></div>')
 page.prepend(page.querySelector('h1'))
 page.querySelector('h1').insertAdjacentHTML('afterend',
  '<div class="group" id="profileList"><div class="row"><div><h3>Detected browsers</h3><p>Preview bookmarks, history and saved tabs before importing. Logins require a separate CSV export.</p></div><div class="linkTools"><button class="outline" id="scanProfiles">Refresh</button><button class="outline" id="customScan">Scan folder</button></div></div>'+
  '<div class="row" id="profileChoice" hidden><select id="sourceProfile" aria-label="Browser profile"></select><button class="outline primary" id="previewProfile">Preview</button></div>'+
  '<p id="profileSummary" role="status"></p></div>')
 $('#profileList').after($('#pending'))
 $('#scanProfiles').onclick=detectProfiles
 $('#customScan').onclick=()=>send('detectProfiles','custom')
 $('#previewProfile').onclick=()=>{
  hideAccount()
  previewId=''
  send('pick','detected:'+$('#sourceProfile').value)
 }
 $('#loginImport').onclick=()=>{hideAccount();send('loginImport')}
 $('#showLogin').onclick=()=>{hideAccount();send('showLogin',0)}
 $('#hideLogin').onclick=hideAccount
 $('#clearLogins').onclick=e=>{
  hideAccount()
  const b=e.currentTarget
  if(b.textContent==='Confirm removal'){send('clearLogins');b.textContent='Remove all'}
  else{b.textContent='Confirm removal';setTimeout(()=>b.textContent='Remove all',3500)}
 }
 $('#folder').onclick=()=>{previewId='';send('pick','folder')}
 $('#file').onclick=()=>{previewId='';send('pick','file')}
 $('#erase').onclick=e=>{
  if(e.target.textContent==='Confirm'){send('clear_imported');e.target.textContent='Clear';clearTimeout(clearTimer)}
  else{e.target.textContent='Confirm';clearTimer=setTimeout(()=>e.target.textContent='Clear',3500)}
 }
 $('#keep').onclick=()=>send('import',JSON.stringify(categories.map(k=>!!$('#check-'+k)?.checked)))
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
 $('#exportNote').textContent='Looking for password exports...'

 $('#scanProfiles').disabled=$('#customScan').disabled=true
 $('#profileChoice').hidden=true
 $('#profileSummary').textContent='Looking for browser profiles on this PC\u2026'
}
function showProfiles(profiles,exports=[],scanId=0){
 const choices=$('#loginExport')
 choices.replaceChildren()
 $('#exportRow').hidden=!exports.length
 $('#exportNote').textContent=exports.length?'Possible exports in Downloads, Desktop or Documents. Check the filename and date before importing.':'No matching CSV found. Export passwords from your browser to Downloads and click Refresh.'
 for(const [i,file] of exports.entries()){
  const when=new Date(file.modified*1000).toLocaleString()
  const label=file.name+' / '+file.folder+' / '+when
  choices.add(new Option(label,String(i)))
 }
 const detail=()=>{
  choices.title=choices.selectedOptions[0]?.textContent||''
  $('#exportHelp').textContent=(choices.title?choices.title+'. ':'')+'Only import a CSV you exported yourself. Delete the readable file after checking the import.'
 }
 choices.onchange=detail
 detail()
 $('#useExport').onclick=()=>{
  if(choices.selectedIndex<0||$('#exportRow').hidden)return
  hideAccount()
  send('loginImport',JSON.stringify([scanId,choices.selectedIndex]))
 }

 $('#scanProfiles').disabled=$('#customScan').disabled=false
 const picker=$('#sourceProfile'),previous=picker.selectedOptions[0]?.textContent
 picker.replaceChildren()
 $('#profileChoice').hidden=!profiles.length
 if(!profiles.length){
  $('#profileSummary').textContent='No supported profiles found. Choose a folder or an exported file below.'
  return
 }
 profiles.forEach((p,i)=>{
  const label=p.browser+' \u00b7 '+p.name
  picker.add(new Option(label,String(i),false,label===previous))
 })
 picker.onchange=()=>{
  const p=profiles[picker.selectedIndex]
  $('#previewProfile').disabled=!p.data.length
  const info=p.data.join(' \u00b7 ')+(p.logins?' \u00b7 Login store found. Use a password export below.':'')
  $('#profileSummary').textContent=p.data.length?info:'Login store found. Use a password export below.'
 }
 picker.onchange()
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
 $('#nextLogin').onclick=()=>{hideAccount();send('showLogin',(index+1)%count)}
 $('#account').hidden=false
 loginTimer=setTimeout(hideAccount,20000)
}
window.addEventListener('blur',hideAccount)
function refreshImport(s){
 if(!settingsActive(s)||s.panel||s.loginOrigin!==state?.loginOrigin||s.active!==state?.active)hideAccount()
 if(settingsActive(s)){
  $('#loginSource').textContent=s.loginOrigin?'Login for '+s.loginOrigin:'Open Settings from a website to see its login'
  $('#showLogin').disabled=!s.loginOrigin
 }
 $('#counts').textContent=s.counts[0]+(s.counts[0]===1?' bookmark · ':' bookmarks · ')+s.counts[1]+' history links · '+s.counts[2]+' saved tabs'
 $('#erase').disabled=!s.counts[1]&&!s.counts[2]
 const id=JSON.stringify([s.preview,s.status])
 if(id!==previewId){
  previewId=id
  let pending=s.preview.some(n=>n>0)
  $('#pending').hidden=!s.status;$('#progress').textContent=s.status
  $('#options').hidden=$('#confirm').hidden=$('#storage').hidden=!pending
  $('#storage').textContent='Selected links stay on disk after you close Naut. History and tabs are optional.'
  $('#options').replaceChildren()
  for(let i=0;i<3;i++){
   if(!s.preview[i])continue
   let label=document.createElement('label'),c=document.createElement('input')
   c.type='checkbox';c.id='check-'+categories[i];c.checked=i===0
   c.onchange=()=>$('#keep').disabled=!$('#options input:checked')
   label.append(c,document.createTextNode(' '+['Bookmarks','History','Saved tabs'][i]+' ('+s.preview[i]+')'))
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
    if(q&&m.folder?.length)el.querySelector('.host').textContent=pathName(m.folder)+' · '+m.url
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
