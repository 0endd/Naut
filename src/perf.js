// Synthetic controls-view benchmark. No websites are loaded.
(()=>{
 try{
  const sample=STATE
  update(sample)
  const backdrop=$('canvas')
  const result={
   viewport:[innerWidth,innerHeight],
   backdropPixels:backdrop.width*backdrop.height,
   skyAnimations:[...all('.sky>*')].filter(el=>getComputedStyle(el).animationName!=='none').length
  }
  const measure=(times,work)=>{
   const runs=[]
   for(let pass=0;pass<6;pass++){
    const start=performance.now()
    for(let i=0;i<times;i++)work(i)
    void document.body.offsetWidth
    if(pass)runs.push(performance.now()-start)
   }
   return +runs.sort((a,b)=>a-b)[2].toFixed(2)
  }
  const tabs=Array.from({length:3},(_,i)=>({...sample.tabs[0],id:i+1,title:'Example '+i,url:'https://site'+i+'.invalid/'}))
  const s={...sample,panel:'',prefs:{...sample.prefs,motion:false},tabs}
  update(s)
  catalog([Array.from({length:20},(_,i)=>['Folder '+i]),[],Array.from({length:20},(_,i)=>i),null])
  result.title100=measure(100,i=>update({...s,tabs:tabs.map((t,k)=>k===1?{...t,title:'Updated '+i}:t)}))
  result.select60=measure(60,i=>update({...s,active:i%3}))
  const many=Array.from({length:24},(_,i)=>({...tabs[0],id:i+1,title:'Example '+i,url:'https://site'+i+'.invalid/'}))
  const large={...s,tabs:many}
  update(large)
  result.largeTitle100=measure(100,i=>update({...large,tabs:many.map((t,k)=>k===5?{...t,title:'Updated '+i}:t)}))
  result.largeSelect60=measure(60,i=>update({...large,active:i%24}))
  // Compare the same track change in the same WebView. Include decoding the
  // JSON and painting the tab, but exclude Rust and process transfer time.
  update(large)
  const tracks=['First track','Second track'].map(title=>({...many[5],title}))
  const full=tracks.map(t=>JSON.stringify({tabs:many.map((v,k)=>k===5?t:v)}))
  const delta=tracks.map(t=>JSON.stringify([[5,t]]))
  result.fullTracks500=measure(500,i=>receiveFrame(null,JSON.parse(full[i%2]),null,null))
  result.rustTracks500=measure(500,i=>receiveBackground(JSON.parse(delta[i%2])))
  if(slots.get(6).previousTab.title!=='Second track')throw Error('stale title')
  update(s)
  result.fit100=measure(100,()=>fitBookmarks())
  const banner=document.createElement('div')
  banner.style.cssText='position:fixed;inset:0 0 auto;height:45px;background:#254061;z-index:100'
  document.body.append(banner)
  result.sample100=measure(100,()=>{const color=SAMPLE_CODE
   if(color!=='#254061')throw Error('wrong colour')})
  banner.remove()
  const target=$('.slot[data-id="2"]')
  const burst=()=>{for(let i=0;i<100;i++)target.dispatchEvent(new WheelEvent('wheel',{deltaY:i%2?100:-100,bubbles:true}))}
  burst()
  setTimeout(()=>send('perf',JSON.stringify(result)),150)
 }catch(e){send('perf',String(e)+' '+e.stack)}
})()
