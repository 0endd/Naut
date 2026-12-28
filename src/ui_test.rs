use super::*;
use tao::platform::windows::EventLoopBuilderExtWindows;

// Exercise the packaged HTML and real WebView2 without showing a window or opening sites.
#[test]
fn toolbar_editor_and_tabs() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut events = EventLoopBuilder::<Msg>::with_user_event()
        .with_any_thread(true)
        .build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let proxy = events.create_proxy();
    let mut ctx = WebContext::new(Some(temp.path().join("Runtime")));
    let picture = temp.path().join(wallpaper::NAME);
    image::RgbImage::from_pixel(110, 60, image::Rgb([50, 140, 200])).save(&picture)?;
    let test_icons = icons::Icons::from([("https://example.org".into(),
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=".into())]);
    let ui = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_incognito(true)
        .with_initialization_script(r#"window.addEventListener('error', e => window.ipc?.postMessage(JSON.stringify(['bootError', String(e.message)])));"#)
        .with_bounds(rect(0, 0, 1379, 810))
        .with_ipc_handler(move |req| {
            if let Ok((op, arg)) = serde_json::from_str::<(String, String)>(req.body()) {
                send(&proxy, &op, &arg)
            }
        })
        .with_custom_protocol("naut".into(), move |_, request| {
            if request.uri().path() == icons::ICON_PATH {
                return icons::response(&test_icons, request.uri());
            }
            wallpaper::response(&picture, request.uri().path())
        })
        .with_html(ui_html())
        .build_as_child(&parent)?;
    controls::install_edit_menu(&ui)?;
    let state = json!({"prefs":Settings::default(),"bar":true,"active":0,"tabs":[Tab::new(1)],"panel":"bookmarks","revision":0,"muted":true,
 "counts":[1,0,0],"preview":[0,0,0,0,0],"loginCount":0,"needsImportPassword":false,"importNotes":[],"appBoundCookies":0,"status":"","stream":true,"ubo":true,"warning":"","update":updater::Info::idle()});
    let script=r#"(async()=>{
 try {
   const s=STATE
   const {prefs, ...tabs} = s
   receiveFrame({prefs},tabs)
   receiveFrame(null,{tabs:[{...s.tabs[0],title:"Live title"}]})
   if(state.prefs!==prefs||!$('.slot .tab').textContent.includes('Live title'))throw Error("partial tab frame")
   receiveFrame({prefs:{...prefs,compact:true}},null)
   if(state.tabs[0].title!=="Live title"||!state.prefs.compact)throw Error("partial preferences frame")
   update(s)
   const settingsBtn=$('#toolbar [data-op=privacy]')
   const quickOpen=()=>settingsBtn.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true,button:2}))
   if(quickOpen()||!$('#quickSettings')||$('#quickSettings .quickZoom'))throw Error('new tab quick settings')
   if(all('#quickSettings [role=menuitemcheckbox]').length!==11||all('#quickSettings .quickLinks button').length!==4||!$('#quickSettings').textContent.includes('Memory saver')||!$('#quickSettings [data-toggle=tor]')||!$('#quickSettings [data-toggle=tor_kill_switch]')||!$('#quickSettings .torStatus'))throw Error('quick settings switches')
   quickOpen()
   if($('#quickSettings')||settingsBtn.getAttribute('aria-expanded')!=='false')throw Error('right click to close')
   if(settingsBuilt||$('#pages section')||$('#quickEditor'))throw Error('settings eagerly mounted')
   // The address bar must work before the first visit to Settings.
   const picker=$('#bar .enginePicker')
   picker.querySelector('.pickerLogo img').dispatchEvent(new MouseEvent('click',{bubbles:true,detail:1}))
   const choices=all('.engineMenu button')
   const names=Array.from(choices,b=>b.querySelector('b').textContent)
   if(names.length!==6||$('.engineMenu [aria-current] b')?.textContent!==prefs.engine)throw Error('cold engine picker')
   choices[names.indexOf('Brave')].click()
   if($('.engineMenu')||document.activeElement!==$('#url')||settingsBuilt||$('[data-pref=engine]'))throw Error('cold engine selection')
   $('#url').blur()
   update({...s,prefs:{...prefs,engine:'Brave'},tabs:[{...s.tabs[0],url:'https://example.org/'}]})
   picker.click()
   if($('.engineMenu [aria-current] b')?.textContent!=='Brave'||!$('#url').placeholder.includes('Brave'))throw Error('page engine selection')
   picker.click()
   if($('.engineMenu')||settingsBuilt)throw Error('engine toggle before settings')
   update({...s,incognito:false,prefs:{...s.prefs,recover_tabs:true},sessions:[{count:2,clean:true,time:1}]})
   if($('#restorePrompt').hidden||$('#restorePrompt').textContent!=='Restore 2 tabs')throw Error('lazy session prompt')
   update({...s,tabs:[{...s.tabs[0],url:settingsUrl}]})
   const mounted=$('#quickEditor')
   if(!settingsBuilt||!mounted||!$('#masterSlider')||!$('#quickList button'))throw Error('first settings visit')
   if(names.join()!==Array.from($('[data-pref=engine]').options,o=>o.value).join())throw Error('toolbar and settings engine order')
   update(s)
   update({...s,tabs:[{...s.tabs[0],url:settingsUrl}]})
   if($('#quickEditor')!==mounted||all('#quickEditor').length!==1)throw Error('settings rebuilt')
   update(s)
   $('#quickEditor [data-quick-item=saver]').click()
   settingsBtn.click()
   if(!$('#quickSettings'))throw Error('left click quick settings')
   settingsBtn.click()
   if($('#quickSettings'))throw Error('left click to close')
   update({...s,prefs:{...s.prefs,quick_hidden:['saver','history','palette']}})
   settingsBtn.click()
   if($('#quickSettings [data-toggle=saver]')||$('#quickSettings .historyItem')||all('#quickSettings .quickLinks button').length!==3||$('#quickPalette [data-quick-item=saver]')===null||!$('#quickSettings .allSettings'))throw Error('hidden quick settings')
   settingsBtn.click()
   update({...s,prefs:{...s.prefs,quick_order:['sounds','ublock'],menus:QUICK_PLAN}})
   settingsBtn.click()
   if($('#quickSettings [data-quick-display]').dataset.quickDisplay!=='sounds')throw Error('sorted quick settings')
   closeMenu()
   update({...s,prefs:{...s.prefs,quick_order:[]},tor:{available:true,phase:'connecting',fraction:42,blocking:true,message:'Connecting to Tor…'}})
   if($('#line').hidden||!$('#line').classList.contains('tor')||!document.body.classList.contains('torConnecting'))throw Error('tor connecting animation')
   settingsBtn.click()
   if(!$('#quickSettings .torStatus').classList.contains('connecting')||!$('#quickSettings .torStatus').textContent.includes('42%'))throw Error('tor connecting status')
   settingsBtn.click()
   update({...s,tor:{available:true,phase:'connected',fraction:100,blocking:false,message:'Connected. Web traffic is routed through Tor.'},prefs:{...s.prefs,tor:true,tor_kill_switch:true}})
   if(!$('#line').hidden||$('#line').classList.contains('tor')||document.body.classList.contains('torConnecting'))throw Error('tor connected animation stop')
   settingsBtn.click()
   if(!$('#quickSettings .torStatus').classList.contains('connected')||$('#quickSettings [data-toggle=tor]').getAttribute('aria-checked')!=='true'||$('#quickSettings [data-toggle=tor_kill_switch]').getAttribute('aria-checked')!=='true')throw Error('tor connected status')
   settingsBtn.click()
   update(s)
   if(!$('#toolBoost').hidden||!$('#toolMute').hidden||!$('#toolVolume').hidden)throw Error('optional toolbar tools visible by default')
   const editAddress=$('[data-shortcut=address]'),addressKey=editAddress.querySelector('kbd')
   if(addressKey.textContent!=='Ctrl + L / Alt + D / F6')throw Error('default shortcut labels')
   updateShortcutEditor({menus:{shortcuts:{address:'Ctrl + Q'}}})
   if(addressKey.textContent!=='Ctrl + Q'||editAddress.querySelector('[data-reset-bind]').disabled)throw Error('custom shortcut label')
   updateShortcutEditor(s.prefs)
   if(addressKey.textContent!=='Ctrl + L / Alt + D / F6'||!editAddress.querySelector('[data-reset-bind]').disabled)throw Error('shortcut reset')
   editAddress.querySelector('button').click()
   document.dispatchEvent(new KeyboardEvent('keydown',{key:'t',keyCode:84,ctrlKey:true,bubbles:true}))
   for(let i=0;i<40&&!$('#shortcutMessage').textContent;i++)await new Promise(resolve=>setTimeout(resolve,30))
   if($('#shortcutMessage').textContent!=='Already assigned to New tab.')throw Error('native shortcut conflict '+$('#shortcutMessage').textContent)
   document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))
   if(recordingShortcut)throw Error('shortcut escape')
   showGroup(groups.findIndex(group=>group[1]==='palette'))
   if(document.body.classList.contains('customizeTools'))throw Error('customization outside Settings')
   update({...s,tabs:[{...s.tabs[0],url:settingsUrl}]})
   if(toolbarEditing||!$('#toolbarPalette').closest('details:not([open])')||document.body.classList.contains('customizeTools'))throw Error('toolbar should stay usable until editing')
   $('#directTools').open=true
   syncToolbarEditor()
   if(!document.body.classList.contains('customizeTools')||$('#toolbarPalette [data-tool=boost]').hidden)throw Error('Appearance toolbar palette')
   const toolPointer=(item,type,target)=>{
    const r=target.getBoundingClientRect()
    item.dispatchEvent(new PointerEvent(type,{bubbles:true,cancelable:true,pointerId:15,clientX:r.left+r.width/2,clientY:r.top+r.height/2}))
   }
   const dragTool=(item,target)=>{
    toolPointer(item,'pointerdown',item)
    toolPointer(item,'pointermove',target)
    toolPointer(item,'pointerup',target)
   }
   const addressWidth=$('#bar').offsetWidth
   for(const lane of ['#toolNav','#toolButtons']){
    const button=$('#toolbarPalette [data-tool=boost]')
    toolPointer(button,'pointerdown',button)
    toolPointer(button,'pointermove',$(lane))
    if(!$(lane+' .toolGap')||$('#bar').offsetWidth>=addressWidth)throw Error('no room preview for '+lane)
    toolPointer(button,'pointercancel',button)
    if($('.toolGap')||$('#bar').offsetWidth!==addressWidth)throw Error('cancelled drag changed toolbar')
   }
   dragTool($('#toolbarPalette [data-tool=boost]'),$('#toolButtons'))
   const boostAdded={...s,prefs:{...s.prefs,toolbar_order:['boost'],toolbar_hidden:s.prefs.toolbar_hidden.filter(id=>id!=='boost'),menus:BOOST_PLAN}}
   update({...boostAdded,tabs:[{...s.tabs[0],url:settingsUrl}]})
   if($('#bar').offsetWidth>=addressWidth||$('#toolButtons').scrollWidth>$('#toolButtons').clientWidth)throw Error('toolbar clipped new action')
   dragTool($('#toolButtons [data-tool=boost]'),$('#toolbarPalette'))
   customizeToolbar(true)
   const arranged={...s.prefs,toolbar_order:['reload','space:0','address','back'],toolbar_overflow:['downloads'],toolbar_title:true,touch_density:true,menus:ARRANGED_PLAN}
   update({...s,prefs:arranged,tabs:[{...s.tabs[0],url:settingsUrl}]})
   if($('#toolbarEditor').hidden||!$('#toolNav .flexibleSpace')||!$('#toolButtons [data-tool=back]')||!$('#toolOverflow [data-tool=downloads]')||!downloadsBtn.hidden)throw Error('toolbar lanes and overflow')
   if($('header').offsetHeight!==112||!$('#titleRow .caption'))throw Error('touch header with caption')
   $('#toolDone').click()
   if(!$('#toolbarEditor').hidden||!$('#toolbarInline #toolbarPalette'))throw Error('return to Appearance')
   update(s)
   if(!$('#toolNav [data-tool=back]').dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true})))throw Error('toolbar right-click intercepted')
   if(document.body.classList.contains('customizeTools'))throw Error('customization stayed active after leaving Settings')
   update({...s,prefs:{...s.prefs,toolbar_order:['downloads','extensions'],toolbar_hidden:[],toolbar_links:[{name:'Example',url:'https://example.org/'}],menus:LINKS_PLAN}})
   if($('#toolButtons').firstElementChild!==downloadsBtn||$('.userTool').getAttribute('aria-label')!=='Example')throw Error('custom toolbar layout')
   update(s)
   $('#privateBtn').click()
   update({...s,idmAvailable:true,idmEnabled:true,prefs:{...s.prefs,protect_downloads:false}})
   downloadStarted(7,'example.zip',2048)
   if(!downloadsBtn.classList.contains('unread')||$('#downloadToast'))throw Error('download indicator')
   updateDownloadRing(.5)
   if(!downloadsBtn.classList.contains('downloading')||Math.abs(parseFloat(downloadsBtn.style.getPropertyValue('--dl-offset'))-36.13)>1)throw Error('download ring progress')
   downloadsBtn.click()
   if(!$('#downloadsMenu')||downloadsBtn.classList.contains('unread'))throw Error('downloads dropdown')
   if($('#downloadsMenu .idmSwitch').getAttribute('aria-checked')!=='true')throw Error('downloads IDM')
   $('#downloadsMenu .idmSwitch').click()
   const file={id:7,status:'Downloading',name:'<sample>.zip',bytes:512,total:1024,resume:false}
   updateDownloads([file])
   if($('.downloadInfo b').textContent!==file.name||$('.downloadInfo small').textContent!=='Downloading · 512 B / 1.0 KB')throw Error('progress')
   $('[data-action="pause:7"]').click()
   updateDownloads([{...file,status:'Paused',resume:true}])
   if(!$('[data-action="resume:7"]'))throw Error('resume button')
   updateDownloads([{...file,bytes:1024}])
   if(!$('.downloadInfo small').textContent.includes('Finishing'))throw Error('finishing download')
   updateDownloads([{...file,status:'Blocked',bytes:0,total:0}])
   if(!$('.blockedSettings')||!$('.downloadInfo small').textContent.includes('Blocked')||$('.reviewTransfer'))throw Error('blocked download row')
   updateDownloads([{...file,status:'Sent to IDM',bytes:2048,total:2048}])
   if(!$('.downloadInfo small').textContent.includes('Sent to IDM'))throw Error('idm download row')
   updateDownloads([])
   if(!$('#downloadsMenu .emptyMenu')?.textContent.includes('No downloads in this window'))throw Error('empty download list')
   updateDownloads([{...file,bytes:1024,pending:'Cancelling'}])
   if($('[data-action="cancel:7"]')||!$('.downloadInfo small').textContent.includes('Cancelling'))throw Error('duplicate cancellation')
   updateDownloads([{...file,status:'Saved on disk',bytes:1024}])
   if(!$('[data-action="show:7"]')||!$('[data-action="delete:7"]')||$('[data-action="cancel:7"]')||downloadsBtn.classList.contains('downloading'))throw Error('saved file still active')
   updateDownloads([{...file,status:'Complete',bytes:1024}])
   if(!$('[data-action="show:7"]')||!$('[data-action="delete:7"]')||$('[data-action="cancel:7"]')||$('#downloadsMenu .clearDownloads').hidden)throw Error('finished download')
   $('.downloadItem').dispatchEvent(new MouseEvent('contextmenu',{bubbles:true}))
   if(!$('.markMenu')?.textContent.includes('Remove from list'))throw Error('download context')
   $('.markMenu button').click()
   closeMenu()
   const logoChecks=[]
   for(const picker of all('.enginePicker')){
    picker.click()
    const icons=all('.toolMenu .engineLogo')
    if(icons.length!==6||!$('.toolMenu [aria-current]'))throw Error('engine logos')
    for(const img of icons)logoChecks.push(img.decode())
    closeMenu()
   }
   $('#bar .enginePicker').click()
   if(!$('.toolMenu .menuHeader')?.textContent.includes('Search engine')||!$('.toolMenu')?.textContent.includes('DuckDuckGo')||all('.toolMenu button').length!==6)throw Error('engine picker')
   if($('#search .enginePicker'))throw Error('home search bar should not have engine picker')
   closeMenu()
   $('#bookmarkBar').hidden=true
   catalog([[['Work']],[{title:'Site A',url:'https://a.example/'},{title:'Site B',url:'https://b.example/'}],[0],null])
   if($('#bookmarkBar').hidden)throw Error('catalog arrived after toolbar plan')
   const bmBtns=[...$('#bookmarkBar').children].filter(b=>b.dataset.bmDrag)
   const fRect=bmBtns[0].getBoundingClientRect(),mRect=bmBtns[1].getBoundingClientRect()
   const previewReady=async()=>{
    const drag=bmDrag
    for(let i=0;i<80&&!drag.drop;i++)await new Promise(r=>setTimeout(r,10))
    if(!drag.drop)throw Error('missing Rust preview '+JSON.stringify(drag.request))
   }
   async function groupDrag(source,target,commit){
    const a=source.getBoundingClientRect(),b=target.getBoundingClientRect()
    const action=(type,r)=>new PointerEvent(type,{bubbles:true,button:0,pointerId:19,clientX:r.left+r.width/2,clientY:r.top+r.height/2})
    source.dispatchEvent(action('pointerdown',a))
    window.dispatchEvent(action('pointermove',b))
    await previewReady()
    if(!$('.bmGhost.bmGroup')||!target.classList.contains('dropInto'))throw Error('new folder indicator')
    if(commit)window.dispatchEvent(action('pointerup',b))
    else window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}))
    if($('.bmGhost')||bmDrag||target.classList.contains('dropInto'))throw Error('group cleanup')
    suppressBmClick=false
   }
   await groupDrag(bmBtns[1],bmBtns[2],false)
   await groupDrag(bmBtns[1],bmBtns[2],true)
   bmBtns[1].dispatchEvent(new PointerEvent('pointerdown',{bubbles:true,button:0,pointerId:9,clientX:mRect.left+8,clientY:mRect.top+8}))
   window.dispatchEvent(new PointerEvent('pointermove',{bubbles:true,pointerId:9,clientX:fRect.left+fRect.width/2,clientY:fRect.top+fRect.height/2}))
   await previewReady()
   if(!$('.bmGhost')||!bmBtns[0].classList.contains('dropInto'))throw Error('bookmark drag onto folder')
   window.dispatchEvent(new PointerEvent('pointerup',{bubbles:true,pointerId:9,clientX:fRect.left+fRect.width/2,clientY:fRect.top+fRect.height/2}))
   if($('.bmGhost'))throw Error('bookmark drag ghost stuck')
   suppressBmClick=false
   bmBtns[0].click()
   folderLinks([0,['Work'],[{title:'B1',url:'https://b1.example/',folder:['Work']},{title:'B2',url:'https://b2.example/',folder:['Work']}],[]])
   const popBtns=[...$('.bookmarkPopup').querySelectorAll('button')]
   if(popBtns.length!==2)throw Error('folder popup items')
   await groupDrag(popBtns[1],popBtns[0],true)
   const p1=popBtns[0].getBoundingClientRect(),p2=popBtns[1].getBoundingClientRect()
   popBtns[1].dispatchEvent(new PointerEvent('pointerdown',{bubbles:true,button:0,pointerId:10,clientX:p2.left+12,clientY:p2.top+12}))
   window.dispatchEvent(new PointerEvent('pointermove',{bubbles:true,pointerId:10,clientX:p1.left+12,clientY:p1.top+3}))
   await previewReady()
   if(!$('.bmGhost')||!popBtns[0].classList.contains('dropTop'))throw Error('folder popup reorder indicator')
   window.dispatchEvent(new PointerEvent('pointerup',{bubbles:true,pointerId:10,clientX:p1.left+12,clientY:p1.top+3}))
   if($('.bmGhost'))throw Error('folder popup drag ghost stuck')
   suppressBmClick=false
   closeMenu()
   // Real toolbar and popup geometry. A spring-open can remove the row
   // we pressed before pointer-up, so finish via the document.
   catalog([[['toolbar'],['toolbar','A'],['toolbar','A','Kid'],['toolbar','A','Kid','Leaf'],['toolbar','B']],[],[1,4],0])
   const [fa,fb]=[...$('#bookmarkBar').querySelectorAll('[data-bm-drag]')]
   const moveFolderPointer=(type,el,edge=false)=>{
    const r=el.getBoundingClientRect()
    const e=new PointerEvent(type,{bubbles:true,button:0,pointerId:26,clientX:r.left+(edge?2:r.width/2),clientY:r.top+r.height/2})
    ;(type==='pointerdown'?el:window).dispatchEvent(e)
   }
   function startMoving(row){
    moveFolderPointer('pointerdown',row)
    moveFolderPointer('pointermove',$('#url'))
   }
   async function dropMoving(dest,edge=false,line,side){
    moveFolderPointer('pointermove',dest,edge)
    await previewReady()
    if(!dest.classList.contains(edge?'dropLeft':'dropInto'))throw Error('folder drop hint '+dest.textContent)
    if(line&&!line.classList.contains(side))throw Error('missing insertion line '+side+' at '+line.textContent)
    moveFolderPointer('pointerup',dest,edge)
    if(bmDrag||$('.bmPlaces,.bmGhost,.dropTop,.dropBottom,.dropRight,.dropLeft,.dropInto'))throw Error('folder drag cleanup')
    suppressBmClick=false
   }
   fa.click();folderLinks([0,['toolbar','A'],[],[2]])
   const kid=$('.bookmarkPopup button')
   kid.click();folderLinks([1,['toolbar','A','Kid'],[],[3]])
   const leaf=panels()[1].querySelector('button')
   startMoving(leaf)
   if(!$('.bmPlaces [data-bm-place=up]')||!$('.bmPlaces [data-bm-place=bar]'))throw Error('missing parent drop targets')
   await dropMoving($('[data-bm-place=up]'),false,kid,'dropBottom')
   startMoving(kid)
   moveFolderPointer('pointermove',fa)
   await previewReady()
   if(!fa.classList.contains('dropRight')||fa.classList.contains('dropInto'))throw Error('parent should show insertion after itself')
   await dropMoving($('[data-bm-place=bar]'),false,fb,'dropRight')
   startMoving(kid)
   moveFolderPointer('pointermove',fb)
   await previewReady()
   if(!fb.classList.contains('dropInto'))throw Error('folder target before spring')
   showPopup(fb,fb._bm.entry,0)
   if(kid.isConnected)throw Error('spring did not replace old menu')
   folderLinks([0,['toolbar','B'],[{title:'First',url:'https://example.org/',folder:['toolbar','B']}],[]])
   const firstLink=panels()[0].querySelector('button')
   await dropMoving(fb,false,firstLink,'dropTop')
   startMoving(firstLink)
   moveFolderPointer('pointermove',$('[data-bm-place=bar]'))
   await previewReady()
   if(!fb.classList.contains('dropRight'))throw Error('link to bar insertion line')
   window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}))
   if($('.dropRight,.dropInto,.bmPlaces,.bmGhost'))throw Error('cancelled link drag')
   suppressBmClick=false
   closeMenu()
   startMoving(fa);await dropMoving(fb)
   startMoving(fb);await dropMoving(fa,true)
   startMoving(fa);window.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}))
   if(bmDrag||$('.bmPlaces')||$('.bmGhost'))throw Error('cancelled folder drag')
   suppressBmClick=false
   update({...s,warning:'Test warning banner'})
   if($('#warning').hidden||!$('#warningText').textContent.includes('Test warning'))throw Error('warning show')
   $('#warningClose').click()
   if(!$('#warning').hidden)throw Error('warning close button')
   update({...s,update:{current:'0.2.3',phase:'available',version:'0.2.4',title:'Naut 0.2.4',notes:'',url:'https://github.com/0endd/Naut/releases/tag/v0.2.4',progress:0,message:'',dismissed:false}})
   if($('#updateBanner').hidden||!$('#updateBannerText').textContent.includes('0.2.4'))throw Error('update banner show')
   $('#updateBannerClose').click()
   if(!$('#updateBanner').hidden)throw Error('update banner close')
   update(s)
   $('#toolEditor button').click()
   renderCustomTools($('#toolEditor textarea').value)
   $('#customTools button').dispatchEvent(new MouseEvent('contextmenu',{bubbles:true}))
   if(!$('.toolMenu')?.textContent.includes('History'))throw Error('custom menu')
   closeMenu()
   renderCustomTools('')
   quickOpen()
   if($('#downloadsMenu')||!$('#quickSettings'))throw Error('overlapping menus')
   closeMenu()
   update({...s,panel:'',tabs:[{...s.tabs[0],id:1,url:'https://example.org/'}],active:0})
   protocolPrompt({token:99,id:1,app:'Steam',scheme:'steam',preview:'steam://run/730'})
   if(!$('#protocolPanel')||!$('#protocolPanel').textContent.includes('Open Steam?'))throw Error('protocol prompt')
   protocolDialog.cancel()
   if($('#protocolPanel'))throw Error('protocol cancel')
   update(s)
   const pop=$('[data-op=player]')
   if(!pop.disabled||$('#lockPlayer')||$('[data-op=bookmarks]:not([hidden])')||all('[data-op=player]').length!==1)throw Error('player button layout')
   update({...s,floating:true})
   if(pop.disabled||pop.getAttribute('aria-pressed')!=='true'||$('#lockPlayer'))throw Error('player return button')
   update(s)
   if(!$('#storeSearch')||!$('[data-op=defaultBrowser]')||!$('[data-pref=idm_min_mb] option[value="3072"]')||!$('#chooseSound'))throw Error('integration controls')
   const sid='difoiogjjojoaoomphldepapgpbgkhkb'
   const listing={...s,tabs:[{...s.tabs[0],url:'https://chromewebstore.google.com/detail/sider/'+sid}]}
   update(listing)
   if(storeButton.hidden||storeButton.disabled||$('#storeRisk').hidden)throw Error('store action')
   storeProgress(sid)
   if(!storeButton.disabled)throw Error('duplicate install')
   storeProgress(null)
   const added={...listing,extensions:[{name:'Sider',version:'1',id:'sider',runtime_id:sid,action:'sidepanel.html',enabled:true}]}
   update({...added,extensionPanel:'sider'})
   if(storeButton.textContent!=='Close panel'||!$('#storeRisk').hidden)throw Error('installed store panel')
   update(added)
   if(storeButton.textContent!=='Open panel')throw Error('reopen store panel')
   update({...listing,incognito:true})
   if(!storeButton.hidden)throw Error('private store install')
   update(s)
   const address=$('#url')
   address.focus()
   suggestions(suggestionId,'url',[['Test','https://example.org','history']])
   if(!$('.suggestions button'))throw Error('address suggestions')
   closeMenu();address.blur()
   for(const input of [address,$('#query')]){
    input.focus()
    const edit=type=>{
     input.value='exa'
     input.dispatchEvent(new InputEvent('input',{inputType:type,bubbles:true}))
     suggestions(suggestionId,input.id,[['Test','https://example.org/','history']])
    }
    edit('insertFromPaste')
    if(input.value!=='exa'||!$('.suggestions button'))throw Error('paste changed '+input.id)
    edit('insertText')
    if(input.value!=='example.org'||input.selectionStart!==3)throw Error('typed completion '+input.id)
    if(!input.dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true})))throw Error('native edit menu blocked')
    input.value='';input.blur();closeMenu()
   }
   if($('#foot')||$('#profileStatus'))throw Error('home profile footer should be removed')
   if(!$('#sessionNote').textContent.includes('Temporary site data'))throw Error('temporary session note')
   update({...s,savedProfile:true,prefs:{...s.prefs,remember_sites:true}})
   if(!$('#sessionNote').textContent.includes('Using your saved profile'))throw Error('saved profile note')
   if(!$('[data-pref=auto_pip]')||!$('[data-pref=resume_video]')||!$('[data-pref=cloudflare_dns]')||!$('[data-pref=winrar_extract]')||!$('[data-pref=winrar_delete]')||!$('[data-pref=idm_min_mb]')||!$('[data-pref=auto_clear_downloads_days]')||!$('[data-pref=auto_clear_history_days]')||!$('[data-pref=startup_restore]')||!$('[data-pref=strip_tracking]')||!$('[data-pref=devtools]'))throw Error('new settings missing')
   if($('#soundBtn')||$('#volumePop')||!$('#settings #masterSlider'))throw Error('volume belongs in Settings')
   $('#masterSlider').value='200'
   $('#masterSlider').dispatchEvent(new Event('input',{bubbles:true}))
   if($('#masterReset').textContent!=='200%'||!$('#masterReset').classList.contains('boosted'))throw Error('master boost readout')
   $('#masterReset').click()
   if($('#masterReset').textContent!=='100%')throw Error('master volume reset')
   closeMenu()
   update({...s,stream:false,prefs:{...s.prefs,motion:false}})
   if(getComputedStyle($('#stream')).color!=='rgb(255, 107, 122)')throw Error('stream off red '+getComputedStyle($('#stream')).color)
   if(document.body.classList.contains('streamRing'))throw Error('stream ring should hide when off in Protected mode')
   update({...s,stream:false,prefs:{...s.prefs,stream_border_mode:'Unprotected',motion:false}})
   if(!document.body.classList.contains('streamRing'))throw Error('stream ring should show in Unprotected warning mode')
   update({...s,prefs:{...s.prefs,motion:false}})
   if(getComputedStyle($('#stream')).color!=='rgb(56, 229, 155)')throw Error('stream on green '+getComputedStyle($('#stream')).color)
   if(!document.body.classList.contains('streamRing')||document.body.style.getPropertyValue('--stream-ring')!=='#38e59b')throw Error('stream ring active')
   update({...s,prefs:{...s.prefs,stream_border:false,motion:false}})
   if(document.body.classList.contains('streamRing'))throw Error('stream ring toggle off')
   update(s)
   catalog([[['Work'],['Work','Docs']],[],[0],null])
   if(document.querySelector('header').offsetHeight!==72)throw Error('standard header height')
   function checkLayout(){
    const row=$('#toolbar').getBoundingClientRect()
    if(Math.abs(row.bottom+1-$('header').offsetHeight)>0.5)throw Error('row height mismatch')
    for(const c of all('#toolbar>*,#bar button,#bookmarkBar button:not([hidden])')){
      const r=c.getBoundingClientRect()
      if(r.height&&(r.top<row.top||r.bottom>row.bottom))throw Error('control outside toolbar '+c.id)
    }
    if($('#url').clientWidth<220)throw Error('address input too narrow')
   }
   checkLayout()
   const bar=$('#bookmarkBar')
   if(bar.parentElement.id!=='toolNav'||bar.previousElementSibling.id!=='reload'||bar.parentElement.nextElementSibling.id!=='bar')throw Error('inline position')
   $('#bookmarkBar button').click()
   folderLinks([0,['Work'],[{title:'Test link',url:'https://example.org/'}],[1]])
   if(!$('.bookmarkPopup')||!$('.bookmarkPopup').textContent.includes('Test link'))throw Error('folder menu')
   if(!$('.bookmarkPopup .letter'))throw Error('icon fallback')
   setIcons(['https://example.org'])
   const siteImage=$('.bookmarkPopup .siteIcon img')
   if(!siteImage)throw Error('bookmark image')
   if(!siteImage.src.startsWith('http://naut.localhost/site-icon?'))throw Error('native image source')
   logoChecks.push(siteImage.decode())
   if($('.manageFolder')||$('.bookmarkPopup').textContent.includes('Manage folder'))throw Error('folder footer')
   const rightClick=b=>b.dispatchEvent(new MouseEvent('contextmenu',{button:2,bubbles:true,cancelable:true}))
   if(rightClick(siteImage.closest('button'))||!$('.markMenu'))throw Error('bookmark context')
   markActions(editSerial,{id:9,mark:{title:'Test link',url:'https://example.org/',folder:['Work']}})
   $('.markMenu button:nth-child(2)').click()
   if(!$('.markMenu form')||!$('#editor').hidden)throw Error('inline bookmark form')
   if(!siteImage.isConnected||panels().length!==2)throw Error('folder closed during edit')
   $('.markMenu input').dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true,cancelable:true}))
   if(!siteImage.isConnected||panels().length!==1||$('.markMenu'))throw Error('escape closed parent folder')
   closeMenu()
   editEntry({id:9,mark:{title:'Test link',url:'https://example.org/',folder:['Work']}})
   if(editing.id!==9||$('#editor').hidden||$('#itemUrl').value!=='https://example.org/')throw Error('edit existing bookmark')
   $('#cancelEdit').click()
   if(rightClick($('#bookmarkBar button')))throw Error('folder context')
   markActions(editSerial,{path:['Work']});closeMenu()
   editEntry({path:['Work']})
   if(!editing.folder||$('#editor').hidden||$('#itemName').value!=='Work')throw Error('edit existing folder')
   $('#cancelEdit').click()
   showRows(['marks','',0,[],false,['Work'],[1]])
   if($('.subfolder span').textContent!=='Docs')throw Error('folder row')
   $('.subfolder').click()
   $('#createFolder').click()
   $('#itemName').value='Sites'
   $('#saveItem').click()
   leaveEditor()
   editBookmark(null,{title:'Example',url:'https://example.org/'})
   $('#newChild').click()
   $('#childName').value='Examples'
   $('#saveItem').click()
   leaveEditor()
   catalog([[['menu'],['toolbar'],['toolbar','A'],['toolbar','B']],[],[3,2],1])
   if(Array.from(bar.querySelectorAll('button:not([hidden]) span')).map(e=>e.textContent).join(',')!=='B,A')throw Error('toolbar roots and order')
   const b=bar.querySelector('button')
   b.click()
   folderLinks([0,['toolbar','B'],[{title:'Example',url:'https://example.org/'}],[]])
   $('.bookmarkPopup button').dispatchEvent(new MouseEvent('auxclick',{button:1}))
   if($('.bookmarkPopup'))throw Error('menu did not dismiss')
   const t={...s,tabs:[...s.tabs,{id:2,url:'',title:''}],active:1,panel:''}
   update(t)
   if(all('.slot .tab').length!==2||!$('.slot[data-id="2"] .active'))throw Error('tab strip')
   const originalActive=slots.get(2).firstChild
   const music={...t.tabs[0],playing:true,has_media:true,title:'Song 1'}
   receiveBackground([[0,music]])
   if(state.tabs[0]!==music||slots.get(1).querySelector('.mediaBtn').hidden||!slots.get(1).textContent.includes('Song 1')||!originalActive.classList.contains('active'))throw Error('background track')
   receiveFrame(null,{active:0},null,null)
   if(originalActive.classList.contains('active')||!slots.get(1).firstChild.classList.contains('active'))throw Error('select without tab list')
   receiveFrame(null,null,null,null,{edit:[[0,{...music,playing:false,title:'Paused'}]]})
   if(!slots.get(1).textContent.includes('Paused')||slots.get(1).querySelector('.mediaBtn').classList.contains('playing'))throw Error('active edit')
   receiveFrame(null,{active:1},null,null,{replace:t.tabs})
   if(!originalActive.classList.contains('active')||!slots.get(1).querySelector('.mediaBtn').hidden)throw Error('tab list refresh')
   for(const slot of slots.values())slot.classList.remove('collapsed')
   stripTabs.getAnimations({subtree:true}).forEach(a=>a.finish())
   const first=slots.get(1)
   const x=first.getBoundingClientRect().left+15
   for(const commit of [false,true]){
    beginTabDrag({button:0,target:first.firstChild,pointerId:76,clientX:x,clientY:12})
    moveTabDrag({pointerId:76,clientX:x+2,clientY:152})
    previewTabDrag()
    if(!draggingTab.detach)throw Error('vertical drag did not leave tab strip')
    endTabDrag(commit)
    if(first.style.opacity||draggingTab||first.style.transform)throw Error('tab drag cleanup')
   }
   beginTabDrag({button:0,target:first.firstChild,pointerId:77,clientX:x})
   moveTabDrag({pointerId:77,clientX:x+20000})
   previewTabDrag()
   if(first.getBoundingClientRect().right>slots.get(2).getBoundingClientRect().right+first.offsetWidth+8)throw Error('drag escaped the strip')
   endTabDrag(true)
   if(stripTabs.lastElementChild!==first)throw Error('drag reorder')
   syncTabOrder(t.tabs)
   suppressTabClick=false
   const still={...t,prefs:{...s.prefs,motion:false}}
   const middle={id:9,private:true,url:'',title:''}
   update({...still,tabs:[t.tabs[0],middle,t.tabs[1]],active:1})
   stripTabs.getAnimations({subtree:true}).forEach(a=>a.finish())
   const left=first.getBoundingClientRect().left
   const disappearing=slots.get(9)
   const right=slots.get(2)
   const beforeClose=right.getBoundingClientRect().left
   update({...t,prefs:{...s.prefs,motion:true}})
   if(!right.firstChild.classList.contains('active')||slots.has(9))throw Error('wrong active tab on close')
   if(matchMedia('(prefers-reduced-motion: reduce)').matches){
    if(disappearing.isConnected)throw Error('reduced motion exit')
   }else{
    if(!disappearing.inert||first.nextElementSibling!==disappearing||disappearing.nextElementSibling!==right)throw Error('closing tab reordered')
    const exit=disappearing.getAnimations()[0]
    exit.pause()
    exit.currentTime=56
    const mid=right.getBoundingClientRect().left
    if(Math.abs(first.getBoundingClientRect().left-left)>1||mid>=beforeClose||mid<=first.getBoundingClientRect().right)throw Error('close animation jumped')
    exit.finish()
    const atEnd=right.getBoundingClientRect().left
    exit.onfinish()
    if(Math.abs(right.getBoundingClientRect().left-atEnd)>1)throw Error('gap after closing')
   }
   update({...still,tabs:[...t.tabs,middle]})
   update(still)
   if(stripTabs.children.length!==2||stripTabs.firstChild!==first)throw Error('motion off exit')
   if(!matchMedia('(prefers-reduced-motion: reduce)').matches){
    stripTabs.style.maxWidth='236px'
    const crowded=[...t.tabs,{id:10,url:'',title:''},{id:11,url:'',title:''},{id:12,url:'',title:''}]
    update({...still,tabs:crowded,active:2})
    stripTabs.scrollLeft=0
    const removed=slots.get(10)
    update({...t,prefs:{...s.prefs,motion:true},tabs:crowded.filter(tab=>tab.id!==10),active:2})
    if(stripTabs.scrollLeft>1)throw Error('scrolled before close animation')
    const exit=removed.getAnimations()[0]
    exit.finish()
    exit.onfinish()
    if(stripTabs.scrollLeft>1||slots.get(11).getBoundingClientRect().right>stripTabs.getBoundingClientRect().right+1)throw Error('scroll jump on crowded strip')
    stripTabs.style.maxWidth=''
    update(still)
   }
   update(t)
   const sampleBar=document.createElement('div')
   sampleBar.style.cssText='position:fixed;inset:0 0 auto;height:45px;background:#254061;z-index:100'
   document.body.append(sampleBar)
   const sampled=SAMPLE_CODE
   sampleBar.remove()
   if(sampled!=='#254061')throw Error('top bar sample '+sampled)
   const inactive=$('.slot[data-id="1"]')
   inactive.dispatchEvent(new WheelEvent('wheel',{deltaY:120,bubbles:true}))
   if(inactive.querySelector('.level output').textContent!=='95%'||$('.slot[data-id="2"] .level'))throw Error('tab volume')
   update({...t,tabs:[{...s.tabs[0],playing:true,has_media:true},{id:2,url:'',title:''}]})
   const mb=inactive.querySelector('.mediaBtn')
   if(mb.hidden||!mb.classList.contains('playing')||!mb.querySelector('.pause'))throw Error('tab pause button')
   mb.click()
   update({...t,tabs:[{...s.tabs[0],playing:false,has_media:true},{id:2,url:'',title:''}]})
   if(mb.hidden||mb.classList.contains('playing')||!mb.querySelector('.play'))throw Error('tab play button')
   update(t)
   if(!mb.hidden)throw Error('tab media button did not hide')
   const tinted={...s,tabs:[{...s.tabs[0],url:'https://example.org/',colour:'#254061'}],prefs:{...s.prefs,match_site:true,motion:false}}
   update(tinted)
   if(inactive.pendingVolume||inactive.querySelector('.level.show'))throw Error('pending level survived navigation')
   if(getComputedStyle($('header')).backgroundColor!=='rgb(37, 64, 97)')throw Error('header tint')
   update({...tinted,pageZoom:100})
   const testRequest={id:tinted.tabs[0].id,site:'https://example.org',device:'Camera',token:31}
   function checkDeviceLayout(remember=false){
    const panel=$('#devicePanel'),box=panel.getBoundingClientRect()
    const controls=[...panel.querySelectorAll('button')]
    const [block,allow,always]=controls.map(b=>b.getBoundingClientRect())
    if(!!always!==remember||controls.some(b=>b.scrollWidth>b.clientWidth)||box.width!==256||box.height!==100||
       always&&(allow.right>=always.left||always.right>box.right||always.top!==allow.top))throw Error('persistent permission layout '+box.width+'x'+box.height)
    if(panel.scrollWidth>panel.clientWidth||panel.scrollHeight>panel.clientHeight||box.width>260||box.height>110||
       block.left<box.left||block.right>=allow.left||allow.right>box.right||block.top!==allow.top||
       (!remember&&(block.width<90||allow.width<90)))throw Error('device panel overflow '+box.width+'x'+box.height)
   }
   devicePrompt(testRequest)
   checkDeviceLayout()
   if(!$('#devicePanel b')||$('#devicePanel b').textContent!==testRequest.site)throw Error('missing site name')
   $('#devicePanel .grant').click()
   devicePrompt({...testRequest,device:'Microphone',token:32})
   checkDeviceLayout()
   $('#devicePanel button').click()
   for(const [token,device] of [[34,'Camera'],[35,'Microphone']]){
    devicePrompt({...testRequest,token,device,remember:true})
    checkDeviceLayout(true)
    window.dispatchEvent(new Event('blur'))
    window.dispatchEvent(new Event('resize'))
    document.body.dispatchEvent(new Event('pointerdown',{bubbles:true}))
    document.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape'}))
    closeMenu()
    checkDeviceLayout(true)
    $('#devicePanel .always').click()
   }
   devicePrompt({...testRequest,token:36,remember:true,temporary:true})
   if(!$('#devicePanel p')?.textContent.includes('temporary session'))throw Error('missing permission duration')
   $('#devicePanel .always').click()
   devicePrompt({...testRequest,token:33})
   update(s)
   if($('#devicePanel'))throw Error('request survived navigation')
   update({...tinted,pageZoom:100})
   $('#scheme').click()
   if(all('#devicePanel button').length!==2)throw Error('site permission reset')
   closeMenu()
   quickOpen()
   const qs=$('#quickSettings'),saver=qs.querySelector('[data-toggle=saver]')
   const bounds=qs.getBoundingClientRect()
   if(bounds.right>innerWidth||bounds.bottom>innerHeight||bounds.top<settingsBtn.getBoundingClientRect().bottom)throw Error('quick settings bounds')
   if(!saver.matches('[aria-checked=true]'))throw Error('initial quick toggle')
   saver.click()
   qs.querySelector('[aria-label="Zoom in"]').click()
   update({...tinted,pageZoom:110,prefs:{...tinted.prefs,saver:false}})
   if(!qs.isConnected||!saver.matches('[aria-checked=false]')||!qs.querySelector('.quickZoom').textContent.includes('110%'))throw Error('quick settings update')
   saver.dispatchEvent(new KeyboardEvent('keydown',{key:'Escape',bubbles:true}))
   if(qs.isConnected||document.activeElement!==settingsBtn)throw Error('quick settings escape')
   settingsBtn.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowDown',bubbles:true}))
   $('#quickSettings .allSettings').click()
   if($('#quickSettings'))throw Error('all settings did not close popup')
   quickOpen()
   $('#quickSettings .historyItem').click()
   if($('#quickSettings'))throw Error('history menu did not dismiss')
   quickOpen()
   $('#url').dispatchEvent(new PointerEvent('pointerdown',{bubbles:true}))
   if($('#quickSettings'))throw Error('quick settings click outside')
   const preferences={...t,tabs:[s.tabs[0],{id:2,title:'Settings',url:settingsUrl}],loginOrigin:'https://example.invalid'}
   update(preferences)
   if($('#settings').hidden||!$('#home').hidden||!$('.slot[data-id="2"] .gear')||$('#url').value!==settingsUrl||pop.disabled||getComputedStyle(pop).cursor!=='grab'||!toolbarEditing)throw Error('dedicated Settings tab in toolbar edit mode')
   showGroup(groups.findIndex(g=>g[1]==='globe'))
   if(!pop.disabled||toolbarEditing)throw Error('disabled player outside toolbar edit mode')
   openHistory()
   if($('#historyPage').hidden||$('nav button.current').textContent!=='History'||document.activeElement!==$('#visitQuery'))throw Error('open history')
   const visit={title:'<Example>',url:'https://example.invalid/test',time:Math.floor(Date.now()/1000)}
   showHistory([historyRequest,[visit],true])
   if($('.visit b').textContent!==visit.title||!$('.visit time')||$('#historyPager').hidden)throw Error('recent page')
   $('#visitOlder').click()
   showHistory([historyRequest-1,[],false])
   if(!$('.visit')||historyIndex!==1)throw Error('stale history results')
   $('#savedVisits').click()
   showHistory([historyRequest,[{...visit,time:null}],false])
   if($('.visit time')||$('#historyPager').hidden===false||!showImported)throw Error('imported list')
   $('.visit .icon').click()
   $('#clearVisits').click()
   if(!$('#clearVisits').textContent.includes('?'))throw Error('confirm clear history')
   $('#windowVisits').click()
   showHistory([historyRequest,[],false])
   if(!$('.noVisits')||!$('#clearVisits').disabled||clearVisitTimer)throw Error('empty history')
   const search=$('#settingQuery')
   const searchFor=value=>new Promise(resolve=>{
    const observer=new MutationObserver(()=>{
     observer.disconnect()
     resolve()
    })
    observer.observe($('#settingResults'),{childList:true})
    search.value=value
    search.dispatchEvent(new Event('input'))
   })
   search.value='unrelated'
   search.dispatchEvent(new Event('input'))
   await searchFor('memory saver')
   const hit=$('#settingResults button')
   if(!hit?.textContent.includes('Memory saver'))throw Error('settings search')
   hit.click()
   if(!$('#settingResults').hidden||$('[data-pref=saver]').closest('section').hidden)throw Error('settings jump')
   if(!$('#pages [data-pref=zoom]').hasAttribute('data-number')||$('#pages [data-pref=engine]').hasAttribute('data-number'))throw Error('preference option types')
   const advanced=$('[data-pref=devtools]').closest('.prefMore')
   if(advanced.open)throw Error('advanced settings started expanded')
   await searchFor('developer tools')
   $('#settingResults button').click()
   if(!advanced.open||advanced.closest('section').hidden||$('nav [aria-current=page]')?.dataset.section!=='globe')throw Error('search did not reveal advanced settings')
   advanced.open=false
   search.value='';search.dispatchEvent(new Event('input'))
   showGroup(groups.findIndex(g=>g[1]==='import'))
   showProfiles([{browser:'LibreWolf',name:'example',data:['Bookmarks','History','Cookies','Logins'],logins:true,cookies:true},{browser:'Opera GX',name:'Default',data:['Logins'],logins:true,cookies:false}])
   const pBoxes=all('#profileRows input[type=checkbox]')
   if(pBoxes.length!==2||$('#quickImportBtn').disabled||!$('#profileRows').textContent.includes('Cookies'))throw Error('detected profiles')
   pBoxes[1].checked=true
   pBoxes[1].onchange()
   if(!$('#quickImportBtn').textContent.includes('2 browsers'))throw Error('multi-browser stacking select')
   showProfiles([{browser:'Chrome',name:'Default',data:['Bookmarks','History'],protected:true},{browser:'Edge',name:'Work',data:[],protected:true},{browser:'Brave',name:'Profile 2',data:['Saved tabs'],protected:true}])
   const chromium=all('#profileRows input')
   chromium[0].checked=true
   chromium[0].onchange()
   if(chromium.length!==3||chromium[0].disabled||!chromium[1].disabled||$('#quickImportBtn').disabled||!$('#qcat-logins').disabled)throw Error('protected profile availability')
   $('#selectAllProfiles').click()
   if(chromium[1].checked||!chromium[2].checked)throw Error('protected profile selection')
   showProfiles([],[{name:'logins.csv',folder:'Downloads',modified:1}],81)
   if($('#exportRow').hidden||!$('#loginExport').textContent.includes('logins.csv'))throw Error('export choice')
   $('#useExport').click()
   showProfiles([])
   if(!$('#exportRow').hidden)throw Error('stale export')
   if(!$('#profileRows').hidden||!$('#profileChoice').hidden||$('#profileEmpty').hidden)throw Error('profile fallback')
   $('nav .history').closest('button').click()
   if($('#historyPage').hidden)throw Error('history navigation button')
   $('#visitQuery').value='EXAMPLE'
   $('#visitQuery').dispatchEvent(new Event('input'))
   showHistory([historyRequest,[visit],false])
   if(!$('#clearVisits').disabled)throw Error('clear all must be disabled during search')
   $('#visitQuery').value=''
   loadHistory()
   showHistory([historyRequest,[visit],false])
   $('#clearVisits').click()
   $('#clearVisits').click()
   update({...preferences,active:0})
   if(!$('#settings').hidden||$('#home').hidden)throw Error('settings tab switch')
   update(preferences)
   if($('#historyPage').hidden)throw Error('settings section lost')
   showGroup(groups.findIndex(g=>g[1]==='shield'))
   privacyReport(reportId,'counts',{blocked:23,denied:2})
   privacyReport(reportId,'cookies',{total:4,rows:[['<test>',4]]})
   privacyReport(reportId,'permissions',[['https://example.invalid','Camera','Denied']])
   if(!$('#permissionSites button')||!$('#pages [data-pref=camera_prompt]')||!$('#pages [data-pref=microphone_prompt]'))throw Error('device permissions')
   privacyReport(reportId,'usage',['https://example.invalid',2048])
   privacyReport(reportId-1,'counts',{blocked:80,denied:3})
   if($('#blockedCount').textContent!=='23'||$('#deniedCount').textContent!=='2'||$('#cookieCount').textContent!=='4'||$('#cookieSites span').textContent!=='<test>'||!$('#permissionSites').textContent.includes('Camera')||!$('#siteStorage').textContent.includes('2 KB'))throw Error('privacy dashboard')
   const savedTabs={...s,prefs:{...s.prefs,recover_tabs:true},sessions:[{count:2,time:Date.now(),clean:false}]}
   update(savedTabs)
   if($('#restorePrompt').hidden||$('#restorePrompt').textContent!=='Recover 2 tabs'||$('#savedSessions').hidden)throw Error('session recovery')
   update({...savedTabs,tabs:[{...s.tabs[0],private:true}]})
   if(!$('#restorePrompt').hidden)throw Error('private session prompt')
   update(preferences)
   showGroup(groups.findIndex(g=>g[1]==='palette'))
   if($('nav .landscape')||!$('#appearancePage #wallpapers #desktopSource')||!$('#appearancePage #wallpapers #chooseVideo'))throw Error('inline wallpaper controls')
   await searchFor('wallpapers')
   $('#settingResults button').click()
   if($('#appearancePage').hidden||$('nav button.current').textContent!=='Appearance'||!$('.desktopCard.searchHit'))throw Error('wallpaper search')
   const desk={...preferences,prefs:{...s.prefs,wallpaper:'Desktop',desktop_source:'Monitor0'}}
   update(desk)
   desktopReady({title:'Demo',kind:'preview',monitors:['Monitor0','Monitor1'],monitor:'Monitor0',poster:true,version:1})
   if($('#appearancePage').hidden||$('.desktopPreview b').textContent!=='Demo'||$('#desktopSource').options.length!==4||$('#desktopSource').value!=='Monitor0')throw Error('desktop picker')
   update({...desk,active:0})
   if($('#desktopImage').hidden||!$('#home').classList.contains('photo')||!$('#wallVideo').hidden)throw Error('desktop wallpaper')
   update({...desk,active:0,video:2,prefs:{...desk.prefs,wallpaper:'Video'}})
   if($('#wallVideo').hidden||!$('#desktopImage').hidden||!$('#wallVideo').muted)throw Error('video wallpaper')
   update(preferences)
   if($('#wallVideo').hasAttribute('src')||!$('#wallVideo').hidden)throw Error('release background video')
   if($('header').dataset.tint)throw Error('reset tint')
   update({...s,prefs:{...s.prefs,quick_links:[{name:'Demo',url:'https://example.org/'}]}})
   if(all('#quick .shortcut:not(.addShortcut)').length!==1||$('#quick .shortcut').textContent.trim()!=='Demo'||!$('#quick .addShortcut'))throw Error('shortcut replacement')
   $('#quick .addShortcut').click()
   if($('#quickModal').hidden)throw Error('add shortcut modal')
   $('#homeQuickCancel').click()
   if(!$('#quickModal').hidden)throw Error('add shortcut cancel')
   $('#quick .shortcut').dispatchEvent(new MouseEvent('contextmenu',{bubbles:true,cancelable:true,clientX:120,clientY:120}))
   if($('#quickMenu').hidden||!$('#quickMenu .danger'))throw Error('shortcut right-click menu')
   $('#quickMenu .danger').click()
   if(!$('#quickMenu').hidden)throw Error('shortcut menu did not close')
   update({...s,prefs:{...s.prefs,quick_links:[]}})
   if(all('#quick .shortcut:not(.addShortcut)').length!==0||!$('#quick .addShortcut'))throw Error('empty shortcut list')
   update({...s,prefs:{...s.prefs,quick_links:Array.from({length:10},(_,i)=>({name:'S'+i,url:'https://example.org/'+i}))}})
   if($('#quick .addShortcut'))throw Error('add shortcut should hide at max 10')
   update(preferences)
   if(all('#quick .shortcut:not(.addShortcut)').length!==2||!$('#quick .addShortcut'))throw Error('default shortcuts')
   if(all('#quick .bundledIcon').length!==2||!$('#quick .shortcut').title.startsWith('https://discord.com/channels/@me')||!$('#quick .shortcut:nth-child(2)').title.startsWith('https://fmhy.net/'))throw Error('bundled shortcut icons')
   editLink(0)
   $('#quickName').value='New name'
   $('#quickUrl').value='example.org'
   $('#quickForm').requestSubmit()
   if(!$('#quickForm').hidden)throw Error('shortcut form')
   showGroup(groups.findIndex(g=>g[1]==='import'))
   showAccount({site:'https://example.invalid',username:'demo',password:'fixture'},0,1)
   if($('#account').hidden)throw Error('login viewer')
   hideAccount()
   if($('#loginSecret').value)throw Error('login not hidden')
   if(!$('#folder')||!$('#settings')||!$('#pages section:not([hidden]) #file')||!$('#togglePasteCookies')||!$('#importNotice')||!$('#quickImportBtn'))throw Error('import controls')
   update({...preferences,appBoundCookies:12,importNotes:['Chrome: 12 cookies use Windows App-Bound Encryption.'],status:'Chrome — Choose what to import.',preview:[0,10,0,0,0]})
   if($('#appBoundBox').hidden||$('#importNotes').hidden)throw Error('app bound import helper')
   $('#openPasteFromPending').click()
   if($('#pasteCookieBox').hidden)throw Error('paste cookie box open')
   $('#cancelPasteCookies').click()
   if(!$('#pasteCookieBox').hidden)throw Error('paste cookie box cancel')
   update(preferences)
   showGroup(groups.findIndex(g=>g[1]==='puzzle'))
   if(!$('#extArchive')||!$('#extFolder')||!$('#extList'))throw Error('extensions settings')
   update({...preferences,extensions:[{id:'demo-1',name:'Demo Ext',version:'1.0',description:'Test ext',options:'options.html',enabled:true,runtime_id:'abc'}]})
   $('#extList .linkTools button').click()
   if(!$('#toolEditor textarea').value.includes('extension:demo-1'))throw Error('extension toolbar insertion')
   const pill=$('#extList .switch')
   if(pill.offsetHeight!==22||getComputedStyle(pill).paddingTop!=='3px'||!pill.classList.contains('checked'))throw Error('extension switch alignment')
   extensionsBtn.click()
   if(!$('#extensionsMenu')?.textContent.includes('Demo Ext')||$('#extensionsMenu .switch').offsetWidth!==38)throw Error('extensions dropdown')
   extensionsBtn.click()
   if($('#extensionsMenu'))throw Error('extensions dropdown did not close')
   openSection('palette')
   if(!$('#pages section:not([hidden]) [data-pref=wallpaper]'))throw Error('wallpaper shortcut')
   if(!$('#extList').textContent.includes('Demo Ext')||!$('#extList button.outline'))throw Error('extensions list render')
   update({...s,incognito:true,tabs:[{...s.tabs[0],private:true}]})
   downloadsBtn.click()
   if(!$('#downloadsMenu .idmSwitch')?.disabled)throw Error('private IDM')
   extensionsBtn.click()
   if(!$('#extensionsMenu .emptyMenu')||$('#extensionsMenu .extRow'))throw Error('incognito extensions menu')
   closeMenu()
   if($('.privateTab .tab b')?.textContent!=='Incognito'||!$('#idmToggle').disabled||!$('[data-pref=remember_sites]').disabled)throw Error('incognito controls')
   update({...s,incognito:false,idmAvailable:true,idmEnabled:true,prefs:{...s.prefs,protect_downloads:false,compact:true,theme:'Rose',motion:false}})
   if($('#privateBtn span')||$('#idmToggle').disabled||$('#idmToggle').getAttribute('aria-checked')!=='true')throw Error('IDM controls')
   if($('header').offsetHeight!==62)throw Error('compact header height')
   checkLayout()
   if(getComputedStyle($('header')).backgroundColor!=='rgb(62, 36, 54)')throw Error('theme lost')
   if(getComputedStyle($('#bar')).backgroundColor!=='rgb(42, 21, 35)')throw Error('address field lost')
   if(getComputedStyle($('.tab.active')).borderTopLeftRadius!=='10px')throw Error('tab shape')
   showGroup(groups.findIndex(g=>g[1]==='palette'))
   const custom={...preferences,picture:1,prefs:{...s.prefs,theme:'Custom',base_colour:'#f2e8dc',accent_colour:'#464388',wallpaper:'Picture',picture_dim:40,picture_fit:'Fit',motion:false}}
   update(custom)
   if(getComputedStyle($('#strip')).backgroundColor!=='rgb(242, 232, 220)')throw Error('custom base')
   if($('#useColours').getAttribute('aria-pressed')!=='true'||$('#pictureOptions').hidden)throw Error('personalisation settings')
   if($('#pictureOptions output').textContent!=='40%')throw Error('dimming')
   showGroup(groups.findIndex(g=>g[1]==='palette'))
   $('#previewImage').decode().then(()=>{
     update({...custom,active:0})
     return Promise.all([siteImage.decode(),$('#picture').decode()])
   }).then(()=>{
     if($('#previewImage').hasAttribute('src'))throw Error('hidden preview still loaded')
     const tile=getComputedStyle($('.addShortcut .tile'))
     if(tile.color!=='rgb(70, 67, 136)'||tile.backgroundColor!==getComputedStyle($('#search')).backgroundColor)throw Error('shortcut palette '+tile.color+' '+tile.backgroundColor)

     if($('#picture').naturalWidth!==110||getComputedStyle($('#picture')).objectFit!=='contain')throw Error('image sizing')
     if(getComputedStyle($('canvas')).display!=='none'||$('#picture').hidden)throw Error('picture visibility')
     update({...s,prefs:{...s.prefs,theme:'Rose',motion:false}})
     if(getComputedStyle($('#strip')).backgroundColor!=='rgb(40, 22, 35)'||!$('#picture').hidden)throw Error('restore theme')
     window.setMinimised(true)
     if(!document.body.classList.contains('minimised')||$('canvas').width!==1)throw Error('minimised canvas release')
     window.setMinimised(false)
     if(document.body.classList.contains('minimised')||$('canvas').width<=1)throw Error('minimised canvas restore')
     const sample=document.createElement('video')
     sample.srcObject=new MediaStream()
     sample.volume=.8
     sample.id='testVideo'
     document.body.append(sample)
     update({...tinted,tabs:[{...tinted.tabs[0],volume:40}]})
     $('.slot[data-id="1"]').dispatchEvent(new WheelEvent('wheel',{deltaY:120,bubbles:true}))
     if($('.slot[data-id="1"] .level output').textContent!=='35%')throw Error('restored site volume')
     Promise.all(logoChecks).then(()=>setTimeout(()=>send('detach'),85)).catch(err=>send('done',String(err)))
   }).catch(err=>send('done',String(err)+' '+err.stack))
 }catch(err){send('done',String(err)+' '+err.stack)}
 })()
 "#.replace("STATE",&state.to_string()).replace("SAMPLE_CODE",include_str!("site_colour.js"));
    // Direct update() fixtures use the same Rust layout as a real preferences frame.
    let layout=|p:Settings|serde_json::to_string(&menu_plan::plan(&p)).unwrap();
    let mut boost=Settings::default();
    boost.toolbar_order.push("boost".into());
    boost.toolbar_hidden.retain(|k|k!="boost");
    let script=script.replace("BOOST_PLAN",&layout(boost))
        .replace("QUICK_PLAN",&layout(Settings{quick_order:vec!["sounds".into(),"ublock".into()],..Default::default()}))
        .replace("ARRANGED_PLAN",&layout(Settings{toolbar_order:["reload","space:0","address","back"].map(String::from).to_vec(),toolbar_overflow:vec!["downloads".into()],..Default::default()}))
        .replace("LINKS_PLAN",&layout(Settings{toolbar_order:vec!["downloads".into(),"extensions".into()],toolbar_hidden:vec![],toolbar_links:vec![settings::QuickLink{name:"Example".into(),url:"https://example.org/".into()}],..Default::default()}));
    let mut setting_index = settings_search::Index::default();
    let mut editor_saved = false;
    let mut engine_changes = Vec::new();
    let (mut added_boost, mut removed_boost) = (false, false);
    let mut changed_links = None;
    let mut picked_export = None;
    let mut volume = String::new();
    let mut toggled_media = String::new();
    let mut device_commands = Vec::new();
    let mut quick_commands = Vec::new();
    let mut detached = Vec::new();
    let mut moved_folders=Vec::new();
    let mut result = String::new();
    let mut folder = None;
    let mut mark = None;
    let mut edit_entries = Vec::new();
    let mut opened = None;
    let deadline = Instant::now() + Duration::from_secs(12);
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(deadline);
        if Instant::now() >= deadline {
            *flow = ControlFlow::Exit;
            return;
        }
        if let Event::UserEvent(Msg::Command(op, arg)) = event {
            match op.as_str() {
                "ready" => {
                    let _ = ui.evaluate_script(&script);
                }
                "bootError" => { result = arg; *flow = ControlFlow::Exit; }
                "settingIndex" => setting_index.load(&arg).unwrap(),
                "findSetting" => ui.evaluate_script(&setting_index.reply(&arg).unwrap()).unwrap(),
                "checkBinding" => {
                    let (ticket,action,chord):(u32,String,bindings::Chord)=serde_json::from_str(&arg).unwrap();
                    let reason=bindings::rejection(&bindings::Map::new(),&action,chord);
                    ui.evaluate_script(&format!("checkedBinding({ticket},{})",json!(reason))).unwrap();
                }
                "settings" => {
                    let prefs = Settings::default().patched(&arg).expect("typed settings edit");
                    let edited=serde_json::from_str::<serde_json::Value>(&arg).unwrap();
                    assert!(edited.as_object().unwrap().len() < 15);
                    if edited.get("engine").is_some() {
                        engine_changes.push(prefs.engine.clone());
                    }
                    editor_saved |= prefs.quick_hidden == ["saver"] && prefs.saver;
                    if prefs.toolbar_order.iter().any(|id| id == "boost")
                    {
                        if prefs.toolbar_hidden.iter().any(|id| id == "boost") {
                            removed_boost = true;
                        } else {
                            added_boost = true;
                        }
                    }
                    if edited.get("quick_links").is_some(){ changed_links=prefs.quick_links; }
                }
                "bookmarkPreview" => ui.evaluate_script(&bookmark_drop::reply(&arg).unwrap()).unwrap(),
                "bookmarkDrop" => {
                    let plan=bookmark_drop::resolve(&arg).unwrap().unwrap();
                    if let Some(source)=plan.source {
                        moved_folders.push(json!([source,plan.dest,plan.target_folder,plan.bar]));
                    } else if plan.group {
                        let mut lib = Library::default();
                        lib.marks.push(Bookmark{title:"source".into(),url:plan.url.clone(),folder:plan.from.clone()});
                        lib.marks.push(Bookmark{title:"target".into(),url:plan.target_url.clone().unwrap(),folder:plan.target_folder.clone().unwrap()});
                        lib.rebuild_paths();
                        lib.drop_bookmark(plan).unwrap();
                        assert_eq!(lib.marks[0].folder, lib.marks[1].folder);
                        assert_eq!(lib.marks[0].folder.last().unwrap(), "New folder");
                        quick_commands.push(format!("group:{}",lib.marks[0].url));
                    } else {
                        quick_commands.push("moveBookmark".into())
                    }
                }
                "tearOff" => detached.push(arg),
                "loginImport" => picked_export = Some(arg),
                "volume" => volume = arg,
                "toggleMedia" => toggled_media = arg,
                "deviceDecision" => device_commands.push(arg),
                "incognito" => quick_commands.push(op),
                "downloadList" if !arg.is_empty() => quick_commands.push(arg),
                "quickToggle" => quick_commands.push(arg),
                "zoomin" | "privacy" | "history" => quick_commands.push(op),
                "forgetVisit" => quick_commands.push(arg),
                "detach" => {
                    ui.evaluate_script(&include_str!("volume.js").replace("VOLUME_LEVEL", "50"))
                        .unwrap();
                    ui.evaluate_script(
                        "send('done',Math.abs($('#testVideo').volume-.4)<.001?'ok':'Volume error')",
                    )
                    .unwrap();
                }
                "folder" => folder = Some(arg),
                "edit" => mark = Some(arg),
                "editEntry" => {
                    edit_entries.push(serde_json::from_str::<serde_json::Value>(&arg).unwrap())
                }
                "open" => opened = Some(arg),
                "done" => {
                    result = arg;
                    *flow = ControlFlow::Exit
                }
                _ => {}
            }
        }
    });
    assert_eq!(result, "ok");
    assert_eq!(engine_changes, ["Brave"]);
    assert_eq!(detached, ["1"]);
    assert_eq!(json!(moved_folders),json!([
        [["toolbar","A","Kid","Leaf"],["toolbar","A"],null,false],
        [["toolbar","A","Kid"],["toolbar"],null,true],
        [["toolbar","A","Kid"],["toolbar","B"],null,false],
        [["toolbar","A"],["toolbar","B"],null,false],
        [["toolbar","B"],["toolbar"],["toolbar","A"],true]
    ]));
    assert_eq!(edit_entries[0]["mark"]["url"], "https://example.org/");
    assert_eq!(edit_entries[1]["path"], json!(["Work"]));
    assert!(editor_saved);
    assert!(added_boost && removed_boost);
    assert_eq!(device_commands,[r#"[31,"once"]"#,r#"[32,"block"]"#,r#"[34,"always"]"#,r#"[35,"always"]"#,r#"[36,"always"]"#,r#"[33,"block"]"#]);
    assert_eq!(changed_links.unwrap()[0].url, "https://example.org/");
    assert_eq!(
        quick_commands,
        [
            "incognito",
            "idm",
            "pause:7",
            "copy:7",
            "group:https://b.example/",
            "moveBookmark",
            "group:https://b1.example/",
            "moveBookmark",
            "saver",
            "zoomin",
            "privacy",
            "history",
            r#"[true,"https://example.invalid/test"]"#,
            "[false,null]"
        ]
    );
    assert_eq!(picked_export.as_deref(), Some("[81,0]"));
    assert_eq!(volume, r#"[1,35,"https://example.org/"]"#);
    assert_eq!(toggled_media, "1");
    // Simulate successive native client-area changes, without dispatching
    // a Tao resize event or waiting for a mouse-up.
    let web = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_incognito(true)
        .build_as_child(&parent)?;
    let frame = HWND(parent.hwnd() as _);
    resize::install(frame, None);
    resize::track(frame, &ui, Some(&web), None, [4, 72, 4, 4], None);
    for (w, h) in [(830, 550), (1650, 990), (1000, 740), (1379, 810)] {
        unsafe {
            use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
            let _ = SendMessageW(frame, WM_SIZE, Some(WPARAM(0)), Some(LPARAM(w | (h << 16))));
            for (view, dx, dy) in [(&ui, 0, 0), (&web, 8, 76)] {
                let mut r = RECT::default();
                GetClientRect(view.hwnd(), &mut r)?;
                assert_eq!((r.right, r.bottom), (w as i32 - dx, h as i32 - dy));
                view.controller().Bounds(&mut r)?;
                assert_eq!((r.right, r.bottom), (w as i32 - dx, h as i32 - dy));
            }
        }
    }
    resize::detach(frame);
    downloads::verify(&web, &ui, events.create_proxy(), temp.path())?;
    downloads::verify_popup_redirect(&ui, &parent, events.create_proxy(), temp.path())?;
    let (injected, failed) = import::inject_cookies(
        &web,
        &[import::ImportedCookie {
            host: ".example.invalid".into(),
            name: "naut_session".into(),
            value: "verified_live".into(),
            path: "/".into(),
            expires_unix: Some(4_102_444_800.0),
            is_secure: true,
            is_httponly: true,
            same_site: 1,
            updated_us: 1,
        }],
    )?;
    assert_eq!((injected, failed), (1, 0));
    popups::verify_post(&web, &ui, &parent, events.create_proxy(), temp.path())?;
    drop(web);
    verify_incognito(&ui, &parent, &mut events)?;
    verify_idle_page(&ui, &parent)?;
    verify_devices(&parent)?;
    player::verify_players(&events, &ui, &parent, events.create_proxy())?;
    drop(ui);
    drop(ctx);
    verify_reopen(&parent, temp.path())?;
    drop(parent);
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(folder.as_deref(), Some(r#"[null,["Work","Docs"],"Sites"]"#));
    let (_, mark, create): (Option<usize>, Bookmark, bool) = serde_json::from_str(&mark.unwrap())?;
    assert!(create);
    assert_eq!(opened.as_deref(), Some("https://example.org/"));
    assert_eq!(mark.folder, ["Work", "Docs", "Examples"]);
    Ok(())
}

// Exercise the actual initialization script in a background WebView.
fn verify_idle_page(ui: &WebView, parent: &Window) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    let _page = WebViewBuilder::new()
        .with_environment(ui.environment())
        .with_profile_name("Sites")
        .with_visible(false)
        .with_focused(false)
        .with_initialization_script(include_str!("idle_tab.js"))
        .with_ipc_handler(move |req| {
            let _ = tx.send(req.body().clone());
        })
        .with_html(r#"<!doctype html><body><script>
          window.onload=async()=>{
            // Controller visibility can settle just after navigation completes.
            for(let i=0;i<10&&!document.hidden;i++)await new Promise(resolve=>setTimeout(resolve,40))
            const check=document[Symbol.for('naut.idlePage')]
            try {
              if(!Array.isArray(check()))throw Error('Untouched page retained')
              document.body.innerHTML='<article><p>Read me</p></article>'
              document.body.firstChild.dispatchEvent(new KeyboardEvent('keydown',{key:'ArrowDown',bubbles:true}))
              if(!Array.isArray(check()))throw Error('Scroll key blocked idle unload')
              for(const markup of ['<video></video>','<textarea>draft</textarea>','<input type=password>','<div contenteditable></div>']){
                document.body.innerHTML=markup
                if(check()!==null)throw Error('Released '+markup)
              }
              document.body.innerHTML='<input>'
              document.body.firstChild.value='unsaved'
              if(check()!==null)throw Error('Released modified input')
              document.body.textContent=''
              window.onbeforeunload=()=>true
              if(check()!==null)throw Error('Released guarded page')
              window.onbeforeunload=null
              const discard=document[Symbol.for('naut.discardSafe')]
              document.body.innerHTML='<video></video><iframe src="about:blank"></iframe><input type=search value="cats"><textarea></textarea>'
              if(!Array.isArray(discard()))throw Error('Safe media/search page blocked discard')
              document.body.innerHTML='<textarea></textarea>'
              document.body.firstChild.value='unsaved comment'
              if(discard()!==null)throw Error('Discard released unsaved textarea')
              document.body.innerHTML='<input>'
              document.body.firstChild.value='draft'
              if(discard()!==null)throw Error('Discard released unsaved input')
              window.ipc.postMessage('ok')
            } catch(e){window.ipc.postMessage(e.message)}
          }
        </script>"#)
        .build_as_child(parent)?;
    assert_eq!(webview2_com::wait_with_pump(rx)?, "ok");
    for enabled in [true, false] {
        privacy::dark(&_page, enabled)?;
        let (tx, rx) = std::sync::mpsc::channel();
        _page.evaluate_script_with_callback(
            "matchMedia('(prefers-color-scheme:dark)').matches",
            move |reply| {
                let _ = tx.send(reply);
            },
        )?;
        let value = webview2_com::wait_with_pump(rx)?;
        if enabled {
            assert_eq!(value, "true");
        }
    }
    Ok(())
}

// Synthetic profile data only. Opt-in extension fixtures may contact their services.
fn verify_reopen(parent: &Window, root: &std::path::Path) -> Result<()> {
    let clean = Library::default();
    assert_eq!(clean.counts(), [0, 0, 0]);
    assert!(clean.folders.is_empty());
    for step in 0..3 {
        let saved = step != 1;
        let session = profile::Profile::open(root, saved)?;
        {
            let mut ctx = WebContext::new(Some(session.path().join("Runtime")));
            let controls = WebViewBuilder::new_with_web_context(&mut ctx)
                .with_browser_extensions_enabled(true)
                .with_incognito(true)
                .with_profile_name("Controls")
                .with_visible(false)
                .build_as_child(parent)?;
            let page = WebViewBuilder::new()
                .with_environment(controls.environment())
                .with_profile_name("Sites")
                .with_visible(false)
                .build_as_child(parent)?;
            if step == 0 {
                let mut manager = extensions::Manager::load(root);
                manager.bundled(&page)?;
                assert_eq!(manager.list().len(), 1);
                assert!(!manager.list()[0].enabled);
                assert!(manager.runtime_ids().is_empty());
                let vc = manager.list()[0].id.clone();
                manager.set_enabled(&page, &vc, true)?;
                assert_eq!(manager.runtime_ids().len(), 1);
                manager.set_enabled(&page, &vc, false)?;
                manager.bundled(&page)?;
                assert!(manager.runtime_ids().is_empty());
                manager.remove(&vc)?;
                manager.bundled(&page)?;
                assert!(manager.list().is_empty());
                if let Some(file) = std::env::var_os("NAUT_TEST_SIDER") {
                    let id = "difoiogjjojoaoomphldepapgpbgkhkb";
                    let package = extensions::store::prepare(&fs::read(file)?, id)?;
                    assert!(package.notice.len() < 1500);
                    let info = manager.install_store(&page, package, id)?;
                    assert!(info.enabled && info.access.is_some());
                    assert_eq!(info.runtime_id.as_deref(), Some(id));
                    let url = manager.action_url(&info.id).unwrap();
                    assert!(url.ends_with("/sidepanel.html"));
                    let panel = extensions::panel(parent, &page, &url)?;
                    panel.set_visible(true)?;
                    let mut status = String::new();
                    for _ in 0..50 {
                        let (tx, rx) = std::sync::mpsc::channel();
                        panel.evaluate_script_with_callback("[location.href,document.readyState,!!window.chrome?.runtime?.id,document.body?.childElementCount,document.body?.innerText?.length,document.querySelectorAll('button,input,textarea,svg').length]",move|val|{let _=tx.send(val);})?;
                        status = webview2_com::wait_with_pump(rx)?;
                        if status.contains("complete")
                            && status.contains("true")
                            && !status.ends_with(",0]")
                        {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(80));
                    }
                    eprintln!("Sider panel status {status}");
                    assert!(
                        status.contains(id) && status.contains("true") && !status.ends_with(",0]"),
                        "{status}"
                    );
                    drop(panel);
                    // Uninstalling launches Sider's external feedback survey.
                    // Disable the fixture and let the temporary profile expire.
                    manager.set_enabled(&page, &info.id, false)?;
                }
                if let Some(file) = std::env::var_os("NAUT_TEST_CRX") {
                    let id = "eimadpbcbfnmbkopoojfekhnkhdbieeh";
                    let package = extensions::store::prepare(&fs::read(file)?, id)?;
                    let info = manager.install_store(&page, package, id)?;
                    assert!(info.enabled && info.access.is_some());
                    assert_eq!(info.runtime_id.as_deref(), Some(id));
                    manager.remove(&info.id)?;
                }
            }
            let wanted = step == 2;
            let has_marker = || -> wry::Result<bool> {
                Ok(page
                    .cookies_for_url("https://profile-test.invalid/")?
                    .iter()
                    .any(|c| c.name() == "naut_test_color" && c.value() == "green"))
            };
            assert_eq!(has_marker()?, wanted);
            if step == 0 {
                let marker = wry::cookie::Cookie::build(("naut_test_color", "green"))
                    .domain("profile-test.invalid")
                    .path("/")
                    .secure(true)
                    .max_age(wry::cookie::time::Duration::hours(1))
                    .build();
                page.set_cookie(&marker)?;
                assert!(has_marker()?);
            }
            if saved {
                let mut blocker = ublock::Blocker::new(page, session.path());
                blocker.start(true, true)?;
                assert!(blocker.enabled());
                if step == 2 {
                    blocker.set(false)?;
                    assert!(!blocker.enabled());
                }
            }
        }
        std::thread::sleep(Duration::from_millis(450));
        session.close()?;
    }
    Ok(())
}

// Run on its own because Tao only allows one event loop per process.
#[test]
#[ignore = "manual WebView2 performance measurement"]
fn profile_controls() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut events = EventLoopBuilder::<Msg>::with_user_event()
        .with_any_thread(true)
        .build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let proxy = events.create_proxy();
    let mut ctx = WebContext::new(Some(temp.path().join("Runtime")));
    let ui = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_incognito(true)
        .with_bounds(rect(0, 0, 2400, 1350))
        .with_ipc_handler(move |req| {
            if let Ok((op, arg)) = serde_json::from_str::<(String, String)>(req.body()) {
                send(&proxy, &op, &arg)
            }
        })
        .with_html(ui_html())
        .build_as_child(&parent)?;
    let state = json!({"prefs":Settings::default(),"bar":true,"active":0,"tabs":[Tab::new(1)],"panel":"","revision":0,"muted":true,
    "counts":[1,0,0],"preview":[0,0,0],"status":"","stream":true,"ubo":true,"warning":""});
    let script = include_str!("perf.js")
        .replace("STATE", &state.to_string())
        .replace("SAMPLE_CODE", include_str!("site_colour.js"));
    let mut wheel = 0;
    let mut stats = String::new();
    let end = Instant::now() + Duration::from_secs(30);
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(end);
        if Instant::now() >= end {
            *flow = ControlFlow::Exit;
            return;
        }
        if let Event::UserEvent(Msg::Command(op, arg)) = event {
            match op.as_str() {
                "ready" => ui.evaluate_script(&script).unwrap(),
                "volume" => wheel += 1,
                "perf" => {
                    stats = arg;
                    *flow = ControlFlow::Exit
                }
                _ => {}
            }
        }
    });
    eprintln!("median ms {stats}, wheel messages {wheel}");
    assert!(stats.starts_with('{') && wheel > 0);
    Ok(())
}

#[test]
#[ignore = "manual controls icon heap benchmark"]
fn profile_icon_heap() -> Result<()> {
    use base64::prelude::*;
    use windows::core::HSTRING;
    let events = EventLoopBuilder::<Msg>::with_user_event()
        .with_any_thread(true)
        .build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let temp = tempfile::tempdir()?;
    let mut icons = icons::Icons::new();
    for i in 0..500u32 {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_fn(32, 32, |x, y| {
            image::Rgb([
                (x * 8 + i) as u8,
                (y * 8 + i / 8) as u8,
                ((x + y) * 3 + i / 4) as u8,
            ])
        })
        .write_to(&mut png, image::ImageFormat::Png)?;
        icons.insert(
            format!("https://site{i}.invalid"),
            BASE64_STANDARD.encode(png.get_ref()),
        );
    }
    // Use the old string-valued map and the new numeric revision map in
    // separate temporary controls views. No bookmark menu is open.
    let old = format!(
        "(batch=>{{for(const [k,data] of Object.entries(batch))siteIcons.set(k,data)}})({})",
        serde_json::to_string(&icons)?
    );
    let new = icons::index_script(&icons);
    eprintln!(
        "500 generated 32px icons, old map initializer {} bytes, Rust index {} bytes",
        old.len(),
        new.len()
    );
    let mut measurements = [Vec::new(), Vec::new()];
    for n in 0..6 {
        let mode = [0, 1, 1, 0, 0, 1][n];
        let mut ctx = WebContext::new(Some(temp.path().join(format!("Icons{n}"))));
        let (tx, rx) = std::sync::mpsc::channel();
        let ui = WebViewBuilder::new_with_web_context(&mut ctx)
            .with_visible(false)
            .with_ipc_handler(move |req| {
                if let Ok((op, _)) = serde_json::from_str::<(String, String)>(req.body())
                    && op == "ready"
                {
                    let _ = tx.send(());
                }
            })
            .with_html(ui_html())
            .build_as_child(&parent)?;
        webview2_com::wait_with_pump(rx)?;
        let command = |name: &str| -> Result<serde_json::Value> {
            let (tx, rx) = std::sync::mpsc::channel();
            unsafe {
                ui.webview().CallDevToolsProtocolMethod(
                    &HSTRING::from(name),
                    windows::core::w!("{}"),
                    &webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
                        move |status, s| {
                            let _ = tx.send(status.map(|_| s));
                            Ok(())
                        },
                    )),
                )?;
            }
            Ok(serde_json::from_str(&webview2_com::wait_with_pump(rx)??)?)
        };
        let used = || -> Result<i64> {
            command("HeapProfiler.collectGarbage")?;
            Ok(command("Runtime.getHeapUsage")?["usedSize"]
                .as_f64()
                .ok_or("no JS heap measurement")? as i64)
        };
        let _ = used()?;
        let before = used()?;
        let (tx, rx) = std::sync::mpsc::channel();
        ui.evaluate_script_with_callback(
            &format!("{};siteIcons.size", [&old, &new][mode]),
            move |v| {
                let _ = tx.send(v);
            },
        )?;
        assert_eq!(webview2_com::wait_with_pump(rx)?, "500");
        let _ = used()?;
        measurements[mode].push(used()? - before);
    }
    for samples in &mut measurements {
        samples.sort_unstable();
    }
    eprintln!(
        "JS used heap change in bytes, sorted trials, full icons {:?}, Rust index {:?}",
        measurements[0], measurements[1]
    );
    Ok(())
}

