// Only inspect the site's advertised icons on an existing, regular shortcut visit.
(async()=>{
 const links=[...document.querySelectorAll('head link[rel~="icon"],head link[rel^="apple-touch-icon"]')]
 const rank=link=>Math.max(link.rel.includes('apple')?180:0,link.type==='image/svg+xml'?144:0,...Array.from(link.sizes,x=>parseInt(x)||0))
 const best=links.filter(link=>link.href&&rank(link)>=48&&new URL(link.href).origin===location.origin)
   .sort((a,b)=>rank(b)-rank(a))[0]
 if(!best)return
 const img=new Image()
 img.referrerPolicy='no-referrer'
 img.crossOrigin='anonymous'
 img.src=best.href
 await img.decode()
 const edge=Math.min(144,img.naturalWidth,img.naturalHeight)
 if(edge<48||img.naturalWidth!==img.naturalHeight)return
 const canvas=document.createElement('canvas')
 canvas.width=canvas.height=edge
 const ctx=canvas.getContext('2d')
 ctx.imageSmoothingQuality='high'
 ctx.drawImage(img,0,0,edge,edge)
 return canvas.toDataURL().split(',')[1]
})().catch(()=>null)
