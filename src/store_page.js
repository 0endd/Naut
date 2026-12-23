// WebView2 cannot download from the Chrome Web Store, so Naut cancels that download
// and installs the extension itself. Give the store page Naut's result instead of
// the cancelled download, which it would report as an error.
;(()=>{
 if(location.hostname!=='chromewebstore.google.com'||window!==top)return
 const store=globalThis.chrome?.webstorePrivate
 if(!store)return
 // Naut stops its own download after 60 seconds.
 const nautResult=()=>new Promise(resolve=>{
  const done=e=>{
   clearTimeout(timer)
   removeEventListener('naut-store-result',done)
   resolve(e?.detail===true)
  }
  const timer=setTimeout(done,70000)
  addEventListener('naut-store-result',done)
 })
 // Extension callbacks read their error from chrome.runtime.lastError.
 const failWith=(message,callback)=>{
  const runtime=chrome.runtime
  Object.defineProperty(runtime,'lastError',{value:{message},configurable:true})
  try{callback()}finally{delete runtime.lastError}
 }
 for(const name of ['completeInstall','completeInstallWithCV']){
  const original=store[name]
  if(typeof original!=='function')continue
  store[name]=(...args)=>{
   const callback=typeof args.at(-1)==='function'?args.pop():null
   const naut=nautResult()
   const install=new Promise((resolve,reject)=>original.call(store,...args,()=>{
    const failure=chrome.runtime?.lastError?.message
    if(!failure)resolve()
    else if(!/download/i.test(failure))reject(Error(failure))
    else naut.then(installed=>installed?resolve():reject(Error('Naut could not add this extension.')))
   }))
   if(!callback)return install
   install.then(()=>callback(),error=>failWith(error.message,callback))
  }
 }
})()