#[test]
fn settings_tab_is_unique_and_local() {
    let mut counter = 2;
    let mut tabs = vec![Tab::new(1), Tab::new(2)];
    let i = Tab::settings_index(&mut tabs, &mut counter);
    assert_eq!(i, 2);
    assert_eq!(Tab::settings_index(&mut tabs, &mut counter), i);
    assert_eq!(tabs.len(), 3);
    assert!(tabs[i].page.is_none() && tabs[i].is_settings());
    assert!(!privacy::is_web(&tabs[i].url));
    tabs.remove(0);
    assert_eq!(Tab::settings_index(&mut tabs, &mut counter), 1);
    assert_eq!(counter, 3);
}

#[test]
fn reorder_preserves_selected_and_private_tab() {
    let mut tabs = [Tab::new(1), Tab::new(2), Tab::new(3)];
    tabs[1].private = true;
    let mut active = 1;
    move_tab(&mut tabs, &mut active, 1, 2);
    assert_eq!(active, 0);
    move_tab(&mut tabs, &mut active, 2, 2);
    move_tab(&mut tabs, &mut active, 1, 0);
    move_tab(&mut tabs, &mut active, 2, 30);
    move_tab(&mut tabs, &mut active, 99, 0);
    assert_eq!(active, 2);
    assert!(tabs[active].private);
    assert_eq!(tabs[active].id, 2);
}

