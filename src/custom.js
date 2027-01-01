let customStyles=[]
function paintColours(p){
 const style=document.body.style
 document.body.classList.toggle('blackChrome',p.theme==='Custom'&&/^#([0-9a-f]{2})\1\1$/i.test(p.base_colour)&&parseInt(p.base_colour.slice(1,3),16)<=18)
 if(p.theme!=='Custom'){
  for(const key of customStyles)style.removeProperty(key)
  customStyles=[]
  return
 }
 const vars=palette(p.base_colour,p.accent_colour)
 customStyles=Object.keys(vars)
 for(const [key,value] of Object.entries(vars))style.setProperty(key,value)
}
function buildCustom(page){
 const card=document.createElement('div')
 card.className='group customCard'
 card.innerHTML='<div class="row"><button class="outline" id="useColours">Custom colours</button><div class="colours"></div></div>'
 const edits=card.querySelector('.colours')
 for(const [key,label] of [['base_colour','Base'],['accent_colour','Accent']]){
  const wrap=document.createElement('label')
  wrap.innerHTML=label+'<input type="color" aria-label="'+label+' colour" data-pref="'+key+'"><output></output>'
  const picker=wrap.querySelector('input')
  const preview=()=>{
   const prefs={...state.prefs,theme:'Custom',[key]:picker.value}
   paintColours(prefs)
   picker.nextElementSibling.textContent=picker.value.toUpperCase()
   return prefs
  }
  picker.oninput=preview
  picker.onchange=()=>{preview();send('settings',JSON.stringify({theme:'Custom',[key]:picker.value}))}
  edits.append(wrap)
 }
 card.querySelector('button').onclick=()=>change('theme','Custom')
 page.append(card)
}
function pictureControls(){
 const card=document.createElement('div')
 card.className='pictureCard'
 card.innerHTML='<div class="pictureActions"><img id="previewImage" alt="Background preview" hidden><div><div class="pictureButtons"><button class="outline" id="choosePicture">Choose image…</button><button id="removePicture" hidden>Remove</button></div><p id="imageNote"></p></div></div>'+
 '<div id="pictureOptions" hidden><select aria-label="Image sizing" data-pref="picture_fit"><option>Fill</option><option>Fit</option></select><label>Dim <input type="range" min="0" max="85" data-pref="picture_dim"><output></output></label></div>'
 card.querySelector('#choosePicture').onclick=()=>send('choosePicture')
 card.querySelector('#removePicture').onclick=()=>send('removePicture')
 card.querySelector('select').onchange=e=>change('picture_fit',e.target.value)
 const dim=card.querySelector('input')
 dim.oninput=()=>dimPicture(+dim.value)
 dim.onchange=()=>change(dim.dataset.pref,+dim.value)
 return card
}
function dimPicture(value){
 document.body.style.setProperty('--brightness',(100-value)+'%')
 if(settingsBuilt)$('#pictureOptions output').textContent=value+'%'
}
function applyCustom(s){
 const p=s.prefs,has=!!s.picture,active=has&&p.wallpaper==='Picture'
 paintColours(p)
 $('#picture').hidden=!active
 const dimKey=p.wallpaper==='Desktop'?'desktop_dim':'picture_dim'
 dimPicture(p[dimKey]??0)
 document.body.style.setProperty('--picture-fit',p.picture_fit==='Fit'?'contain':'cover')
 if(!settingsBuilt)return
 $('#useColours').setAttribute('aria-pressed',p.theme==='Custom')
 for(const c of all('.colours input'))c.nextElementSibling.textContent=p[c.dataset.pref].toUpperCase()
 $('#previewImage').hidden=$('#removePicture').hidden=!has
 $('#pictureOptions').hidden=!active
 $('#choosePicture').disabled=$('#removePicture').disabled=!!s.processing
 $('#choosePicture').textContent=s.processing?'Preparing…':has?'Change image…':'Choose image…'
 $('[data-pref=wallpaper] option[value=Picture]').disabled=!has
 $('#imageNote').textContent=has?'Saved on this PC. Removing it leaves your original file untouched.':'JPG, PNG or WebP up to 32 MB. Saved on this PC.'
 $('#pictureOptions input').dataset.pref=dimKey
}
function tintHeader(s){
 const t=s.tabs[s.active],header=$('header')
 const colour=s.prefs.match_site&&!settingsActive(s)&&(t.url?t.colour:homeColour(s))
 const key=typeof colour==='string'&&/^#[a-fA-F0-9]{6}$/.test(colour)?colour:''
 if(header.dataset.tint===key)return
 header.dataset.tint=key
 // Menus are siblings of the header, including menus created after navigation.
 const body=document.body
 if(!key){
  delete body.dataset.siteScheme
  body.removeAttribute('data-site-tonal')
  body.style.removeProperty('--site-bg')
  body.style.removeProperty('--site-danger')
  return
 }
 const value=luminance(key),light=value>.179
 body.dataset.siteScheme=light?'light':'dark'
 body.style.setProperty('--site-bg',key)
 // Bright saturated colours can be nearly as luminous as white. Keep
 // more separation on them while leaving near-white pages neutral.
 const middle=value>.035&&value<.52
 const rgb=key.slice(1).match(/../g).map(v=>parseInt(v,16))
 const vivid=light&&Math.max(...rgb)-Math.min(...rgb)>64
 body.toggleAttribute('data-site-tonal',middle||vivid)
 body.style.setProperty('--site-danger',middle?'var(--site-ink)':light?'#700017':'#ffbcc4')
}
