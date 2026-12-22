const engineIcons=/*ENGINE_ICONS*/
const engineDomains={DuckDuckGo:'duckduckgo.com',Brave:'search.brave.com',Google:'google.com',Bing:'bing.com',Startpage:'startpage.com',Wikipedia:'wikipedia.org'}
function engineLogoSrc(name){
 return 'data:image/'+(name==='Startpage'?'png':'x-icon')+';base64,'+engineIcons[name]
}
function toolMenu(button,items,opts={}){
 if(menuAnchor===button){closeMenu();return}
 const r=button.getBoundingClientRect()
 const box=smallMenu(button,r.left,r.bottom+5,opts.width||202,'toolMenu'+(opts.className?' '+opts.className:''))
 button.setAttribute('aria-expanded','true')
 box.setAttribute('role','menu')
 if(opts.heading){
  const head=document.createElement('div')
  head.className='menuHeader'
  head.textContent=opts.heading
  box.append(head)
 }
 for(const item of items){
  const b=box.action('',()=>{closeMenu();item.run()})
  b.setAttribute('role','menuitem')
  if(item.logo){
   const badge=document.createElement('span')
   badge.className='engineBadge'
   const img=document.createElement('img')
   img.alt=''
   img.width=img.height=16
   img.className='engineLogo'
   img.src=engineLogoSrc(item.label)
   badge.append(img)
   b.append(badge)
  }
  const text=document.createElement('span')
  text.className='engineMeta'
  const name=document.createElement('b')
  name.textContent=item.label
  text.append(name)
  if(item.sub){
   const sub=document.createElement('small')
   sub.textContent=item.sub
   text.append(sub)
  }
  b.append(text)
  if(item.selected)b.setAttribute('aria-current','true')
 }
 box.onkeydown=e=>{
  if(!['ArrowDown','ArrowUp'].includes(e.key))return
  e.preventDefault()
  const btns=[...box.querySelectorAll('button')]
  const idx=btns.indexOf(e.target)
  if(e.key==='ArrowDown')btns[(idx+1)%btns.length]?.focus()
  else btns[(idx-1+btns.length)%btns.length]?.focus()
 }
 box.place()
 if(opts.focus){(box.querySelector('[aria-current]')||box.querySelector('button'))?.focus({preventScroll:true})}
}
for(const picker of all('.enginePicker')){
 picker.onclick=e=>{
  const input=picker.form.querySelector('input')
  toolMenu(picker,Array.from($('[data-pref=engine]').options,o=>({
   label:o.value,sub:engineDomains[o.value]||'',logo:engineIcons[o.value],selected:state.prefs.engine===o.value,
   run(){if(o.value!==state.prefs.engine)change('engine',o.value);input.focus()}
  })),{heading:'Search engine',width:236,className:'engineMenu',focus:e.detail===0})
 }
}