fn verify_incognito(
    ui: &WebView,
    parent: &Window,
    events: &mut tao::event_loop::EventLoop<Msg>,
) -> Result<()> {
    fn location(view: &WebView) -> Result<PathBuf> {
        let mut path = windows::core::PWSTR::null();
        unsafe {
            view.webview()
                .cast::<ICoreWebView2_13>()?
                .Profile()?
                .ProfilePath(&mut path)?;
        }
        Ok(webview2_com::take_pwstr(path).into())
    }
    let normal = WebViewBuilder::new()
        .with_environment(ui.environment())
        .with_profile_name("Sites")
        .build_as_child(parent)?;
    let session = profile::PrivateTabs::new(
        parent,
        &Settings {
            ublock: false,
            ..Settings::default()
        },
    )?;
    let private = || {
        WebViewBuilder::new()
            .with_environment(session.blocker.anchor().environment())
            .with_profile_name("Sites")
            .build_as_child(parent)
    };
    let first = private()?;
    let second = private()?;
    let marker = wry::cookie::Cookie::build(("naut_private_test", "demo"))
        .domain("profile-test.invalid")
        .path("/")
        .secure(true)
        .build();
    first.set_cookie(&marker)?;
    let contains_marker = |view: &WebView| -> wry::Result<bool> {
        Ok(view
            .cookies_for_url("https://profile-test.invalid/")?
            .iter()
            .any(|c| c.name() == "naut_private_test"))
    };
    // Cookie writes are asynchronous across WebView2 controllers.
    for _ in 0..40 {
        if contains_marker(&second)? {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    assert!(contains_marker(&first)?);
    assert!(contains_marker(&second)?);
    assert!(!contains_marker(&normal)?);
    normal.set_cookie(
        &wry::cookie::Cookie::build(("dashboard_test", "fixture"))
            .domain("dashboard.invalid")
            .path("/")
            .secure(true)
            .build(),
    )?;
    assert_eq!(
        normal.cookies_for_url("https://dashboard.invalid/")?.len(),
        1
    );
    dashboard::inspect(
        &normal,
        tearoff::Replies(events.create_proxy(),None),
        71,
        Some("https://dashboard.invalid".into()),
    );
    let mut report = json!({});
    let limit = Instant::now() + Duration::from_secs(5);
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(limit);
        if let Event::UserEvent(Msg::Privacy(71, key, result)) = event {
            report[key] = result;
        }
        if report.as_object().unwrap().len() == 3 || Instant::now() >= limit {
            *flow = ControlFlow::Exit;
        }
    });
    assert_eq!(report["cookies"]["rows"], json!([["dashboard.invalid", 1]]));
    assert!(report["permissions"].is_array());
    assert_eq!(report["usage"][0], "https://dashboard.invalid");
    assert!(report["usage"][1].is_number());
    assert!(!report.to_string().contains("fixture"));
    let path = location(&first)?;
    assert_eq!(path, location(&second)?);
    assert_ne!(path, location(&normal)?);
    assert!(path.is_dir());
    drop((first, second));
    let job = session.close();
    while !job.is_finished() {
        let (tx, rx) = std::sync::mpsc::channel();
        ui.evaluate_script_with_callback("1", move |_| {
            let _ = tx.send(());
        })?;
        webview2_com::wait_with_pump(rx)?;
        std::thread::sleep(Duration::from_millis(30));
    }
    job.join().unwrap();
    assert!(!path.exists() && location(&normal)?.is_dir());
    Ok(())
}

