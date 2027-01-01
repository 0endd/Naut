// Sample CSS colours only. No URLs, text, screenshots or page data leave this view.
(()=>{
 let ctx
 const shades=new Map()
 function parse(value){
  if(!value||value==='transparent'||value==='rgba(0, 0, 0, 0)')return null
  if(shades.has(value))return shades.get(value)
  if(/^#[a-f0-9]{6}$/i.test(value))return value.toLowerCase()
  const rgb=/^rgb\((\d+), (\d+), (\d+)\)$/.exec(value)
  if(rgb){
   const hex='#'+rgb.slice(1).map(n=>(+n).toString(16).padStart(2,'0')).join('')
   shades.set(value,hex);return hex
  }
  if(!CSS.supports('color',value))return null
  if(!ctx){
   const canvas=document.createElement('canvas')
   canvas.width=canvas.height=1
   ctx=canvas.getContext('2d',{willReadFrequently:true})
  }
  ctx.clearRect(0,0,1,1)
  ctx.fillStyle=value
  ctx.fillRect(0,0,1,1)
  const [r,g,b,a]=ctx.getImageData(0,0,1,1).data
  if(a<240)return null
  return '#'+[r,g,b].map(n=>n.toString(16).padStart(2,'0')).join('')
 }
 const colours=new Map()
 // Several sample points usually hit the same header. Reuse only its
 // qualifying style for this single synchronous pass, preserving each vote.
 let previous,previousHex
 const width=innerWidth
 for(const x of [.06,.18,.34,.5,.66,.82,.94]){
  let el=document.elementFromPoint(width*x,10)
  while(el&&el!==document.body&&el!==document.documentElement){
   const hex=el===previous?previousHex:parse(getComputedStyle(el).backgroundColor)
   if(hex&&(el===previous||el.getBoundingClientRect().width>=width*.45)){
    previous=el
    previousHex=hex
    const votes=1+(colours.get(hex)||0)
    if(votes>=4)return hex
    colours.set(hex,votes)
    break
   }
   el=el.parentElement
  }
 }
 for(const meta of document.querySelectorAll('meta[name="theme-color" i]')){
  if(meta.media&&!matchMedia(meta.media).matches)continue
  const hex=parse(meta.content)
  if(hex)return hex
 }
 return (document.body&&parse(getComputedStyle(document.body).backgroundColor))||parse(getComputedStyle(document.documentElement).backgroundColor)
})()
