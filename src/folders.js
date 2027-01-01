let folders=[],folder=[],editing=null,afterEdit=null
const equal=(a,b)=>JSON.stringify(a)===JSON.stringify(b)
const pathName=path=>{
 const label=p=>({__proto__:null,toolbar:'Bookmarks Toolbar',menu:'Bookmarks Menu',unfiled:'Other Bookmarks',mobile:'Mobile Bookmarks'})[p]||p
 return path.length?[label(path[0]),...path.slice(1)].join('  /  '):'All bookmarks'
}
function openFolder(dest){
 leaveEditor();folder=dest;category='marks';pageNo=0;queryText='';$('#filter').value=''
 all('#categories button').forEach((b,i)=>b.classList.toggle('on',i===0))
 if(state?.panel!=='bookmarks')send('library')
 else fetchRows()
}
function editEntry(entry){
 if(entry.path){
  openFolder(entry.path)
  editFolder(entry.path,entry.revision)
 }else{
  openFolder(entry.mark.folder||[])
  editBookmark(entry.id,entry.mark,entry.revision)
 }
}
function folderRows(children,revision){
 $('#folderActions').hidden=category!=='marks'
 $('#up').disabled=!folder.length
 $('#currentFolder').textContent=pathName(folder)
 $('#currentFolder').title=pathName(folder)
 if(category!=='marks'||queryText)return 0
 let n=0
 for(const id of children){
  const path=folders[id]
  if(!path||path.length!==folder.length+1||!isDescendant(folder,path))continue
  const el=document.createElement('div');el.className='row'
  el.innerHTML='<button class="subfolder">'+icon('folder')+'<span></span></button><button class="x" aria-label="Edit folder" title="Edit folder">'+icon('pencil')+'</button>'
  el.querySelector('span').textContent=path.at(-1);el.firstChild.onclick=()=>openFolder(path)
  el.lastChild.onclick=()=>editFolder(path,revision)
  if(typeof attachSidebarFolderDrag==='function')attachSidebarFolderDrag(el,path)
  $('#list').append(el);n++
 }
 return n
}
function leaveEditor(){
 $('#folderConfirmation')?.remove()
 editing=null;afterEdit=null;$('#editor').hidden=true;$('#bookmarks').hidden=false
}
function folderDeleted(path){
 if(isDescendant(path,folder))folder=path.slice(0,-1)
 if(editing?.folder&&equal(editing.path,path))leaveEditor()
 // The updated catalog fetches rows once the folder IDs have been rebuilt.
}
function folderConfirmation(path,revision,cancel,close){
 const panel=document.createElement('div')
 panel.className='folderConfirm'
 panel.innerHTML='<p></p><button type="button">Cancel</button><button type="button" class="danger">Delete folder</button>'
 panel.firstChild.textContent='Delete “'+path.at(-1)+'” and all bookmarks and subfolders inside it?'
 panel.querySelector('button').onclick=cancel
 panel.lastChild.onclick=()=>{
  close()
  send('dropfolder',JSON.stringify([path,revision]))
 }
 return panel
}
function editorDone(){
 if(!editing)return
 const dest=afterEdit||folder
 leaveEditor();openFolder(dest)
}
function showEditor(title,name,path,old=null){
 $('#bookmarks').hidden=true;$('#editor').hidden=false
 $('#editorTitle').textContent=title
 const select=$('#parent');select.replaceChildren()
 for(const f of [[],...folders]){
  if(old&&equal(f.slice(0,old.length),old))continue
  select.add(new Option(pathName(f),JSON.stringify(f)))
 }
 select.value=JSON.stringify(path);$('#itemName').value=name
 $('#itemName').maxLength=editing.folder?120:240
 $('#itemName').required=editing.folder
 $('#itemUrl').required=!editing.folder
 $('#urlLabel').hidden=editing.folder
 $('#newChild').hidden=editing.folder
 $('#child').hidden=true;$('#childName').value=''
 $('#deleteItem').hidden=editing.folder?!old:editing.id===null
 $('#deleteItem').textContent=editing.folder?'Delete folder…':'Remove bookmark'
 $('#itemName').focus();$('#itemName').select()
}
function editBookmark(id,m,revision=state.revision){
 editing={folder:false,id,revision}
 $('#itemUrl').value=m.url
 showEditor(id===null?'Add bookmark':'Edit bookmark',m.title||m.url,id===null?(folder.length?folder:defaultFolder):(m.folder||[]))
}
function editFolder(path=null,revision=state.revision){
 editing={folder:true,path,revision}
 showEditor(path?'Edit folder':'New folder',path?.at(-1)||'',path?path.slice(0,-1):folder,path)
}
function initFolders(){
 $('#filter').insertAdjacentHTML('afterend','<div id="folderActions" class="row"><button id="up" class="icon" title="Parent folder">'+icon('back')+'</button><b id="currentFolder"></b><button id="createFolder" class="icon" title="New folder">'+icon('addfolder')+'</button></div>')
 $('#up').onclick=()=>openFolder(folder.slice(0,-1))
 $('#createFolder').onclick=()=>editFolder()
 $('#newChild').onclick=()=>{$('#child').hidden=!$('#child').hidden;$('#childName').focus()}
 $('#cancelEdit').onclick=leaveEditor
 $('#editor').onsubmit=e=>{
  e.preventDefault()
  let dest=JSON.parse($('#parent').value),title=$('#itemName').value.trim()
  afterEdit=dest
  if(editing.folder)send('folder',JSON.stringify([editing.path,dest,title,editing.revision]))
  else{
   const child=$('#childName').value.trim()
   if(!$('#child').hidden&&child){dest=[...dest,child];afterEdit=dest}
   send('edit',JSON.stringify([editing.id,{title,url:$('#itemUrl').value.trim(),folder:dest},!$('#child').hidden&&!!child,editing.revision]))
  }
 }
 $('#deleteItem').onclick=()=>{
  if(editing.folder){
   const editor=$('#editor')
   const cancel=()=>{panel.remove();editor.hidden=false;$('#deleteItem').focus()}
   const panel=folderConfirmation(editing.path,editing.revision,cancel,leaveEditor)
   panel.id='folderConfirmation'
   editor.hidden=true;editor.after(panel);panel.querySelector('button').focus()
  }
  else{send('forget',JSON.stringify(['marks',editing.id,editing.revision]));leaveEditor()}
 }
}