// Only user-authored, declarative actions run in the privileged toolbar.
const toolCommands=['new','incognito','history','privacy','player','reload','back','forward','bookmark','zoomin','zoomout','zoomreset','downloads','extensions']
const toolAreas={tab:'.tab',address:'#bar',shortcut:'.tile',toolbar:'#toolbar',menu:'.bookmarkPopup',search:'#search',settings:'#settings'}
function parseTools(raw){
 const config=JSON.parse(raw||'{}')
 if(!config||Array.isArray(config)||typeof config!=='object'||Object.keys(config).some(k=>!['buttons','styles'].includes(k)))throw Error('Use buttons and styles at the top level.')
 const {buttons=[],styles={}}=config
 if(!Array.isArray(buttons)||buttons.length>6)throw Error('Use up to six buttons.')
 const label=s=>typeof s==='string'&&s.trim()&&s.length<=48
 function action(value){
  if(typeof value==='string'&&/^(extension|options):.+/.test(value)){
   const id=value.slice(value.indexOf(':')+1)
   return ()=>{
    const ext=state.extensions?.find(e=>e.id===id)
    if(state.incognito||state.tabs[state.active].private||!ext?.enabled||!ext.runtime_id){
     $('#extensionsBtn').click()
     return
    }
    if(value.startsWith('extension:')&&ext.action)send('extAction',id)
    else if(ext.options)send('extOptions',id)
    else $('#extensionsBtn').click()
   }
  }
  if(value==='extensions')return ()=>send('settingsSection','puzzle')
  if(toolCommands.includes(value))return ()=>value==='downloads'?toggleDownloads():send(value)
  if(typeof value==='string'&&/^https:\/\//i.test(value)){
   const url=validateQuickUrl(value)
   return ()=>send('open',url)
  }
  throw Error('Expected a command or HTTPS link.')
 }
 function handler(value){
  if(!Array.isArray(value))return action(value)
  if(!value.length||value.length>24)throw Error('Menus take 1–24 items.')
  const items=value.map(item=>{
   if(!label(item.label))throw Error('Give each menu item a label.')
   return {label:item.label,run:action(item.action)}
  })
  return b=>toolMenu(b,items)
 }
 const nodes=buttons.map(spec=>{
  if(!label(spec.label))throw Error('Give each button a label.')
  const b=document.createElement('button')
  b.type='button';b.className='icon';b.title=spec.label;b.setAttribute('aria-label',spec.label)
  if(typeof spec.icon!=='string'||!spec.icon||spec.icon.length>32)throw Error('Choose an icon or emoji.')
  if(Object.hasOwn(paths,spec.icon))b.innerHTML=icon(spec.icon)
  else b.textContent=Array.from(spec.icon).slice(0,2).join('')
  const click=handler(spec.click),right=handler(spec.right??spec.click)
  if(Array.isArray(spec.click))b.setAttribute('aria-haspopup','menu')
  function run(fn){
   const menu=fn===click?spec.click:spec.right??spec.click
   if(menuAnchor!==b||!Array.isArray(menu))closeMenu()
   fn(b)
  }
  b.onkeydown=e=>{
   if(e.key==='ArrowDown'){e.preventDefault();run(Array.isArray(spec.click)?click:right)}
  }
  b.onclick=()=>run(click)
  b.oncontextmenu=e=>{e.preventDefault();run(right)}
  return b
 })
 let css=''
 for(const [area,rules] of Object.entries(styles)){
  if(!Object.hasOwn(toolAreas,area))throw Error('Unknown style area '+area)
  for(const [prop,value] of Object.entries(rules)){
   const color=['background-color','color','border-color'].includes(prop)&&/^#[0-9a-f]{6}$/i.test(value)
   const size=prop==='border-radius'&&/^(\d|[12]\d|30)px$/.test(value)
   if(typeof value!=='string'||!(color||size))throw Error('Use hex colors or a radius from 0px to 30px.')
   css+=toolAreas[area]+'{'+prop+':'+value+'!important}'
  }
 }
 return {nodes,css}
}
function setupToolbarEditor(page){
 page.insertAdjacentHTML('beforeend','<h2 class="sectionHeading">Custom toolbar</h2><div class="group"><div class="row"><div id="toolEditor"><h3>Toolbar buttons and styles</h3><p>Use JSON to add buttons. Set click and right to a command, HTTPS link or list of menu items. Use an icon name or emoji. Choose Add button on an installed extension to insert its action here.</p><details><summary>Commands and styles</summary><p></p></details><textarea spellcheck="false" aria-label="Toolbar JSON" maxlength="16384" placeholder="{}"></textarea><button class="outline">Example</button> <button class="outline">Reset</button> <button class="primary outline">Apply</button> <output role="status"></output></div></div></div>')
 const el=$('#toolEditor'),input=el.querySelector('textarea'),out=el.querySelector('output')
 el.querySelector('details p').textContent=toolCommands.join(', ')+'. Style areas include '+Object.keys(toolAreas).join(', ')+'. Use color, background-color, border-color or border-radius. Icons include '+Object.keys(paths).join(', ')+'.'
 const [example,reset,apply]=el.querySelectorAll('button')
 example.onclick=()=>{input.value=JSON.stringify({buttons:[{label:'Browse',icon:'globe',click:'new',right:[{label:'History',action:'history'},{label:'Search',action:'https://duckduckgo.com/'}]}],styles:{address:{'border-radius':'8px'}}},null,2);out.textContent=''}
 reset.onclick=()=>{input.value='';out.textContent='Apply to reset'}
 input.oninput=()=>out.textContent=''
 apply.onclick=()=>{
  try{
   const raw=input.value.trim()
   if(new TextEncoder().encode(raw).length>16384)throw Error('Keep the configuration under 16 KB.')
   parseTools(raw)
   change('toolbar_config',raw)
   out.textContent='Valid configuration'
  }catch(e){out.textContent=e.message}
 }
}
let appliedTools
function renderCustomTools(raw){
 if(raw===appliedTools)return
 const host=$('#customTools')
 if(host.contains(menuAnchor))closeMenu()
 let tools
 try{tools=parseTools(raw)}catch(e){tools=parseTools('');$('#toolEditor output').textContent=e.message}
 const style=document.createElement('style')
 style.textContent=tools.css
 host.replaceChildren(style,...tools.nodes)
 host.hidden=!tools.nodes.length
 $('#toolEditor textarea').value=raw
 appliedTools=raw
 fitBookmarks()
}
