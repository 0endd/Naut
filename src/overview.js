let reportId=0,sessionKey=''
function dashboardControls(page){
 page.id='dashboardPage'
 const card=document.createElement('div')
 card.className='group dashboard'
 card.innerHTML='<div class="row"><div><h3>Privacy dashboard</h3><p id="protectionState"></p></div><button class="icon" id="refreshReport" title="Refresh dashboard" aria-label="Refresh dashboard">'+icon('reload')+'</button></div>'+
  '<div class="metrics" aria-live="polite"><div><b id="blockedCount"></b>Requests blocked</div><div><b id="deniedCount"></b>Auto-denied permissions</div><div><b id="cookieCount"></b>Stored cookies</div></div>'+
  '<p class="metricNote">Blocks and denials are for this window. Cookies and permissions reflect the regular profile. Incognito activity is excluded.</p>'+
  '<div id="siteStorage"></div>'+
  '<details><summary>Cookies by domain</summary><div class="reportItems" id="cookieSites"></div></details>'+
  '<details><summary>Saved site permissions</summary><div class="reportItems" id="permissionSites"></div></details>'
 page.querySelector('h1').after(card)
 $('#refreshReport').onclick=loadDashboard
}
function clearDashboard(){
 ++reportId
 for(const key of ['cookieSites','permissionSites','siteStorage'])$('#'+key).replaceChildren()
}
function loadDashboard(){
 if(!state||!settingsActive(state)||state.incognito)return
 for(const key of ['blockedCount','deniedCount','cookieCount','cookieSites','permissionSites','siteStorage'])$('#'+key).textContent='…'
 send('privacyReport',++reportId)
}
function reportRows(selector,rows,empty){
 const box=$(selector)
 box.textContent=!rows?'Unavailable':!rows.length?empty:''
 if(!rows?.length)return
 let offset=0
 const more=document.createElement('button')
 more.className='outline'
 more.textContent='Show more'
 function appendPage(){
  more.remove()
  const fragment=document.createDocumentFragment()
  for(const [site,...values] of rows.slice(offset,offset+50)){
   const line=document.createElement('div'),name=document.createElement('span'),result=document.createElement('span')
   name.textContent=site
   result.textContent=values.join(' · ')
   if(selector==='#permissionSites'&&['Camera','Microphone'].includes(values[0])){
    const reset=document.createElement('button')
    reset.className='outline'
    reset.textContent='Reset'
    reset.style.marginLeft='10px'
    reset.title='Ask again after reloading '+site
    reset.setAttribute('aria-label','Reset '+values[0]+' for '+site)
    reset.onclick=()=>send('resetDevice',JSON.stringify([site,values[0]]))
    result.append(reset)
   }
   line.append(name,result);fragment.append(line)
  }
  offset+=50
  box.append(fragment)
  if(offset<rows.length)box.append(more)
 }
 more.onclick=appendPage
 appendPage()
}
function privacyReport(id,key,data){
 if(id!==reportId||!settingsActive(state)||state.incognito)return
 if(key==='counts'){
  $('#blockedCount').textContent=data.blocked.toLocaleString()
  $('#deniedCount').textContent=data.denied.toLocaleString()
 }else if(key==='cookies'){
  $('#cookieCount').textContent=data?.total.toLocaleString()??'—'
  reportRows('#cookieSites',data?.rows,'No stored cookies')
 }else if(key==='permissions'){
  reportRows('#permissionSites',data,'No saved permission decisions')
 }else if(key==='usage'){
  const bytes=data?.[1]
  const size=bytes==null?'Unavailable':bytes<1024?bytes+' B':bytes<1048576?Math.ceil(bytes/1024)+' KB':(bytes/1048576).toFixed(1)+' MB'
  $('#siteStorage').textContent=data?'Site storage for '+data[0]+' · '+size:'Open Settings from a website to see its storage use.'
 }
}
function sessionControls(page){
 const list=document.createElement('div')
 list.id='savedSessions'
 page.querySelector('[data-pref=recover_tabs]').closest('.group').append(list)
}
function initRestorePrompt(){
 const prompt=document.createElement('button')
 prompt.id='restorePrompt'
 prompt.hidden=true
 $('#home').append(prompt)
}
function syncSessions(s){
 if(settingsActive(state)&&!settingsActive(s))clearDashboard()
 const enabled=s.prefs.recover_tabs&&!s.incognito,entries=enabled?s.sessions||[]:[]
 const tab=s.tabs[s.active],key=JSON.stringify([enabled,entries,tab.private,!!tab.url,s.ubo,s.prefs.strict,s.prefs.signals,s.incognito])
 if(key===sessionKey)return
 sessionKey=key
 const prompt=$('#restorePrompt')
 prompt.hidden=!entries.length||!!tab.private||!!tab.url
 prompt.onclick=prompt.hidden?null:()=>send('restoreSession',entries[0].id)
 if(!prompt.hidden){
  const {count,clean,time}=entries[0]
  prompt.textContent=(clean?'Restore ':'Recover ')+count+(count===1?' tab':' tabs')
  prompt.title=(clean?'Previous session':'Unexpected shutdown')+' · '+new Date(time).toLocaleString(undefined,{dateStyle:'medium',timeStyle:'short'})
 }
 if(!settingsBuilt)return
 $('.dashboard').hidden=!!s.incognito
 $('#protectionState').textContent=[s.ubo?'uBlock Origin on':'uBlock Origin off',s.prefs.strict?'Strict tracking prevention':'Balanced tracking prevention',s.prefs.signals?'Privacy signals on':'Privacy signals off'].join('  ·  ')
 const list=$('#savedSessions')
 list.hidden=!enabled||!entries.length
 list.replaceChildren()
 entries.forEach(({id,count,clean,time})=>{
  const title=count+(count===1?' tab':' tabs'),label=clean?'Previous session':'Unexpected shutdown'
  const date=new Date(time).toLocaleString(undefined,{dateStyle:'medium',timeStyle:'short'})
  const row=document.createElement('div')
  row.className='row'
  row.innerHTML='<div><h3></h3><p></p></div><div class="wallActions"><button class="outline">Restore</button><button class="outline">Forget</button></div>'
  row.querySelector('h3').textContent=title+' · '+label
  row.querySelector('p').textContent=date
  row.querySelector('button').onclick=()=>send('restoreSession',id)
  row.querySelector('button:last-child').onclick=()=>send('forgetSession',id)
  list.append(row)
 })
}