// Exercise the same WebView2 protocol and CSP as the packaged new-tab page.
// The offline VP8 fixture is a recording of a 96 x 54 canvas alternating two solid colours.
#[test]
#[ignore = "Read the installed desktop preview and play a synthetic WebM"]
fn new_tab_wallpapers() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().join("clip.webm");
    fs::write(&source, include_bytes!("test-wallpaper.webm"))?;
    desktop::prepare(&source, temp.path())?.persist(temp.path().join(desktop::VIDEO))?;
    let mut events = EventLoopBuilder::<Msg>::with_user_event()
        .with_any_thread(true)
        .build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let proxy = events.create_proxy();
    let mut ctx = WebContext::new(Some(temp.path().join("Runtime")));
    let desk = desktop::scan("Auto", 0);
    let info = desk.info();
    let src = std::sync::Arc::new(std::sync::Mutex::new(desk));
    let data = temp.path().to_path_buf();
    let web = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_incognito(true)
        .with_bounds(rect(0, 0, 1280, 720))
        .with_ipc_handler(move |req| {
            if let Ok((op, arg)) = serde_json::from_str::<(String, String)>(req.body()) {
                send(&proxy, &op, &arg);
            }
        })
        .with_asynchronous_custom_protocol("naut".into(), move |_, request, reply| {
            desktop::respond(data.clone(), src.clone(), request, reply)
        })
        .with_html(ui_html())
        .build_as_child(&parent)?;
    let state = json!({"prefs":Settings::default(),"bar":true,"active":0,"tabs":[Tab::new(1)],"panel":"","revision":0,"muted":true,
        "counts":[1,0,0],"preview":[0,0,0],"status":"","stream":false,"ubo":true,"warning":""});
    let start=r#"(async()=>{
      const s=STATE
      const d=INFO
      Object.defineProperty(document,'hidden',{value:false})
      update({...s,prefs:{...s.prefs,wallpaper:'Desktop'}})
      if(document.body.style.getPropertyValue('--brightness')!=='100%'||$('#pictureOptions input').dataset.pref!=='desktop_dim')throw Error('desktop brightness')
      if(d.poster&&d.kind!=='video'){
        update({...s,prefs:{...s.prefs,wallpaper:'Desktop'}})
        desktopReady(d)
        await $('#desktopImage').decode()
        if(d.dimensions){
          const chosen=d.dimensions
          if($('#desktopImage').naturalWidth!==chosen[0]||$('#desktopImage').naturalHeight!==chosen[1])throw Error('desktop source size')
        }
        if(!$('#desktopImage').naturalWidth||$('#desktopImage').hidden||getComputedStyle($('canvas')).display!=='none')throw Error('desktop preview')
      }else update(s)
      const video=$('#wallVideo')
      update({...state,video:1,prefs:{...state.prefs,wallpaper:'Video',wallpaper_saver:true}})
      await video.play()
      if(video.videoWidth!==96||video.paused||!video.loop||!video.muted||video.hidden)throw Error('loop playback')
      window.setMinimised(true)
      if(!video.paused||video.hasAttribute('src'))throw Error('video memory release')
      send('done','ok')
    })().catch(e=>send('done',JSON.stringify([e.message,$('#wallVideo').error?.message,$('#wallVideo').currentSrc,$('#wallVideo').networkState])))"#.replace("STATE",&state.to_string()).replace("INFO",&info.to_string());
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut result = String::from("timed out");
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(deadline);
        if Instant::now() >= deadline {
            *flow = ControlFlow::Exit;
            return;
        }
        if let Event::UserEvent(Msg::Command(op, arg)) = event {
            match op.as_str() {
                "ready" => web.evaluate_script(&start).unwrap(),
                "done" => {
                    result = arg;
                    *flow = ControlFlow::Exit;
                }
                _ => {}
            }
        }
    });
    assert_eq!(result, "ok");
    Ok(())
}

