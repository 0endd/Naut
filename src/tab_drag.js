// Preview tab order with transforms. Commit once, by stable tab ID.
const stripTabs=$('#tabs')
let draggingTab=null,suppressTabClick=false
function syncTabOrder(tabs){
 if(draggingTab)endTabDrag(false)
 let before=null
 for(let i=tabs.length-1;i>=0;i--){
  const slot=slots.get(tabs[i].id)
  // A shrinking tab stays between its original neighbours until it disappears.
  let next=slot.nextElementSibling
  while(next?.inert)next=next.nextElementSibling
  if(next!==before)stripTabs.insertBefore(slot,before)
  before=slot
 }
}
function retireTab(slot,animate){
 clearTimeout(slot.hideLevel)
 slot.inert=true
 const width=animate&&!slot.classList.contains('collapsed')?slot.getBoundingClientRect().width:0
 if(width<2){slot.remove();return}
 // Freeze the contents while the slot gives up exactly its width and one gap.
 const gap=parseFloat(getComputedStyle(stripTabs).columnGap)||0
 slot.classList.add('closing')
 slot.firstChild.style.width=width+'px'
 const exit=slot.animate([
  {width:width+'px',marginRight:'0px',opacity:1},
  {width:'0px',marginRight:-gap+'px',opacity:0}
 ],{duration:115,easing:'cubic-bezier(.25,.75,.35,1)',fill:'forwards'})
 exit.onfinish=exit.oncancel=()=>{
  slot.remove()
  // If the next tab was outside the viewport, first let it slide into the gap.
  if(!stripTabs.querySelector('.closing')&&state){
   const active=state.tabs[state.active]
   if(active.id===slot.revealAfterClose)slots.get(active.id)?.scrollIntoView({inline:'nearest',block:'nearest'})
  }
 }
}
function beginTabDrag(e){
 if(e.button!==0||e.target.closest('button')||!state)return
 const slot=e.target.closest('.slot')
 if(!slot||slot.inert||draggingTab)return
 const nodes=state.tabs.map(t=>slots.get(t.id))
 const from=nodes.indexOf(slot)
 if(from<0)return
 draggingTab={slot,nodes,from,to:from,x:e.clientX,start:e.clientX,y:e.clientY,startY:e.clientY,scroll:stripTabs.scrollLeft,pointer:e.pointerId}
 if(e.isTrusted)slot.firstChild.setPointerCapture(e.pointerId)
}
function previewTabDrag(){
 const drag=draggingTab
 if(!drag||!drag.moved)return
 const {nodes,from,rects,slot,x,box}=drag
 // Keep ordinary reordering and edge scrolling inside the strip. Pointer
 // capture lets the release arrive even over the page or another monitor.
 drag.detach=Number.isFinite(drag.y)&&(drag.y<box.top-22||drag.y>box.bottom+32||
    x< -24||x>innerWidth+24)
 slot.style.opacity=drag.detach?'.55':''
 if(drag.detach){
  drag.frame=0
  drag.to=from
  for(const el of nodes)el.style.transform=''
  return
 }
 const edge=x<box.left+24?-1:x>box.right-24?1:0
 const before=stripTabs.scrollLeft
 // Transforms can expand scrollWidth. Use only the real tab layout captured before dragging.
 if(edge)stripTabs.scrollLeft=Math.max(0,Math.min(drag.maxScroll,before+edge*10))
 const original=rects[from]
 const pointer=Math.max(box.left,Math.min(box.right,x))
 const movement=pointer-drag.start+stripTabs.scrollLeft-drag.scroll
 const min=rects[0].left-original.left
 const max=rects.at(-1).right-original.right
 const dx=Math.max(min,Math.min(max,movement))
 const position=rects[from].left+rects[from].width/2+dx
 let to=from
 for(let i=0;i<nodes.length;i++){
  const middle=rects[i].left+rects[i].width/2
  if(i<from&&position<middle){to=i;break}
  if(i>from&&position>middle)to=i
 }
 if(x>=box.right&&stripTabs.scrollLeft>=drag.maxScroll-1)to=nodes.length-1
 else if(x<=box.left&&stripTabs.scrollLeft<=1)to=0
 slot.style.transform='translateX('+dx+'px)'
 if(drag.to!==to){
  drag.to=to
  nodes.forEach((el,i)=>{
   if(el===slot)return
   const shift=(i>from&&i<=to?-1:i<from&&i>=to?1:0)*(rects[from].width+drag.gap)
   el.style.transform='translateX('+shift+'px)'
  })
 }
 drag.frame=before!==stripTabs.scrollLeft?requestAnimationFrame(previewTabDrag):0
}
function moveTabDrag(e){
 const drag=draggingTab
 if(!drag||drag.pointer!==e.pointerId)return
 drag.x=e.clientX
 drag.y=e.clientY
 if(!drag.moved){
  if(Math.hypot(drag.x-drag.start,(drag.y-drag.startY)||0)<5)return
  drag.moved=true
  drag.rects=drag.nodes.map(el=>el.getBoundingClientRect())
  drag.box=stripTabs.getBoundingClientRect()
  drag.gap=parseFloat(getComputedStyle(stripTabs).columnGap)||0
  drag.scroll=stripTabs.scrollLeft
  drag.maxScroll=Math.max(0,stripTabs.scrollWidth-stripTabs.clientWidth)
  stripTabs.classList.add('moving')
  drag.slot.classList.add('dragging')
  closeMenu()
 }
 if(!drag.frame)drag.frame=requestAnimationFrame(previewTabDrag)
}
function endTabDrag(commit){
 const drag=draggingTab
 if(!drag)return
 if(drag.frame)cancelAnimationFrame(drag.frame)
 if(commit&&drag.moved){previewTabDrag();cancelAnimationFrame(drag.frame)}
 draggingTab=null
 const {slot,pointer,nodes,from,to}=drag
 if(slot.firstChild.hasPointerCapture(pointer))slot.firstChild.releasePointerCapture(pointer)
 if(!drag.moved)return
 suppressTabClick=true
 setTimeout(()=>suppressTabClick=false,0)
 const left=slot.getBoundingClientRect().left
 stripTabs.classList.remove('moving')
 slot.classList.remove('dragging')
 slot.style.opacity=''
 for(const el of nodes)el.style.transform=''
 if(commit&&drag.detach){
  send('tearOff',slot.dataset.id)
  return
 }
 if(commit&&from!==to){
  stripTabs.insertBefore(slot,from<to?nodes[to].nextSibling:nodes[to])
  send('moveTab',JSON.stringify([Number(slot.dataset.id),to]))
 }
 if(state.prefs.motion&&!matchMedia('(prefers-reduced-motion: reduce)').matches){
  const dist=left-slot.getBoundingClientRect().left
  slot.animate([{transform:'translateX('+dist+'px)'},{transform:'none'}],{duration:125,easing:'ease-out'})
 }
}
stripTabs.addEventListener('pointerdown',beginTabDrag)
stripTabs.addEventListener('pointermove',moveTabDrag)
stripTabs.addEventListener('pointerup',e=>{
 if(e.pointerId!==draggingTab?.pointer)return
 draggingTab.x=e.clientX
 draggingTab.y=e.clientY
 endTabDrag(true)
})
function cancelTabPointer(e){
 if(e.pointerId===draggingTab?.pointer)endTabDrag(false)
}
stripTabs.addEventListener('pointercancel',cancelTabPointer)
stripTabs.addEventListener('lostpointercapture',cancelTabPointer)
stripTabs.addEventListener('click',e=>{if(suppressTabClick)e.stopImmediatePropagation()},true)
window.addEventListener('blur',()=>endTabDrag(false))
window.addEventListener('resize',()=>endTabDrag(false))
document.addEventListener('keydown',e=>{
 if(e.key==='Escape'&&draggingTab){endTabDrag(false);e.preventDefault();e.stopImmediatePropagation()}
},true)
