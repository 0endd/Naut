// Collect the current CSS geometry once. The native bar draws at physical
// pixel coordinates. It never reads a site document or captures a screenshot.
;(()=>{
 if(!window.nautNative)return
 let timer,serial=0,ctx
 const colors=new Map()
 const blocked=()=>!state||!state.tabs[state.active]?.url||settingsActive(state)||
  state.tabs[state.active].loading||state.panel||state.warning||state.extensionPanel||
  state.prefs.toolbar_title||state.floating||menuAnchor||deviceDialog||protocolDialog||
  draggingTab||bmDrag?.active||toolbarEditing||document.hidden||document.fullscreenElement||
  (document.hasFocus()&&document.activeElement?.matches('input:focus,textarea:focus,select:focus'))||
  document.body.classList.contains('minimised')||!$('#storeAdd').hidden||
  !$('#line').hidden||$('#downloadsBtn').matches('.downloading,.unread')||
  $('#tabs').scrollWidth>$('#tabs').clientWidth+1
 const snapshot=()=>{
  if(blocked()||$('header').matches(':hover')||$('.slot.closing'))return
  const d=devicePixelRatio
  const rect=el=>{
   const r=el.getBoundingClientRect()
   return [r.left,r.top,r.right,r.bottom].map(x=>Math.round(x*d))
  }
  const rgb=(value,base='transparent')=>{
   const key=value+'|'+base
   if(colors.has(key))return colors.get(key)
   if(!ctx){
    const c=document.createElement('canvas')
    c.width=c.height=1
    ctx=c.getContext('2d',{willReadFrequently:true})
   }
   ctx.clearRect(0,0,1,1)
   ctx.fillStyle=base
   ctx.fillRect(0,0,1,1)
   ctx.fillStyle=value
   ctx.fillRect(0,0,1,1)
   const [r,g,b]=ctx.getImageData(0,0,1,1).data
   const v=(r<<16)|(g<<8)|b
   if(colors.size>=96)colors.clear()
   colors.set(key,v)
   return v
  }
  const fg=el=>rgb(getComputedStyle(el).color)
  const bg=el=>rgb(getComputedStyle(el).backgroundColor)
  const glyph=el=>{
   const svg=el.querySelector('svg')
   const site=el.querySelector('.siteIcon')
   if(site)return {r:rect(site),site:site.dataset.site||'',path:'',color:fg(site)}
   if(!svg)return null
   const path=svg.querySelector('path')?.getAttribute('d')
   if(!path)return null
   return {r:rect(svg),site:'',path,color:fg(svg),fill:getComputedStyle(svg).fill!=='none'}
  }
  const tools=[]
  const nodes=[...all('header button')].filter(b=>!b.closest('.slot'))
  for(const [index,b] of nodes.entries()){
   if(!b.offsetWidth||!b.offsetHeight)continue
   const badge=b.querySelector('.pickerLogo')
   const label=badge?null:b.querySelector('span')
   const op=b.dataset.op||''
   tools.push({r:rect(b),index,op,disabled:b.disabled,glyph:glyph(b),
    text:label?.textContent||'',label:label?rect(label):[0,0,0,0],color:fg(b),
    font:label?parseFloat(getComputedStyle(label).fontSize):0,
    fits:!!label&&label.scrollWidth<=label.clientWidth,
    engine:badge?{name:state.prefs.engine,badge:rect(badge),image:rect(badge.querySelector('img'))}:null})
  }
  const tabs=state.tabs.map(t=>({id:t.id,r:rect(slots.get(t.id)),url:t.url}))
  const header=$('header')
  const fieldStyle=getComputedStyle($('#bar')),headerStyle=getComputedStyle(header)
  const selected=$('.slot .tab.active')
  if(!selected||!tabs.length)return
  // Retain node references only for the currently displayed toolbar.
  const ticket=++serial
  window.nativeButton=(token,index,kind)=>{
   const b=nodes[index]
   if(token!==ticket||!b?.isConnected||b.disabled||!b.offsetWidth)return
   if(kind==='left'){b.click();return}
   const r=b.getBoundingClientRect()
   b.dispatchEvent(new MouseEvent(kind==='right'?'contextmenu':'auxclick',
    {bubbles:true,cancelable:true,button:kind==='right'?2:1,clientX:r.left+r.width/2,clientY:r.bottom}))
  }
  window.releaseHiddenArtwork?.()
  send('nativePlan',JSON.stringify({ticket,dpi:d,active:state.active,back:!!state.back,forward:!!state.forward,star:!!state.star,header:rect(header),strip:rect($('#strip')),
    field:rect($('#bar')),address:rect($('#url')),drag:rect($('#drag')),tools,tabs,
    tabRest:rgb(headerStyle.getPropertyValue('--resting-tab').trim()),
    bar:bg(header),top:bg($('#strip')),box:bg($('#bar')),ink:fg(selected),urlColor:fg($('#url')),
    boxEdge:rgb(fieldStyle.borderTopColor,fieldStyle.backgroundColor),boxRadius:parseFloat(fieldStyle.borderTopLeftRadius),
    bottomEdge:rgb(headerStyle.borderBottomColor,headerStyle.backgroundColor),
    sub:fg($('#privateBtn')),accent:rgb(getComputedStyle(document.body).getPropertyValue('--accent').trim())}))
 }
 function schedule(){
  if(blocked()){clearTimeout(timer);timer=undefined;return}
  // Coalesce title/icon changes without continually delaying the Rust bar.
  timer??=setTimeout(()=>{timer=undefined;snapshot()},700)
 }
 window.planNative=schedule
 $('header').addEventListener('pointerleave',schedule)
 window.addEventListener('resize',schedule)
 document.addEventListener('visibilitychange',schedule)
 document.addEventListener('focusout',()=>queueMicrotask(schedule))
})()
