// The Rust loader supplies bounded numeric settings and glyph data only.
// Use a separate, native-pixel canvas so landscape memory limits never
// reduce the resolution of text. No wallpaper scripts run in this view.
const gridWallpaper=(()=>{
 const canvas=document.getElementById('gridWall')
 let grid,fit,layer,layout,frame=0,resizeTimer,started,last,paused
 let mouse=null,flashes=[],slowTimer=0,slowAfter=Infinity
 const stamp=(rgb,alpha)=>'rgba('+rgb.join(',')+','+alpha+')'
 const tint=(color,amt)=>color.map(v=>Math.round(v+(255-v)*amt))
 const font=step=>(step/.55)+'px Consolas, "Lucida Console", monospace'
 function release(){
  if(layer)layer.width=layer.height=1
  layer=null
  layout=null
  flashes=[]
 }
 function pause(){
  paused=true
  cancelAnimationFrame(frame)
  clearTimeout(slowTimer)
  slowTimer=frame=0
  mouse=null
  release()
 }
 function point(e){
  if(paused||!grid?.mouse)return
  const rect=canvas.getBoundingClientRect()
  if(!rect.width||!rect.height)return
  mouse={x:(e.clientX-rect.left)*canvas.width/rect.width,y:(e.clientY-rect.top)*canvas.height/rect.height,time:performance.now()}
  if(slowTimer){
   clearTimeout(slowTimer)
   nextFrame()
  }
 }
 // Keep only occupied groups of glyphs in the backing canvas. All copies
 // are pixel-aligned, with a gutter for glyphs that overhang their cell.
 function cacheGlyphs(w,h,dx,dy,stride,points,glyphs,palette){
  const across=24,down=6,pad=Math.ceil(dx*.6)
  const tw=dx*across+2*pad,th=dy*down+2*pad
  const cols=Math.ceil(stride/across),perRow=Math.max(1,Math.floor(w/tw))
  const slots=new Uint32Array(cols*Math.ceil(h/(down*dy)))
  const tiles=[]
  const tileAt=(col,row)=>Math.floor(row/down)*cols+Math.floor(col/across)
  if(!paused&&tw<=w&&th<=h){
   for(const code of points){
    const n=Math.floor(code/10),col=n%stride,row=Math.floor(n/stride)
    const key=tileAt(col,row)
    if(slots[key])continue
    const i=tiles.length
    slots[key]=i+1
    tiles.push({sx:i%perRow*tw,sy:Math.floor(i/perRow)*th,
     x:(col-col%across)*dx-pad,y:(row-row%down)*dy-pad})
   }
  }
  // Dense or small wallpapers are cheaper as a single contiguous image.
  const packedHeight=Math.ceil(tiles.length/perRow)*th
  const packed=tiles.length>0&&packedHeight<h*.8
  if(!paused){
   layer=document.createElement('canvas')
   layer.width=packed?Math.min(tiles.length,perRow)*tw:w
   layer.height=packed?packedHeight:h
  }
  // With motion off there is no reason to allocate a second bitmap.
  const pen=(paused?canvas:layer).getContext('2d')
  pen.font=font(dx)
  pen.textBaseline='top'
  for(const code of points){
   const n=Math.floor(code/10),col=n%stride,row=Math.floor(n/stride),v=code%10
   const tile=packed?tiles[slots[tileAt(col,row)]-1]:null
   pen.fillStyle=palette[v>>1]
   pen.fillText(glyphs[v],col*dx+(tile?tile.sx-tile.x:0),row*dy+(tile?tile.sy-tile.y:0))
  }
  return packed?{tiles,tw,th}:null
 }
 function redraw(){
  if(!grid||canvas.hidden)return
  const ratio=window.devicePixelRatio||1
  let w=Math.round(canvas.clientWidth*ratio),h=Math.round(canvas.clientHeight*ratio)
  if(!w||!h)return
  // Keep normal 4K, ultrawide and 8K displays at native resolution.
  const limit=Math.min(1,8192/w,8192/h,Math.sqrt(34000000/(w*h)))
  w=Math.max(1,Math.round(w*limit));h=Math.max(1,Math.round(h*limit))
  if(layout&&w===canvas.width&&h===canvas.height)return
  release()
  canvas.width=w;canvas.height=h
  const {cells,size,gap,color}=grid
  const bar=grid.bar*ratio*limit
  const scale=(fit==='Fit'?Math.min:Math.max)(w/size[0],h/size[1])*grid.zoom/100
  const left=(w-size[0]*scale)/2
  const top=(h-size[1]*scale)/2-h*grid.lift/100+bar*(grid.top?0.35:-0.35)
  const dx=Math.max(4,Math.round(w/cells.cols)),dy=Math.round(dx*1.68)
  const palette=[.28,.52,.78,1].map(f=>stamp(color.map(v=>Math.round(f*v)),1))
  palette.push(stamp(tint(color,.22),1))
  const glyphs=grid.ramp.map(n=>String.fromCharCode(n))
  const points=[]
  const stride=Math.ceil(w/dx)
  function print(col,row,v){
   if(v&&row>=0&&row*dy<h)points.push((row*stride+col)*10+v)
  }
  // Sample at character centres in the wallpaper's reference coordinates.
  const columns=Array.from({length:stride},(_,i)=>Math.floor(((i+.5)*dx-left)*cells.cols/(scale*size[0])))
  for(let row=0;row*dy<h;row++){
   const y=Math.floor(((row+.5)*dy-top)*cells.rows/(scale*size[1]))
   if(y<0||y>=cells.rows)continue
   for(let col=0;col<stride;col++){
    const x=columns[col]
    if(x>=0&&x<cells.cols)print(col,row,cells.data.charCodeAt(y*cells.cols+x)-48)
   }
  }
  if(grid.band&&bar){
   const rows=Math.ceil(bar/dy)
   for(let i=0;i<rows;i++){
    const row=grid.top?i:Math.ceil(h/dy)-1-i
    for(let col=0;col<stride;col++){
     const density=.49+.18*Math.sin(col*.13+i*.5)+.15*Math.sin(col*.32-i*.87)+.14*Math.cos(col*.057+i)
     print(col,row,Math.min(7,Math.floor(density*(1.1-.75*i/rows)*grid.intensity*.08)))
    }
   }
  }
  canvas.style.backgroundColor='#'+grid.background.toString(16).padStart(6,'0')
  const cache=cacheGlyphs(w,h,dx,dy,stride,points,glyphs,palette)
  layout={w,h,bar,dx,dy,stride,cache,points:grid.flicker&&!paused?new Uint32Array(points):[],palette,x:left+gap[0]*scale,y:top+gap[1]*scale,
   light:tint(color,.35),hot:tint(color,.7)}
  const ctx=canvas.getContext('2d')
  ctx.font=font(dx);ctx.textBaseline='top'
  paint(performance.now())
  if(paused)release()
 }
 function paint(now){
  const c=canvas.getContext('2d')
  const {w,h,bar,dx,dy,stride,points,palette,x,y,light,hot}=layout
  const t=paused?0:(now-started)/1000
  const phase=t*grid.speed/1100%1
  const band=phase<.45?x*phase/.45:phase<.9?w-(w-x)*(phase-.45)/.45:-w
  // Reuse the transparent glyph layer as the mask for both moving lights.
  if(layout.cache){
   const {tiles,tw,th}=layout.cache
   c.clearRect(0,0,w,h)
   for(const t of tiles)c.drawImage(layer,t.sx,t.sy,tw,th,t.x,t.y,tw,th)
  }else if(layer){
   c.globalCompositeOperation='copy'
   c.drawImage(layer,0,0)
  }
  c.globalCompositeOperation='source-atop'
  if(grid.glow&&phase<.9&&!paused){
   const r=w*.12
   const beam=c.createLinearGradient(band-r,0,band+r,0)
   beam.addColorStop(0,stamp(light,0))
   beam.addColorStop(.5,stamp(light,.005*grid.glow))
   beam.addColorStop(1,stamp(light,0))
   c.fillStyle=beam;c.fillRect(band-r,0,2*r,h)
  }
  if(mouse&&grid.mouse){
   const a=Math.exp(-(now-mouse.time)/2200)
   const r=w*.09
   const glow=c.createRadialGradient(mouse.x,mouse.y,0,mouse.x,mouse.y,r)
   glow.addColorStop(0,stamp(hot,.7*a));glow.addColorStop(1,stamp(hot,0))
   c.fillStyle=glow;c.fillRect(mouse.x-r,mouse.y-r,r*2,r*2)
   if(a<.01)mouse=null
  }
  c.globalCompositeOperation='source-over'
  if(points.length&&Math.random()<.006*grid.flicker){
   const code=points[Math.floor(Math.random()*points.length)]
   const n=Math.floor(code/10)
   const chars='01#$%&@*+=<>/|{}[];:'
   flashes.push({col:n%stride,row:Math.floor(n/stride),color:palette[Math.min(4,((code%10)>>1)+1)],
    char:chars[Math.floor(Math.random()*chars.length)],until:now+120+Math.random()*180})
  }
  for(let i=flashes.length-1;i>=0;i--){
   const f=flashes[i]
   if(now>=f.until){flashes.splice(i,1);continue}
   c.clearRect(f.col*dx,f.row*dy,dx,dy)
   c.fillStyle=f.color;c.fillText(f.char,f.col*dx,f.row*dy)
  }
  if(grid.spark){
   const near=Math.exp(-(((band-x)/(w*.05))**2))
   const heat=Math.min(1,.25+.15*Math.sin(t*1.3)+.9*near)
   const r=dx*(6+10*heat)*3
   const spark=c.createRadialGradient(x,y,0,x,y,r)
   spark.addColorStop(0,'rgba(255,255,255,'+.35*heat+')')
   spark.addColorStop(.25,stamp(light,.22*heat));spark.addColorStop(1,stamp(grid.color,0))
   c.fillStyle=spark;c.fillRect(x-r,y-r,2*r,2*r)
   c.fillStyle='rgba(255,255,255,'+(.5+.5*heat)+')'
   c.fillText(heat>.7?'@':'*',x-dx/2,y-dy/2)
   if(heat>.6){
    c.fillStyle=stamp(hot,.6*heat)
    for(let i=0;i<6;i++){
     const angle=Math.random()*2*Math.PI,d=r*(.2+Math.random()/3)
     c.fillText(Math.random()<.5?'+':'.',x+Math.cos(angle)*d,y+Math.sin(angle)*d*.7)
    }
   }
  }
  if(grid.bar_glow&&bar){
   const edge=grid.top?0:h,end=edge+(grid.top?1:-1)*bar*1.6
   const halo=c.createLinearGradient(0,edge,0,end)
   halo.addColorStop(0,stamp(grid.color,.0024*grid.intensity*(.85+.15*Math.sin(.6*t))))
   halo.addColorStop(1,stamp(grid.color,0))
   c.fillStyle=halo;c.fillRect(0,edge,w,end-edge)
  }
 }
 function nextFrame(){
  slowTimer=0
  if(!paused&&grid)frame=requestAnimationFrame(tick)
 }
 function tick(now){
  if(paused||!grid)return
  if(layout&&now-last>=32){paint(now);last=now}
  // After 12 seconds keep pulses moving at about 12 fps without waking
  // on every display refresh. Pointer movement restores the usual cadence.
  if(now>=slowAfter&&(!mouse||now-mouse.time>=1500)){
   slowTimer=setTimeout(nextFrame,75)
  }else nextFrame()
 }
 function resize(){
  clearTimeout(resizeTimer)
  if(grid)resizeTimer=setTimeout(redraw,100)
 }
 const observer=new ResizeObserver(resize)
 function show(data,animated,fitMode,lowPower){
  pause()
  observer.disconnect()
  clearTimeout(resizeTimer)
  window.removeEventListener('resize',resize)
  window.removeEventListener('pointermove',point)
  grid=data||null
  canvas.hidden=!grid
  if(!grid){
   if(canvas.width!==1||canvas.height!==1)canvas.width=canvas.height=1
   return
  }
  fit=fitMode
  paused=!animated
  started=last=performance.now()
  slowAfter=lowPower?started+12000:Infinity
  redraw()
  observer.observe(canvas)
  window.addEventListener('resize',resize)
  if(animated){
   if(grid.mouse)window.addEventListener('pointermove',point,{passive:true})
   frame=requestAnimationFrame(tick)
  }
 }
 return {show}
})()