#[test]
#[ignore = "requires the Windows notification area"]
fn tray_reopens_only_the_matching_profile() -> Result<()> {
    let profile = tempfile::tempdir()?;
    let mut events = EventLoopBuilder::<Msg>::with_user_event()
        .with_any_thread(true)
        .build();
    let window = WindowBuilder::new().with_visible(false).build(&events)?;
    let icon = tray::Tray::new(
        HWND(window.hwnd() as _),
        profile.path(),
        events.create_proxy(),
    )?;
    assert!(!tray::reopen(&profile.path().join("other")));
    assert!(tray::reopen(profile.path()));
    let end = Instant::now() + Duration::from_secs(4);
    let mut opened = false;
    events.run_return(|event, _, flow| {
        if matches!(event, Event::UserEvent(Msg::TrayOpen)) {
            opened = true;
        }
        *flow = if opened || Instant::now() >= end {
            ControlFlow::Exit
        } else {
            ControlFlow::WaitUntil(end)
        };
    });
    assert!(opened);
    drop(icon);
    assert!(!tray::reopen(profile.path()));
    Ok(())
}

// Separate test runtime with generated capture devices and no external site.
fn verify_devices(parent: &Window) -> Result<()> {
    let temp = tempfile::tempdir()?;
    let mut ctx = WebContext::new(Some(temp.path().join("devices")));
    let (tx, rx) = std::sync::mpsc::channel();
    let policy = privacy::Policy::default();
    let prefs = Settings {
        microphone_prompt: false,
        ..Settings::default()
    };
    policy.apply(&prefs);
    let live = policy.clone();
    let view = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_additional_browser_args("--use-fake-device-for-media-stream")
        .with_custom_protocol("devices".into(), |_, _| {
            wry::http::Response::builder()
                .header("Content-Type", "text/html")
                .body(std::borrow::Cow::Borrowed(
                    br#"<!doctype html><script>
            const send=s=>window.ipc.postMessage(s)
            async function request(constraints){
              const stream=await navigator.mediaDevices.getUserMedia(constraints)
              const tracks=stream.getTracks()
              const kinds=tracks.map(t=>t.kind).sort().join(',')
              tracks.forEach(t=>t.stop())
              return kinds
            }
            window.onload=async()=>{
              setTimeout(()=>send('timed out'),8000)
              try{
                try{await request({audio:true});send('blocked microphone opened');return}
                catch(e){if(e.name!=='NotAllowedError')throw e}
                send('enable')
                await new Promise(r=>setTimeout(r,100))
                send(await request({audio:true,video:true}))
              }catch(e){send(String(e))}
            }</script>"#
                        .as_slice(),
                ))
                .unwrap()
        })
        .with_ipc_handler(move |req| {
            if req.body() == "enable" {
                live.apply(&Settings::default());
            } else {
                let _ = tx.send(req.body().clone());
            }
        })
        .build_as_child(parent)?;
    let seen = std::rc::Rc::new(std::cell::Cell::new(0));
    let decisions = seen.clone();
    policy.install_permissions(&view, None, move |r| {
        if r.origin == "http://devices.localhost" {
            decisions.set(
                decisions.get()
                    | if r.kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA {
                        1
                    } else {
                        2
                    },
            );
            r.allow(r.kind==COREWEBVIEW2_PERMISSION_KIND_CAMERA).unwrap();
        }
    })?;
    view.load_url("http://devices.localhost/test")?;
    assert_eq!(webview2_com::wait_with_pump(rx)?, "audio,video");
    assert_eq!(seen.get(), 3);
    let (tx,rx)=std::sync::mpsc::channel();
    unsafe{
        let profile=view.webview().cast::<ICoreWebView2_13>()?.Profile()?.cast::<ICoreWebView2Profile4>()?;
        profile.GetNonDefaultPermissionSettings(&webview2_com::GetNonDefaultPermissionSettingsCompletedHandler::create(Box::new(move|status,list|{
            let _=tx.send((status,list));Ok(())
        })))?;
        let (status,list)=webview2_com::wait_with_pump(rx)?;
        status?;
        let list=list.unwrap();
        let mut count=0;
        list.Count(&mut count)?;
        assert_eq!(count,1);
        let item=list.GetValueAtIndex(0)?;
        let mut kind=COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
        let mut state=COREWEBVIEW2_PERMISSION_STATE_DEFAULT;
        let mut origin=windows::core::PWSTR::null();
        item.PermissionKind(&mut kind)?;
        item.PermissionState(&mut state)?;
        item.PermissionOrigin(&mut origin)?;
        assert_eq!(icons::origin(&webview2_com::take_pwstr(origin)).as_deref(),Some("http://devices.localhost"));
        assert_eq!(kind,COREWEBVIEW2_PERMISSION_KIND_CAMERA);
        assert_eq!(state,COREWEBVIEW2_PERMISSION_STATE_ALLOW);
    }
    Ok(())
}

