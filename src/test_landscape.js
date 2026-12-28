// Original renderer for the visual regression test. Never shipped in Naut.
function originalLandscape(canvas,W,H,dpr){
 canvas.width=W*dpr;canvas.height=H*dpr
 const c=canvas.getContext('2d');c.scale(dpr,dpr)
 let seed=2514;const rand=()=>((seed=Math.imul(seed,1664525)+1013904223>>>0)/4294967296)
 function gradient(y,h,colors){let g=c.createLinearGradient(0,y,0,h);colors.forEach(([at,color])=>g.addColorStop(at,color));return g}
 function dot(x,y,r,color){c.fillStyle=color;c.beginPath();c.arc(x,y,r,0,7);c.fill()}
 const horizon=H*.792,mx=W*.786,my=H*.245,r=Math.min(W,H)*.057
 c.fillStyle=gradient(0,horizon,[[0,'#100f25'],[.38,'#302653'],[.7,'#775898'],[.9,'#d18fa0'],[1,'#fcb499']]);c.fillRect(0,0,W,H)
 for(let i=0;i<W*H/2400;i++){
  const x=rand()*W,y=rand()*H*.64,a=rand()
  dot(x,y,a*.98+.22,'rgba(255,244,246,'+(.2+.66*a)*(1-y/H)+')')
  if(a>.975){c.fillStyle='#ffeff558';c.fillRect(x-3,y-.4,6,.8);c.fillRect(x-.4,y-3,.8,6)}
 }
 let glow=c.createRadialGradient(mx,my,0,mx,my,r*5)
 glow.addColorStop(0,'#ffd9de57');glow.addColorStop(.32,'#ffccde22');glow.addColorStop(1,'#ffbcec00')
 dot(mx,my,r*5,glow)
 c.shadowBlur=r*.4;c.shadowColor='#ffd3e953';dot(mx,my,r,gradient(my-r,my+r,[[0,'#fffbea'],[1,'#fdd5d2']]));c.shadowBlur=0
 function ridge(y,amp,color,curve,jag){
  let a=rand()*12,b=rand()*15,t=0
  c.fillStyle=color;c.beginPath();c.moveTo(0,horizon)
  for(let x=0;x<=W+2;x+=2){
   let u=x/W;t=t*.93+(rand()-.5)*jag
   let h=y+amp*(Math.sin(18*u+a)+.46*Math.sin(44*u+b)+.23*Math.cos(91*u+a))+t-curve*Math.pow(Math.abs(u-.55)*2,2)
   c.lineTo(x,h)
  }
  c.lineTo(W,horizon+2);c.closePath();c.fill()
 }
 ridge(H*.64,H*.04,'#835c91',H*.13,2.5)
 ridge(H*.7,H*.038,'#5c4578',H*.14,2)
 ridge(H*.755,H*.02,'#382e5b',H*.18,2)
 c.fillStyle=gradient(horizon,H,[[0,'#9e7497'],[.26,'#574271'],[1,'#201b3d']]);c.fillRect(0,horizon,W,H)
 for(let i=0;i<1100;i++){
  let t=rand(),x=rand()*W
  c.fillStyle=Math.abs(x-mx)<rand()*r*(1+2*t)?'#ffcfbd4d':rand()<.5?'#ffc0e519':'#170f361f'
  c.fillRect(x,horizon+t*(H-horizon),rand()*(6+35*t),rand()*1.5)
 }
 function pines(side,width,base,slant,color,size){
  c.fillStyle=color
  for(let i=0;i<width;i+=1.75){
   let t=i/width,x=side?W-i:i,y=H*(base-slant*Math.pow(1-t,1.4)) + Math.sin(14*t)*5
   let h=size*(.22+rand()*.78)*Math.pow(1-t,.58)
   let bottom=H*base+H*(.22*Math.pow(1-t,.66)+.013*Math.sin(17*t)+.004*Math.sin(52*t)) + 14;c.fillRect(x-1,y,3,Math.max(2,bottom-y))
   c.beginPath();c.moveTo(x,y-h)
   for(let j=1;j<=8;j++){let f=j/8;c.lineTo(x+h*f*.16,y-h+h*f);c.lineTo(x+h*f*.075,y-h+h*f*.89)}
   c.lineTo(x,y+2)
   for(let j=8;j>0;j--){let f=j/8;c.lineTo(x-h*f*.16,y-h+h*f);c.lineTo(x-h*f*.075,y-h+h*f*.89)}
   c.fill()
  }
 }
 pines(0,W*.51,.825,.17,'#292345',H*.073);pines(1,W*.32,.815,.14,'#282143',H*.069)
 pines(1,W*.24,.925,.23,'#17162e',H*.16);pines(0,W*.41,.918,.215,'#17162e',H*.15)
 pines(0,W*.44,1.025,.24,'#0f1022',H*.255);pines(1,W*.39,1.035,.19,'#0f1022',H*.26)
}
;(()=>{
 const sizes=[[800,512,1],[1379,738,1.25],[2368,1280,Math.sqrt(640000/(2368*1280))]]
 let index=0
 function next(){
  if(index===sizes.length){send('complete');return}
  const [w,h]=sizes[index]
  send('landscape',JSON.stringify([index+1,w,h]))
 }
 window.drawNautScene=(id,points)=>{
  try{
   const [w,h,dpr]=sizes[index]
   if(id!==index+1)throw Error('unexpected scene ticket')
   const a=document.createElement('canvas'),b=document.createElement('canvas')
   originalLandscape(a,w,h,dpr)
   paintScene(b,w,h,dpr,points)
   const pixels=c=>new Uint32Array(c.getContext('2d').getImageData(0,0,c.width,c.height).data.buffer)
   const x=pixels(a),y=pixels(b)
   let different=0,max=0
   for(let i=0;i<x.length;i++)if(x[i]!==y[i]){
    different++
    for(let shift=0;shift<32;shift+=8)max=Math.max(max,Math.abs(((x[i]>>>shift)&255)-((y[i]>>>shift)&255)))
   }
   send('difference',JSON.stringify({w,h,dpr,pixels:x.length,different,max,fraction:different/x.length,shared:points instanceof Float32Array}))
   index++
   next()
  }catch(err){send('complete',String(err))}
 }
 next()
})()
