// Runs inside the source page alongside the pop-out. Keep only one
// thumbnail sheet or one paused decoder, created on demand.
function videoPreview(){
 const canvas=el('canvas','seekFrame',seekTip)
 canvas.width=192;canvas.height=108;canvas.hidden=true
 let context,pending=0,expire=0,image,decoder,source='',wanted=null,board
 function release(){
  if(!w.closed){w.clearTimeout(pending);w.clearTimeout(expire)}
  pending=expire=0
  if(image){image.onload=image.onerror=null;image.removeAttribute('src');image=null}
  if(decoder){
   decoder.onloadedmetadata=decoder.onseeked=decoder.onerror=null
   decoder.removeAttribute('src');decoder.load();decoder=null
  }
  source='';board=null
 }
 function hide(){
  wanted=null
  canvas.hidden=true
  w.clearTimeout(pending);pending=0
  w.clearTimeout(expire)
  expire=w.setTimeout(release,500)
 }
 function draw(frame,x,y,width,height){
  if(!wanted||media.currentSrc!==source||!width||!height||cleaned||w.closed)return
  context??=canvas.getContext('2d',{alpha:false})
  if(!context)return
  w.clearTimeout(expire)
  expire=w.setTimeout(release,2000)
  const scale=Math.min(canvas.width/width,canvas.height/height)
  const a=width*scale,b=height*scale
  try{
   context.fillStyle='black'
   context.fillRect(0,0,canvas.width,canvas.height)
   context.drawImage(frame,x,y,width,height,(canvas.width-a)/2,(canvas.height-b)/2,a,b)
   canvas.hidden=false
  }catch{canvas.hidden=true}
 }
 // Use the thumbnail sheet advertised by the current YouTube player.
 // Ignore missing, malformed, stale or unrelated player responses.
 function youtubeSheet(){
  if(!/(^|\.)youtube\.com$/.test(location.hostname))return
  const player=media.closest('#movie_player')
  if(!player||player.classList.contains('ad-showing'))return
  const data=player.getPlayerResponse?.()
  const id=player.getVideoData?.()?.video_id
  if(id&&data?.videoDetails?.videoId!==id)return
  const spec=data?.storyboards?.playerStoryboardSpecRenderer?.spec
  if(typeof spec!=='string'||spec.length>16384)return
  const [base,...levels]=spec.split('|')
  const root=new URL(base)
  if(root.protocol!=='https:'||!root.hostname.endsWith('.ytimg.com')||!root.pathname.startsWith('/sb/'))return
  let best
  levels.forEach((entry,i)=>{
   const parts=entry.split('#'),[width,height,count,cols,rows,ms]=parts.slice(0,6).map(Number)
   if(parts.length<8||![width,height,count,cols,rows].every(n=>Number.isSafeInteger(n)&&n>0)||
      width>240||width*cols>4096||height*rows>4096||!Number.isFinite(ms)||ms<0)return
   if(best&&best.width>=width)return
   const url=base.replaceAll('$L',String(i)).replaceAll('$N',()=>parts[6])
   best={width,height,count,cols,rows,ms,url,signature:parts[7]}
  })
  return best
 }
 function sprite(seconds,duration){
  const {count,cols,rows,ms,url,signature}=board
  const index=Math.min(count-1,Math.floor(ms?seconds*1000/ms:seconds/duration*count))
  const sheet=new URL(url.replaceAll('$M',String(Math.floor(index/(cols*rows)))))
  if(signature)sheet.searchParams.set('sigh',signature)
  const cell=index%(cols*rows)
  if(!image||image.src!==sheet.href){
   if(image)image.onload=null
   image=new w.Image()
   image.referrerPolicy='no-referrer'
   image.onload=()=>{if(wanted&&board)sprite(wanted.seconds,wanted.duration)}
   image.src=sheet.href
   return
  }
  if(!image.complete)return
  const width=image.naturalWidth/cols,height=image.naturalHeight/rows
  draw(image,(cell%cols)*width,Math.floor(cell/cols)*height,width,height)
 }
 function seekFrame(){
  if(!decoder||!wanted||decoder.seeking||!Number.isFinite(decoder.duration)||decoder.duration<=0)return
  const target=Math.min(wanted.seconds,Math.max(0,decoder.duration-.05))
  if(decoder.readyState>=2&&Math.abs(decoder.currentTime-target)<.08){
   draw(decoder,0,0,decoder.videoWidth,decoder.videoHeight)
   return
  }
  // Some decoders land on a nearby keyframe. Do not start an endless
  // seek loop if its actual timestamp differs from the requested time.
  const request=wanted,video=decoder
  video.onseeked=()=>{
   if(decoder!==video||!wanted)return
   if(request!==wanted){seekFrame();return}
   if(video.readyState>=2)draw(video,0,0,video.videoWidth,video.videoHeight)
  }
  try{video.currentTime=target}catch{canvas.hidden=true}
 }
 function render(){
  pending=0
  if(!wanted||cleaned||w.closed||media.mediaKeys)return
  try{
   const src=media.currentSrc
   if(source!==src){release();source=src}
   if(!expire)expire=w.setTimeout(release,4000)
   board??=youtubeSheet()||false
   if(board){sprite(wanted.seconds,wanted.duration);return}
   if(media.srcObject||/(^|\.)youtube\.com$/.test(location.hostname)||!/^(https?:|blob:|data:video\/)/i.test(src)||/\.m3u8|\.mpd(?:$|\?)/i.test(src))return
   if(!decoder){
    decoder=d.createElement('video')
    decoder.muted=true;decoder.playsInline=true;decoder.preload='metadata'
    if(media.crossOrigin!==null)decoder.crossOrigin=media.crossOrigin
    decoder.onloadedmetadata=seekFrame
    decoder.onerror=()=>{canvas.hidden=true}
    decoder.src=src
   }else seekFrame()
  }catch{canvas.hidden=true}
 }
 function show(seconds,duration){
  if(wanted&&wanted.seconds===seconds&&wanted.duration===duration&&source===media.currentSrc)return
  if(!wanted||media.currentSrc!==source||Math.abs(wanted.seconds-seconds)>Math.max(12,duration*.05))canvas.hidden=true
  wanted={seconds,duration}
  w.clearTimeout(expire);expire=0
  expire=w.setTimeout(release,4000)
  if(!pending)pending=w.setTimeout(render,image?32:decoder?70:140)
 }
 return {show,hide,release}
}