#[test]
fn volume_before_first_play() -> Result<()> {
    let events = EventLoopBuilder::<Msg>::with_user_event().with_any_thread(true).build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let temp = tempfile::tempdir()?;
    let mut context = WebContext::new(Some(temp.path().join("Volume")));
    let (tx, rx) = std::sync::mpsc::channel();
    let html = r#"<!doctype html><body><script>
        const send=(_,result)=>window.ipc.postMessage(result)
        // Measure the level at the native play boundary without producing sound.
        HTMLMediaElement.prototype.play=function(){return this.volume}
        const sample=document.createElement('video')
        sample.volume=.8
        document.body.append(sample);
    "#.to_owned() + &include_str!("volume.js").replace("VOLUME_LEVEL","50") + ";"
    + r#"
                        try{
                         const check=(actual,want)=>{
                          if(Math.abs(actual-want)>.001)throw Error('Volume '+actual+' expected '+want)
                         }
                         check(sample.volume,.4)
                         const music=new Audio()
                         for(const media of [music,document.createElement('video')]){
                          check(media.play(),.5)
                          media.volume=.8
                          check(media.volume,.4)
                          check(media.play(),.4)
                          media.volume=1
                          check(media.volume,.5)
                         }
                         const updateVolume=document[Symbol.for('naut.tabVolume')]
                         updateVolume(.2)
                         check(music.volume,.2)
                         let sources=0
                         window.AudioContext=class {
                          createMediaElementSource(){sources++;return {connect:n=>n}}
                          createGain(){return {gain:{value:1},connect(){}}}
                         }
                         sample.muted=true
                         updateVolume(1.5)
                         sample.play()
                         if(sources)throw Error('audio graph created for silent preview')
                         sample.muted=false
                         sample.play()
                         sample.play()
                         if(sources!==1)throw Error('boost did not reuse a single media source')
                         updateVolume(1)
                         check(music.volume,1)
                         check(sample.volume,.8)
                         send('done','ok')
                        }catch(e){send('done',String(e))}
                        "# + "</script>";
    let _page = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .with_ipc_handler(move |req| { let _ = tx.send(req.body().clone()); })
        .with_html(html)
        .build_as_child(&parent)?;
    assert_eq!(webview2_com::wait_with_pump(rx)?, "ok");
    Ok(())
}

