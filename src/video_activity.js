// The Rust host supplies the progress module only for non-private views.
// Activity hints also keep muted, non-looping playback awake in private tabs.
;(function(install,musicSites){
 const mark=Symbol.for('naut.vpInstalled')
 if(window[mark])return
 window[mark]=true
 const isTop=window===window.top
 const youtubeSite=/^(?:(?:www|m)\.)?youtube\.com$/i.test(location.hostname)
 const onFeed=()=>youtubeSite&&/^\/(?:$|(?:feed|results|shorts)(?:\/|$))/.test(location.pathname)
 // A regular tab can navigate to a different host without replacing its
 // WebView. Decide for each document, including back and forward navigation.
 const report=install&&(!isTop||!musicSites.includes(location.hostname))?install(isTop,onFeed):null
 let lastActivity=-Infinity
 function signal(){
  const now=performance.now()
  if(now-lastActivity<8000)return
  lastActivity=now
  if(isTop){
   try{window.ipc?.postMessage('naut-video-active')}catch{}
  }else window.top.postMessage({__nautVp:'active'},'*')
 }
 function track(e){
  const v=e.target
  if(!(v instanceof HTMLVideoElement)||v.paused||v.ended||v.muted&&(v.loop||onFeed()))return
  signal()
  report?.(false)
 }
 for(const name of ['playing','timeupdate'])document.addEventListener(name,track,{capture:true,passive:true})
 if(isTop)window.addEventListener('message',e=>{
  if(e.source!==window&&e.data?.__nautVp==='active')signal()
 })
})
