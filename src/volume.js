// Attenuate or boost (up to 200%) relative to each media element's own volume.
// Never change system audio or the volume setting in a different WebView.
(()=>{
 const key=Symbol.for("naut.tabVolume")
 const gain=Math.min(2,Math.max(0,VOLUME_LEVEL/100))
 function apply(win,gain){
  try{
   const doc=win.document
   if(doc[key]){doc[key](gain);return}
   if(gain===1)return
   let factor=gain
   let audioCtx=null
   const originals=new WeakMap()
   const boosted=new WeakMap()
   const ensureBoost=media=>{
    let entry=boosted.get(media)
    if(entry)return entry
    const Ctx=win.AudioContext||win.webkitAudioContext
    if(!Ctx)return null
    try{
     // Protected media and cross-origin streams without CORS can turn
     // silent if permanently attached to a MediaElementAudioSourceNode.
     if(media.mediaKeys||media.srcObject)return null
     const url=media.currentSrc||media.src
     if(url&&!media.crossOrigin){
      const source=new URL(url,doc.baseURI)
      if(source.protocol!=='data:'&&source.origin!==win.location.origin)return null
     }
     audioCtx??=new Ctx()
     if(audioCtx.state==='suspended'){
      audioCtx.resume().then(()=>{
       if(factor>1&&!media.paused&&audioCtx.state==='running')adjust(media)
      }).catch(()=>{})
      return null
     }
     const src=audioCtx.createMediaElementSource(media)
     const node=audioCtx.createGain()
     src.connect(node).connect(audioCtx.destination)
     entry={node}
     boosted.set(media,entry)
     return entry
    }catch{return null}
   }
   const proto=win.HTMLMediaElement.prototype
   const volume=Object.getOwnPropertyDescriptor(proto,'volume')
   const play=proto.play
   const tracked=new Set()
   // A long feed can create thousands of transient players between volume
   // changes. Release tracking records as each old player is collected.
   const retired=new FinalizationRegistry(ref=>tracked.delete(ref))
   const track=media=>{
    const ref=new WeakRef(media)
    tracked.add(ref)
    retired.register(media,ref)
   }
   const adjust=(media,starting=false)=>{
    if(!(media instanceof win.HTMLMediaElement))return
    let entry=originals.get(media)
    if(!entry)track(media)
    if(!entry||Math.abs(media.volume-entry.last)>.00001)entry={base:media.volume}
    if(factor<=1){
     const level=Math.min(1,Math.max(0,entry.base*factor))
     if(Math.abs(media.volume-level)>.00001)volume.set.call(media,level)
     const b=boosted.get(media)
     if(b)b.node.gain.value=1
    }else{
     if(Math.abs(media.volume-entry.base)>.00001)volume.set.call(media,entry.base)
     // A paused video or a muted thumbnail needs no new audio graph.
     // Install it at play or unmute, preserving existing graph connections.
     const b=boosted.get(media)||(!media.muted&&(starting||!media.paused)&&ensureBoost(media))
     if(b){
      if(audioCtx?.state==='suspended')audioCtx.resume().catch(()=>{})
      b.node.gain.value=factor
     }
    }
    entry.last=media.volume
    originals.set(media,entry)
   }
   // Media events are queued. Set the output before native play(), including
   // for detached Audio objects, and scale player volume restores synchronously.
   function start(...args){
    adjust(this,true)
    return play.apply(this,args)
   }
   function setVolume(value){
    const base=+value
    if(!(base>=0&&base<=1)||!(this instanceof win.HTMLMediaElement))
     return volume.set.call(this,base)
    const level=base*Math.min(1,factor)
    volume.set.call(this,level)
    if(!originals.has(this))track(this)
    originals.set(this,{base,last:this.volume})
   }
   if(volume?.configurable&&volume.set){
    Object.defineProperty(proto,'volume',{...volume,set:setVolume})
   }
   if(Object.getOwnPropertyDescriptor(proto,'play')?.writable)proto.play=start
   const listen=e=>adjust(e.target)
   const events=['pointerdown','loadstart','play','loadedmetadata','volumechange']
   for(const name of events)doc.addEventListener(name,listen,true)
   const frame=e=>{
    if(e.target instanceof win.HTMLIFrameElement)apply(e.target.contentWindow,factor)
   }
   doc.addEventListener('load',frame,true)
   const update=next=>{
    factor=next
    for(const ref of tracked){
     const media=ref.deref()
     if(!media)tracked.delete(ref)
     else if(!media.isConnected||media.getRootNode()!==doc)adjust(media)
    }
    doc.querySelectorAll('audio,video').forEach(media=>adjust(media))
    for(let i=0;i<win.frames.length;i++)apply(win.frames[i],next)
    if(next===1&&!audioCtx){
     for(const name of events)doc.removeEventListener(name,listen,true)
     doc.removeEventListener('load',frame,true)
     if(proto.play===start)proto.play=play
     if(Object.getOwnPropertyDescriptor(proto,'volume')?.set===setVolume)
      Object.defineProperty(proto,'volume',volume)
     delete doc[key]
    }
   }
   // Pop-out controls edit the source level. Reading the scaled output
   // back as input would apply the master gain again on every unmute.
   update.sourceLevel=media=>{
    const entry=originals.get(media)
    return entry&&Math.abs(media.volume-entry.last)<=.00001?entry.base:media.volume
   }
   doc[key]=update
   update(gain)
  }catch{}
 }
 apply(window,gain)
})()