#[test]
#[ignore = "manual WebView2 page and playback benchmark"]
fn profile_video_progress() -> Result<()> {
    let events = EventLoopBuilder::<Msg>::with_user_event().with_any_thread(true).build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let temp = tempfile::tempdir()?;
    let mut context = WebContext::new(Some(temp.path().join("MediaBench")));
    let (tx, rx) = std::sync::mpsc::channel();
    let _page = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .with_initialization_script(video_progress::site_script(false, false))
        .with_ipc_handler(move |req| { let _ = tx.send(req.body().clone()); })
        .with_html(r#"<!doctype html><body><script>
          try {
            const read=window[Symbol.for('naut.vpRead')]
            const feed=document.body.appendChild(document.createElement('main'))
            feed.innerHTML='<article><h2>Title</h2><p>Text</p><a>Link</a></article>'.repeat(5000)
            function measure(hasPlayer){
              const times=[]
              for(let pass=0;pass<6;pass++){
                const start=performance.now()
                for(let i=0;i<100;i++)if(!!read()!==hasPlayer)throw Error('unexpected snapshot')
                if(pass)times.push(performance.now()-start)
              }
              return +times.sort((a,b)=>a-b)[2].toFixed(2)
            }
            const empty=measure(false)
            document.body.append(document.createElement('audio'))
            const audio=measure(false)
            const video=document.body.appendChild(document.createElement('video'))
            for(const [key,value] of Object.entries({readyState:4,duration:900,currentTime:50,paused:false}))
              Object.defineProperty(video,key,{value})
            const player=measure(true)
            window.ipc.postMessage(JSON.stringify({empty,audio,player}))
          }catch(e){window.ipc.postMessage(String(e))}
        </script></body>"#)
        .build_as_child(&parent)?;
    let result = webview2_com::wait_with_pump(rx)?;
    eprintln!("20,000 elements, median ms per 100 video progress reads {result}");
    assert!(result.starts_with('{'));
    Ok(())
}

// Run the real WebView2 media pipeline against a local feed. Only the
// hostname and path checks are substituted. No network or account required.
#[test]
fn feed_previews_and_scrolling() -> Result<()> {
    use base64::prelude::*;
    let temp = tempfile::tempdir()?;
    let mut events = EventLoopBuilder::<Msg>::with_user_event().with_any_thread(true).build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let proxy = events.create_proxy();
    let mut ctx = WebContext::new(Some(temp.path().join("Feed")));
    let script = video_progress::site_script(false, true)
        .replace("location.hostname", "'www.youtube.com'")
        .replace("location.pathname", "'/'");
    let html = include_str!("feed_test.html")
        .replace("WEBM_DATA", &BASE64_STANDARD.encode(include_bytes!("test-wallpaper.webm")));
    let _page = WebViewBuilder::new_with_web_context(&mut ctx)
        .with_bounds(rect(0, 0, 1200, 760))
        .with_initialization_script(&script)
        .with_ipc_handler(move |req| send(&proxy, "feed", req.body()))
        .with_html(&html)
        .build_as_child(&parent)?;
    let end = Instant::now() + Duration::from_secs(20);
    let mut result = String::new();
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(end);
        if Instant::now() >= end {
            *flow = ControlFlow::Exit;
        }
        if let Event::UserEvent(Msg::Command(op, arg)) = event && op == "feed" {
            result = arg;
            *flow = ControlFlow::Exit;
        }
    });
    eprintln!("Local feed {result}");
    assert!(result.starts_with("ok "), "Feed test failed or timed out: {result}");
    Ok(())
}

