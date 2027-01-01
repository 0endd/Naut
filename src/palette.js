// Keep user colours as six-digit hex values. Derive the rest of the palette
// here, so light and dark base colours can share the same controls.
function luminance(hex){
 const rgb=hex.slice(1).match(/../g).map(v=>parseInt(v,16)/255)
   .map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4)
 return .2126*rgb[0]+.7152*rgb[1]+.0722*rgb[2]
}
function palette(base,accent){
 const luminanceBase=luminance(base)
 const light=luminanceBase>.179
 const ink=light?'#000000':'#ffffff'
 const shade=light?'#ffffff':'#000000'
 const mix=(a,b,n)=>'color-mix(in srgb,'+a+' '+n+'%,'+b+')'
 const contrast=(luminance(accent)+.05)/(luminanceBase+.05)
 const readable=Math.max(contrast,1/contrast)>4.5?accent:mix(ink,accent,78)
 // Mid-tones need to move away from the lettering to preserve contrast.
 const middle=luminanceBase>.045&&luminanceBase<.36
 const tab=amount=>mix(base,middle?shade:ink,100-(middle?amount*1.5:amount))
 return {
  '--strip':base,'--bar':mix(base,shade,90),'--surface':mix(base,shade,94),
  '--field':mix(base,shade,80),'--text':ink,'--sub':mix(ink,base,84),
  '--resting-tab':tab(9),'--hover-tab':tab(16),
  '--line':mix(ink,'transparent',15),'--hover':mix(ink,'transparent',9),
  '--accent':readable,'--picked':accent,'--on-picked':luminance(accent)>.179?'black':'white',
  'color-scheme':light?'light':'dark'
 }
}
