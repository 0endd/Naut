// The Settings page requests only the visible slice of either history list.
let historyRequest=0,historyIndex=0,showImported=false,historyTimer,clearVisitTimer
const visitTime=new Intl.DateTimeFormat(undefined,{hour:'numeric',minute:'2-digit'})
const visitDate=new Intl.DateTimeFormat(undefined,{weekday:'long',month:'short',day:'numeric'})
function historyPage(page){
 page.id='historyPage'
 page.insertAdjacentHTML('beforeend',
  '<h2 class="sectionHeading">Browsing history</h2>'+
  '<div class="historyBar"><div role="group" aria-label="History source"><button id="windowVisits" aria-pressed="true">Recent</button><button id="savedVisits" aria-pressed="false">Imported</button></div>'+
  '<button id="clearVisits" class="outline" disabled>Clear recent</button></div>'+
  '<p id="historyNote"></p><label class="settingsSearch">'+icon('search')+'<input id="visitQuery" type="search" placeholder="Search history" aria-label="Search history" autocomplete="off" spellcheck="false"></label>'+
  '<div id="visitList"></div><div class="historyBar" id="historyPager" hidden><button class="outline" id="visitNewer">'+icon('back')+'Newer</button><span id="historyNumber"></span><button class="outline" id="visitOlder">Older'+icon('forward')+'</button></div>')
 $('#windowVisits').onclick=()=>selectHistory(false)
 $('#savedVisits').onclick=()=>selectHistory(true)
 $('#visitQuery').oninput=()=>{historyIndex=0;loadHistory(100)}
 $('#visitNewer').onclick=()=>{historyIndex--;loadHistory();$('#pages').scrollTop=0}
 $('#visitOlder').onclick=()=>{historyIndex++;loadHistory();$('#pages').scrollTop=0}
 $('#clearVisits').onclick=()=>{
  if(clearVisitTimer){
   resetClearVisits()
   historyIndex=0
   send('forgetVisit',JSON.stringify([showImported,null]))
  }else{
   $('#clearVisits').textContent=showImported?'Clear all imported?':'Clear all recent?'
   clearVisitTimer=setTimeout(resetClearVisits,3500)
  }
 }
}
function resetClearVisits(){
 clearTimeout(clearVisitTimer)
 clearVisitTimer=null
 $('#clearVisits').textContent=showImported?'Clear imported':'Clear recent'
}
function openHistory(){
 closeMenu()
 showImported=false
 historyIndex=0
 $('#visitQuery').value=''
 showGroup(groups.findIndex(g=>g[1]==='history'))
 $('nav button.current').scrollIntoView({block:'nearest'})
 $('#visitQuery').focus({preventScroll:true})
}
function selectHistory(imported){
 showImported=imported
 historyIndex=0
 $('#visitQuery').value=''
 loadHistory()
}
function syncHistory(s){
 if(!settingsActive(s)||$('#historyPage').hidden){
  if(clearVisitTimer)resetClearVisits()
  return
 }
 if(!settingsActive(state)||(showImported?s.revision!==state.revision:s.recentRevision!==state.recentRevision))loadHistory()
}
function loadHistory(delay=0){
 clearTimeout(historyTimer)
 resetClearVisits()
 $('#windowVisits').setAttribute('aria-pressed',String(!showImported))
 $('#savedVisits').setAttribute('aria-pressed',String(showImported))
 $('#clearVisits').disabled=true
 const histDays=state?.prefs?.auto_clear_history_days||0
 $('#historyNote').textContent=showImported?'Links saved through Import. Removing them here leaves bookmarks and saved tabs alone.':'Up to 1,000 recent pages in this window.'+(histDays?' Entries older than '+(histDays===1?'1 day':histDays+' days')+' are cleared automatically.':' This list clears when you close the window and excludes Incognito tabs.')
 const request=++historyRequest
 const query=$('#visitQuery').value
 const fetch=()=>send('historyRows',JSON.stringify([request,showImported,query,historyIndex]))
 if(delay)historyTimer=setTimeout(fetch,delay)
 else fetch()
}
function showHistory([request,rows,more]){
 if(request!==historyRequest)return
 if(!rows.length&&historyIndex){historyIndex--;loadHistory();return}
 const list=$('#visitList')
 list.replaceChildren()
 $('#clearVisits').disabled=!rows.length||!!$('#visitQuery').value.trim()
 $('#historyPager').hidden=!more&&!historyIndex
 $('#visitOlder').disabled=!more
 $('#visitNewer').disabled=!historyIndex
 $('#historyNumber').textContent='Page '+(historyIndex+1)
 if(!rows.length){
  const empty=document.createElement('div')
  empty.className='group noVisits'
  empty.innerHTML=icon('history')
  empty.append($('#visitQuery').value.trim()?'No matching pages':showImported?'No imported history yet':'No recent pages yet')
  list.append(empty)
  return
 }
 const today=new Date().toDateString()
 let section,lastDate
 for(const {url,title,time} of rows){
  const date=time==null?null:new Date(time*1000)
  const day=date?.toDateString()
  if(!section||day!==lastDate){
   lastDate=day
   if(date){
    const heading=document.createElement('h3')
    heading.textContent=day===today?'Today':visitDate.format(date)
    list.append(heading)
   }
   section=document.createElement('div')
   section.className='group visits'
   list.append(section)
  }
  const row=document.createElement('div')
  row.className='visit'
  const link=document.createElement('button')
  link.innerHTML='<span><b dir="auto"></b><small dir="ltr"></small></span>'
  link.querySelector('b').textContent=title||url
  link.querySelector('small').textContent=url
  link.title=url
  link.prepend(siteIcon(url))
  if(date){
   const stamp=document.createElement('time')
   stamp.dateTime=date.toISOString()
   stamp.textContent=visitTime.format(date)
   link.append(stamp)
  }
  link.onclick=()=>send('open',url)
  const remove=document.createElement('button')
  remove.className='icon'
  remove.innerHTML=icon('x')
  remove.title='Remove from history'
  remove.setAttribute('aria-label','Remove '+(title||url)+' from history')
  const imported=showImported
  remove.onclick=()=>send('forgetVisit',JSON.stringify([imported,url]))
  row.append(link,remove)
  section.append(row)
 }
}