#[test]
fn background_music_is_excluded_from_preview_pausing() -> Result<()> {
    use base64::prelude::*;
    let temp = tempfile::tempdir()?;
    let mut events = EventLoopBuilder::<Msg>::with_user_event().with_any_thread(true).build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let proxy = events.create_proxy();
    let mut context = WebContext::new(Some(temp.path().join("Music")));
    let script = video_progress::site_script(false, true).replace("location.hostname", "'music.youtube.com'");
    // WebView2 itself may suspend silent video. Verify that our script never
    // calls pause on it, and that the separate audio clock keeps advancing.
    let html = r#"<!doctype html><ytd-video-preview>
        <video width="240" height="120" loop muted playsinline></video>
        </ytd-video-preview><script>
        if(window[Symbol.for('naut.vpRead')])window.ipc.postMessage('progress on music site')
        const v = document.querySelector('video')
        let requestedPause = false
        v.pause = ()=>{requestedPause = true; HTMLMediaElement.prototype.pause.call(v)}
        v.muted = true
        v.src = 'data:video/webm;base64,WEBM_DATA'
        const audio = new Audio()
        const wav = new Uint8Array(44 + 80000)
        const header = new DataView(wav.buffer)
        const label = (off,s)=>wav.set(new TextEncoder().encode(s),off)
        label(0,'RIFF')
        label(8,'WAVEfmt ')
        label(36,'data')
        for(const [off,val] of [[4,wav.length-8],[16,16],[24,8000],[28,16000],[40,80000]])
            header.setUint32(off,val,true)
        for(const [off,val] of [[20,1],[22,1],[32,2],[34,16]])
            header.setUint16(off,val,true)
        audio.src = URL.createObjectURL(new Blob([wav],{type:'audio/wav'}))
        audio.loop = true
        document.addEventListener('visibilitychange',()=>{
            const start = audio.currentTime
            if(document.hidden)setTimeout(()=>{
                window.ipc.postMessage(requestedPause ? 'preview hook paused video' :
                    audio.paused || audio.currentTime <= start ? 'audio clock stopped' : 'ok')
            },800)
        })
        Promise.all([v.play(),audio.play()]).then(()=>window.ipc.postMessage('playing'))
            .catch(e=>window.ipc.postMessage(String(e)))
        </script>"#.replace("WEBM_DATA", &BASE64_STANDARD.encode(include_bytes!("test-wallpaper.webm")));
    let music = WebViewBuilder::new_with_web_context(&mut context)
        .with_bounds(rect(0, 0, 800, 600))
        .with_additional_browser_args("--autoplay-policy=no-user-gesture-required")
        .with_initialization_script(&script)
        .with_ipc_handler(move |req| send(&proxy, "music", req.body()))
        .with_html(&html)
        .build_as_child(&parent)?;
    let end = Instant::now() + Duration::from_secs(15);
    let mut result = String::new();
    events.run_return(|event, _, flow| {
        *flow = ControlFlow::WaitUntil(end);
        if Instant::now() >= end {
            *flow = ControlFlow::Exit;
        }
        if let Event::UserEvent(Msg::Command(op, arg)) = event && op == "music" {
            if arg == "playing" {
                music.set_visible(false).unwrap();
                return;
            }
            result = arg;
            *flow = ControlFlow::Exit;
        }
    });
    assert_eq!(result, "ok");
    Ok(())
}

#[test]
fn private_progress_is_omitted_but_activity_still_works() -> Result<()> {
    let events = EventLoopBuilder::<Msg>::with_user_event()
        .with_any_thread(true)
        .build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let temp = tempfile::tempdir()?;
    let mut context = WebContext::new(Some(temp.path().join("PrivateProgress")));
    let (tx, rx) = std::sync::mpsc::channel();
    let script = video_progress::site_script(true, false);
    assert!(!script.contains("collectShadowVideos"));
    let _page = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .with_initialization_script(script)
        .with_ipc_handler(move |req| {let _ = tx.send(req.body().clone());})
        .with_html(r#"<video></video><script>
            if(window[Symbol.for('naut.vpRead')]||window[Symbol.for('naut.vpResume')])window.ipc.postMessage('tracker');
            const v=document.querySelector('video');
            Object.defineProperty(v,'paused',{value:false});
            v.dispatchEvent(new Event('playing'));
            window.ipc.postMessage('done');
        </script>"#)
        .build_as_child(&parent)?;
    assert_eq!(webview2_com::wait_with_pump(rx)?, "naut-video-active");
    Ok(())
}

#[test]
fn video_progress_tracks_and_resumes() -> Result<()> {
    let events = EventLoopBuilder::<Msg>::with_user_event().with_any_thread(true).build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let temp = tempfile::tempdir()?;
    let mut context = WebContext::new(Some(temp.path().join("VideoProgress")));
    let (tx, rx) = std::sync::mpsc::channel();
    let html = r#"<!doctype html><body><script>
        try {
            const read = window[Symbol.for('naut.vpRead')];
            const resume = window[Symbol.for('naut.vpResume')];
            if (typeof read !== 'function' || typeof resume !== 'function') throw Error('hooks missing');
            if (read() !== null) throw Error('empty page should be null');
            const v = document.createElement('video');
            v.style.cssText = 'width:640px;height:360px;display:block';
            let cur = 0, dur = 30, ready = 1;
            Object.defineProperty(v, 'readyState', { get: () => ready });
            Object.defineProperty(v, 'duration', { get: () => dur });
            Object.defineProperty(v, 'currentTime', { get: () => cur, set: x => { cur = x } });
            document.body.append(v);
            if (read() !== null) throw Error('short clip should be ignored');
            dur = 1800; cur = 245;
            const snap = read();
            const onSwitch=window[Symbol.for('naut.switchMedia')];
            if(onSwitch(false)!==false||onSwitch(true)[1]?.t!==245)throw Error('combined media snapshot');
            if (!snap || snap.t !== 245 || snap.d !== 1800 || snap.ended !== false) throw Error('bad snapshot ' + JSON.stringify(snap));
            cur = 0;
            resume(612);
            if (cur !== 612) throw Error('did not seek on resume: ' + cur);
            // Simulate player resetting to 0 on initial playing event
            cur = 0;
            v.dispatchEvent(new Event('playing'));
            if (cur !== 612) throw Error('did not re-apply after player reset: ' + cur);
            // Already resumed past 15s should not be overridden
            cur = 300;
            resume(120);
            if (cur !== 300) throw Error('should not override site own resume: ' + cur);
            const host = document.body.appendChild(document.createElement('div'));
            const nested = host.attachShadow({mode:'open'}).appendChild(document.createElement('div'));
            nested.attachShadow({mode:'open'}).append(v);
            if (read()?.t !== 300) throw Error('nested player missing');
            host.remove();
            if (read() !== null) throw Error('detached player returned');
            const newHost = document.body.appendChild(document.createElement('div'));
            if (read() !== null) throw Error('empty host returned');
            newHost.attachShadow({mode:'open'}).append(v);
            if (read(true)?.t !== 300) throw Error('new shadow player lost on exit');
            document.body.append(v);
            v.dispatchEvent(new Event('timeupdate'));
            Object.defineProperty(v, 'paused', { get: () => false });
            v.muted = true;
            v.loop = true;
            v.dispatchEvent(new Event('timeupdate'));
            window.ipc.postMessage('idle');
            v.loop = false;
            v.dispatchEvent(new Event('playing'));
            for (let i = 0; i < 20; i++) v.dispatchEvent(new Event('timeupdate'));
            window.ipc.postMessage('ok');
        } catch (e) {
            window.ipc.postMessage(String(e));
        }
    </script></body>"#;
    let _page = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .with_initialization_script(video_progress::site_script(false, true))
        .with_ipc_handler({
            let messages = std::cell::RefCell::new(Vec::new());
            move |req| {
                let mut messages = messages.borrow_mut();
                messages.push(req.body().clone());
                if !matches!(req.body().as_str(), "idle" | "naut-video-active") {
                    let _ = tx.send(std::mem::take(&mut *messages));
                }
            }
        })
        .with_html(html)
        .build_as_child(&parent)?;
    assert_eq!(webview2_com::wait_with_pump(rx)?, ["idle", "naut-video-active", "ok"]);
    Ok(())
}

// Check that the Tor guard script really removes the fingerprinting surfaces in WebView2.
#[test]
fn tor_guard_blocks_fingerprinting_in_webview2() -> Result<()> {
    let events = EventLoopBuilder::<Msg>::with_user_event().with_any_thread(true).build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let temp = tempfile::tempdir()?;
    let mut context = WebContext::new(Some(temp.path().join("TorGuard")));
    let (tx, rx) = std::sync::mpsc::channel();
    let page = WebViewBuilder::new_with_web_context(&mut context)
        .with_visible(false)
        .with_ipc_handler(move |req| { let _ = tx.send(req.body().clone()); })
        .with_html("<!doctype html><body>guard probe</body>")
        .build_as_child(&parent)?;
    assert!(tor::install_guard(&page)?.is_some());
    page.evaluate_script(r#"(() => {
      const out = {}
      try {
        const c = document.createElement('canvas'); c.width = 40; c.height = 40
        const ctx = c.getContext('2d'); ctx.fillStyle = '#f00'; ctx.fillRect(0, 0, 40, 40)
        out.canvas = c.toDataURL().length < 400
        out.imageData = Array.from(ctx.getImageData(0, 0, 4, 4).data).every(v => v === 255)
        ctx.font = '12px serif'; const w1 = ctx.measureText('Naut test 123').width
        ctx.font = '48px monospace'; const w2 = ctx.measureText('Naut test 123').width
        out.measure = w1 === w2 && w1 > 0
        const gl = document.createElement('canvas').getContext('webgl')
        if (gl) {
          out.gl = gl.getParameter(37445) === 'Mozilla' && gl.getParameter(37446) === 'Mozilla' && gl.getExtension('WEBGL_debug_renderer_info') === null
          const px = new Uint8Array(4); gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, px)
          out.glPixels = px.every(v => v === 0)
        } else { out.gl = true; out.glPixels = true }
        out.fonts = document.fonts.check('12px "Installed Font XYZ"') === false
        out.battery = !('getBattery' in navigator) && typeof window.BatteryManager === 'undefined'
        out.sensors = typeof window.Accelerometer === 'undefined' && typeof window.Sensor === 'undefined' && (typeof window.DeviceOrientationEvent === 'undefined' || typeof window.DeviceOrientationEvent.requestPermission === 'function')
        out.webrtc = typeof window.RTCPeerConnection === 'undefined' && typeof window.RTCDataChannel === 'undefined'
        out.nav = navigator.hardwareConcurrency === 2 && navigator.platform === 'Win32' && navigator.languages.join(',') === 'en-US,en' && navigator.userAgent.includes('Chrome/128.0.0.0') && !navigator.userAgent.includes('Edg/') && navigator.userAgentData?.platform === 'Windows' && navigator.vendor === 'Google Inc.'
        out.tz = new Date().getTimezoneOffset() === 0 && Intl.DateTimeFormat().resolvedOptions().timeZone === 'UTC'
        out.dpr = devicePixelRatio === 1 && screenX === 0 && screenY === 0
        Promise.resolve(navigator.mediaDevices && navigator.mediaDevices.enumerateDevices()).then(d => {
          out.enumerate = !d || d.length === 0
          out.gpu = navigator.gpu === undefined && navigator.getGamepads().length === 0
          window.ipc.postMessage(JSON.stringify(out))
        })
      } catch (e) { window.ipc.postMessage('Error: ' + e.message) }
    })()"#)?;
    let reply = webview2_com::wait_with_pump(rx)?;
    let value: serde_json::Value = serde_json::from_str(&reply).unwrap_or(serde_json::Value::Null);
    let keys = ["canvas", "imageData", "measure", "gl", "glPixels", "fonts", "battery", "sensors", "webrtc", "nav", "tz", "dpr", "enumerate", "gpu"];
    for key in keys {
        assert_eq!(value[key], serde_json::json!(true), "Tor guard check '{key}' failed: {reply}");
    }
    Ok(())
}

// The proxy arguments must let WebView2 reach Naut's own loopback proxy
// while all other hostnames stay unresolved inside Chromium.
#[test]
fn site_webview_loads_through_local_proxy() -> Result<()> {
    let origin = std::net::TcpListener::bind("127.0.0.1:0")?;
    let origin_addr = origin.local_addr()?;
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        for stream in origin.incoming().take(16) {
            let Ok(mut stream) = stream else { break };
            std::thread::spawn(move || {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let body = "<!doctype html><title>ok</title><body>proxy-page-ok<script>window.ipc.postMessage('PAGE:'+location.href+'|'+document.body.innerText)</script>";
                let _ = stream.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            });
        }
    });
    let temp = tempfile::tempdir()?;
    let tor = tor::Service::start(temp.path(), || {});
    assert_ne!(tor::proxy_port(), 0, "proxy port was not published");
    let events = EventLoopBuilder::<Msg>::with_user_event().with_any_thread(true).build();
    let parent = WindowBuilder::new().with_visible(false).build(&events)?;
    let mut context = WebContext::new(Some(temp.path().join("Runtime")));
    let args = browser_arguments(&Settings::default());
    let (tx, rx) = std::sync::mpsc::channel();
    let probe = "setTimeout(() => { const e = document.querySelector('error-page'); window.ipc.postMessage('PROBE:' + location.href + '|' + (document.body ? document.body.innerText : '') + '|' + (e && e.shadowRoot ? e.shadowRoot.textContent.slice(0, 300) : 'no-error-node')) }, 5000)";
    let _page = WebViewBuilder::new_with_web_context(&mut context)
        .with_additional_browser_args(&args)
        .with_visible(false)
        .with_initialization_script(probe)
        .with_ipc_handler(move |req| { let _ = tx.send(req.body().clone()); })
        .with_url(format!("http://127.0.0.1:{}/hello", origin_addr.port()))
        .build_as_child(&parent)?;
    let reply = webview2_com::wait_with_pump(rx)?;
    tor.clear_proxy_port();
    assert!(reply.starts_with("PAGE:") && reply.contains("proxy-page-ok"), "page did not load through the proxy: {reply}");
    Ok(())
}
