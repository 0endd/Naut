// Docked tools
const sources = new Map(), sheets = new Map(), changes = new Map(), points = new Map();
const debugNote = byId('debug-note'), sheetNote = byId('sheet-note');
let currentScript, currentSheet, pausedFrame, pausePending = false;
let debugging = false, logging = false, picking = false;
let monitorTimer, toolVersion = 0;
const filesLimit = 400;

function filterLog(row) {
    const level = byId('log-level').value;
    const query = byId('log-filter').value.toLowerCase();
    row.hidden = !!((level && level !== row.dataset.level) || (query && !row.textContent.toLowerCase().includes(query)));
}
byId('log-level').onchange = byId('log-filter').oninput = () => {
    for (const row of byId('output').children) filterLog(row);
};

for (const tab of mainTabs) {
    const entry = element('button', 'small-button');
    entry.append(tab.firstElementChild.cloneNode(true), tab.textContent);
    entry.onclick = () => {
        byId('tools-list').hidePopover();
        tab.click();
        if (tab.id !== 'console') tab.focus();
    };
    byId('tools-list').append(entry);
}

async function setPicker(enabled) {
    picking = enabled;
    byId('pick').setAttribute('aria-pressed', String(enabled));
    try {
        if (enabled) await request('overlay_enable');
        await request('inspect', {enabled:picking});
    } catch (error) {
        picking = false;
        byId('pick').setAttribute('aria-pressed','false');
        notice(details,error.message);
    }
}
byId('pick').onclick = () => {
    selectMode('elements');
    setPicker(!picking);
};

async function revealNode(backend) {
    setPicker(false);
    const version = documentVersion;
    try {
        const path = [];
        let id = backend;
        let record = records.get(id);
        while (!record && path.length < 60) {
            const {node} = await request('children',{node:id});
            path.unshift(node);
            if (!node.parentId) break;
            const parent = await request('describe',{node:node.parentId});
            id = parent.node.backendNodeId;
            record = records.get(id);
        }
        if (version !== documentVersion) return;
        for (const child of path) {
            if (record?.row) await expand(record,true);
            if (version !== documentVersion) return;
            record = records.get(child.backendNodeId) || {node:child,parent:record};
        }
        if (!record) return;
        clearSearch();
        if (!record.row) {
            tree.hidden=true;
            results.hidden=false;
            byId('clear-search').hidden=false;
            const button=element('button','search-result');
            labelNode(button,record.node);
            results.replaceChildren(button);
            selectNode(record,button);
        } else {
            selectNode(record);
            record.row.scrollIntoView({block:'nearest'});
        }
    } catch (error) { notice(details,error.message); }
}

function filterFiles(list, input) {
    const query=input.value.toLowerCase();
    for (const button of list.children) button.hidden=!button.title.toLowerCase().includes(query);
}
byId('script-filter').oninput = e => filterFiles(byId('scripts'),e.target);
byId('sheet-filter').oninput = e => filterFiles(byId('sheets'),e.target);
function addFile(item, css) {
    const files=css?sheets:sources;
    if (files.has(item.id) || files.size >= filesLimit) return;
    const list=byId(css?'sheets':'scripts');
    const file=item.url?.split('/').pop() || (css?'Style sheet':'Document');
    item.label=(item.inline?'Inline CSS':file)+(item.line?' · '+(item.line+1):'');
    const button=item.button=element('button','',item.label);
    button.title=(item.url||item.label)+' · '+item.label;
    button.onclick=()=>css?readSheet(item):readScript(item);
    files.set(item.id,item);
    list.append(button);
    button.hidden=!button.title.toLowerCase().includes(byId(css?'sheet-filter':'script-filter').value.toLowerCase());
    if (css && mode==='styles' && !currentSheet) readSheet(item);
    if (!css && mode==='debug' && !currentScript) readScript(item);
}
function markFile(old, next) {
    old?.button.removeAttribute('aria-current');
    next.button.setAttribute('aria-current','true');
}

function pointKey(item,line) { return item.id+':'+line; }
function drawPoints() {
    const list = byId('points');
    list.replaceChildren();
    for (const [key,p] of points) {
        const button = element('button','', '×  '+p.item.label+' · '+(p.line+1));
        button.title='Remove breakpoint';
        button.onclick=()=>togglePoint(p.item,p.line);
        list.append(button);
    }
}
async function togglePoint(item,line) {
    const key=pointKey(item,line);
    try {
        if (points.has(key)) {
            await request('remove_break',{breakpoint:points.get(key).id});
            points.delete(key);
        } else {
            const result=await request('break',{script:item.id,line,column:line===item.line?item.column||0:0});
            if (!sources.has(item.id)) return;
            const actual=result.actualLocation.lineNumber;
            points.set(pointKey(item,actual),{id:result.breakpointId,item,line:actual});
        }
        drawPoints();
        if (item===currentScript) paintLines(item);
    } catch { debugNote.textContent='Choose an executable line.'; }
}
function paintLines(item,focus) {
    const pane=byId('source-lines');
    const top=pane.scrollTop;
    const fragment=document.createDocumentFragment();
    const lines=item.lines;
    let target;
    // Keep very long modules usable without creating thousands of controls.
    const offset=Math.max(0,Math.min(lines.length-500,(focus??item.line)-item.line-200));
    const chunk=(label,line)=>{
        const b=element('button','small-button',label);
        b.onclick=()=>paintLines(item,line);
        fragment.append(b);
    };
    if (offset) chunk('Previous lines',item.line+offset-260);
    for(let i=offset;i<Math.min(lines.length,offset+500);i++) {
        const line=i+item.line;
        const row=element('div','line');
        const button=element('button','',line+1);
        button.title='Toggle breakpoint on line '+(line+1);
        button.setAttribute('aria-pressed',String(points.has(pointKey(item,line))));
        button.onclick=()=>togglePoint(item,line);
        row.append(button,lines[i]);
        if (pausedFrame?.id===item.id && pausedFrame.line===line) row.classList.add('paused');
        if (focus===line) target=row;
        fragment.append(row);
    }
    if (offset+500<lines.length) chunk('Next lines',item.line+offset+660);
    pane.replaceChildren(fragment);
    if (target) target.scrollIntoView({block:'center'}); else pane.scrollTop=top;
}
async function readScript(item,focus) {
    if (!item) return;
    if (currentScript!==item) {
        if (currentScript) delete currentScript.lines;
        markFile(currentScript,item);
        currentScript=item;
    }
    const pane=byId('source-lines');
    try {
        if (!item.lines) {
            notice(pane,'Loading source…');
            if (item.length>1400000) throw Error('Source is too large for this viewer.');
            const result=await request('script',{script:item.id});
            if (currentScript!==item) return;
            item.lines=result.scriptSource.split(/\r?\n/);
        }
        paintLines(item,focus);
    } catch(error) { if (currentScript===item) notice(pane,error.message); }
}
function showPause(data) {
    pausedFrame=data?.stack[0];
    pausePending=false;
    byId('debug').classList.toggle('stopped',!!data);
    byId('pause').textContent=data?'Resume':'Pause';
    for (const step of document.querySelectorAll('[data-step]')) step.disabled=!data;
    debugNote.textContent=data?'Paused · '+data.reason:'Running';
    const stack=byId('stack');
    stack.replaceChildren();
    if (data) {
        selectMode('debug');
        for (const frame of data.stack) {
            const b=element('button','',(frame.function||'(anonymous)')+' · '+(frame.line+1));
            b.onclick=()=>readScript(sources.get(frame.id),frame.line);
            stack.append(b);
        }
        if (pausedFrame) readScript(sources.get(pausedFrame.id),pausedFrame.line);
    } else if (currentScript?.lines) paintLines(currentScript);
}
async function debugAction(op) {
    try {
        if (op==='pause') {
            pausePending=true;
            byId('pause').textContent='Resume';
            debugNote.textContent='Waiting for JavaScript…';
        }
        await request(op);
    } catch(error) {
        pausePending=false;
        byId('pause').textContent=pausedFrame?'Resume':'Pause';
        debugNote.textContent=error.message;
    }
}
byId('pause').onclick=()=>debugAction(pausedFrame||pausePending?'resume':'pause');
for(const step of document.querySelectorAll('[data-step]')) step.onclick=()=>debugAction(step.dataset.step);

const editor=byId('css-source');
function setSheetButtons() {
    byId('apply-sheet').disabled=editor.disabled || editor.value===currentSheet?.text;
    byId('undo-sheet').disabled=editor.disabled || (!changes.has(currentSheet?.id) && editor.value===currentSheet?.text);
}
editor.oninput=setSheetButtons;
editor.onkeydown=e=>{
    if (e.ctrlKey && e.key.toLowerCase()==='s') {
        e.preventDefault();
        byId('apply-sheet').click();
    }
};
async function readSheet(item) {
    if (!item || item===currentSheet) return;
    if (currentSheet && !editor.disabled && editor.value!==currentSheet.text) {
        sheetNote.textContent='Apply or revert your edits first.';
        return;
    }
    if (currentSheet) delete currentSheet.text;
    markFile(currentSheet,item);
    currentSheet=item;
    editor.disabled=true;
    editor.value='';
    setSheetButtons();
    sheetNote.textContent='Loading…';
    try {
        if(item.length>400000) throw Error('Style sheet exceeds editor limit.');
        const {text}=await request('sheet',{sheet:item.id});
        if (item!==currentSheet) return;
        item.text=editor.value=text;
        editor.disabled=false;
        sheetNote.textContent='Edits last until reload';
        setSheetButtons();
    } catch(error) { if(item===currentSheet) sheetNote.textContent=error.message; }
}
async function applySheet(undo) {
    const item=currentSheet;
    if (!item) return;
    const original=changes.get(item.id)?.original??item.text;
    const text=undo?original:editor.value;
    if (new TextEncoder().encode(JSON.stringify({text})).length>520000) {
        sheetNote.textContent='CSS exceeds editor limit.';
        return;
    }
    if (!changes.has(item.id) && changes.size>=10) {
        sheetNote.textContent='Revert a previous sheet to edit more.';
        return;
    }
    editor.disabled=true;
    setSheetButtons();
    try {
        if(text!==item.text) await request('edit_sheet',{sheet:item.id,text});
        if (item!==currentSheet) return;
        item.text=editor.value=text;
        if (text===original) changes.delete(item.id);
        else changes.set(item.id,{original,label:item.label});
        item.button.textContent=(changes.has(item.id)?'● ':'')+item.label;
        sheetNote.textContent=undo?'Reverted':'Applied until reload';
        loadDetails();
    } catch(error) { sheetNote.textContent=error.message; }
    finally {
        if (item===currentSheet) {
            editor.disabled=false;
            setSheetButtons();
        }
    }
}
byId('apply-sheet').onclick=()=>applySheet(false);
byId('undo-sheet').onclick=()=>applySheet(true);
function showChanges(parent) {
    if(!changes.size) notice(parent,'Apply CSS in Style Editor to see changed style sheets.');
    for(const [id,change] of changes) {
        const b=element('button','small-button','● '+change.label);
        b.onclick=()=>{selectMode('styles');readSheet(sheets.get(id));};
        parent.append(b);
    }
}

window.receiveTools = batch => {
    for(const [kind,data] of batch) {
        switch(kind) {
            case 'Debugger.scriptParsed': addFile(data,false); break;
            case 'Debugger.paused': showPause(data); break;
            case 'Debugger.resumed': showPause(null); break;
            case 'Runtime.executionContextsCleared':
                sources.clear();
                currentScript=null;
                byId('scripts').replaceChildren();
                byId('source-lines').replaceChildren();
                points.clear();
                drawPoints();
                showPause(null);
                break;
            case 'CSS.styleSheetAdded': addFile(data,true); break;
            case 'CSS.styleSheetRemoved':
                sheets.get(data.id)?.button.remove();
                changes.delete(data.id);
                sheets.delete(data.id);
                if(currentSheet?.id===data.id) {
                    currentSheet=null;
                    editor.value='';
                    editor.disabled=true;
                    setSheetButtons();
                    if (mode==='styles') readSheet(sheets.values().next().value);
                }
                break;
            case 'Overlay.inspectNodeRequested': revealNode(data.node); break;
            case 'Overlay.inspectModeCanceled':
                picking=false;
                byId('pick').setAttribute('aria-pressed','false');
                break;
            case 'Runtime.consoleAPICalled': case 'Runtime.exceptionThrown':
                writeConsole(data.text,data.level);
                break;
        }
    }
};

const dataTools = ['performance','memory','storage','access','application'];
const views = {};
let live = true, busy = false, samples=[], lastMetrics;
function table(labels,rows) {
    const box=element('table');
    const head=box.createTHead().insertRow();
    for (const label of labels) head.append(element('th','',label));
    const body=box.createTBody();
    for(const values of rows) {
        const row=body.insertRow();
        for(const value of values) row.insertCell().textContent=value??'—';
    }
    return box;
}
function chart(values) {
    const canvas=element('canvas');
    canvas.width=1200; canvas.height=92;
    const ctx=canvas.getContext('2d');
    const max=Math.max(1,...values);
    ctx.fillStyle='#353537';
    for(let y=12;y<92;y+=20) ctx.fillRect(0,y,1200,1);
    for(let x=0;x<1200;x+=60) ctx.fillRect(x,0,1,92);
    ctx.fillStyle='#2687d7';
    values.forEach((v,i)=>{
        const height=80*v/max;
        ctx.fillRect(i*20,92-height,18,height);
    });
    return canvas;
}
async function readData(name,version) {
    if (busy || version!==toolVersion || mode!==name) return;
    const view=views[name];
    busy=true;
    clearTimeout(monitorTimer);
    try {
        let rows=[], labels=[], summary='', value;
        if(name==='performance') {
            const result=await request('metrics');
            if (version!==toolVersion) return;
            const stats=Object.fromEntries(result.metrics.map(m=>[m.name,m.value]));
            const elapsed=stats.Timestamp-(lastMetrics?.Timestamp??stats.Timestamp);
            const delta=k=>stats[k]-(lastMetrics?.[k]??stats[k]);
            value=elapsed>0?Math.max(0,delta('TaskDuration')/elapsed*100):0;
            summary='Main thread · '+value.toFixed(1)+'% busy';
            labels=['Metric','Total','Since last sample'];
            for(const [key,title] of [['TaskDuration','Tasks'],['ScriptDuration','Scripts'],['LayoutDuration','Layout'],['RecalcStyleDuration','Style calculation'],['LayoutCount','Layouts'],['RecalcStyleCount','Style recalculations']]) {
                if (stats[key]===undefined) continue;
                const fmt=n=>key.endsWith('Duration')?(n*1000).toFixed(2)+' ms':n;
                rows.push([title,fmt(stats[key]),fmt(delta(key))]);
            }
            lastMetrics=stats;
        } else if(name==='memory') {
            const [heap,dom]=await Promise.all([request('heap'),request('counters')]);
            value=heap.usedSize;
            summary='JS heap · '+formatSize(value);
            labels=['Page memory','Current value'];
            rows=[['JavaScript heap used',formatSize(value)],['Heap allocated',formatSize(heap.totalSize)],['Array buffers',formatSize(heap.backingStorageSize)],['Documents',dom.documents],['DOM nodes',dom.nodes],['Event listeners',dom.jsEventListeners]];
        } else if(name==='storage') {
            const data=await request('storage');
            summary=formatSize(data.usage)+' used · '+formatSize(data.quota)+' quota';
            labels=['Storage for this origin','Usage'];
            rows=data.usageBreakdown.map(e=>[e.storageType.replaceAll('_',' '),formatSize(e.usage)]);
            if(!rows.length) rows.push(['No quota-managed site data',formatSize(0)]);
        } else if(name==='access') {
            const {nodes}=await request('accessibility');
            labels=['Role','Accessible name','State'];
            for(const n of nodes) {
                if(n.ignored)continue;
                const props=(n.properties||[]).filter(p=>['checked','selected','focused','disabled','expanded','required','level'].includes(p.name));
                rows.push([n.role?.value,n.name?.value?.slice(0,280),props.map(p=>p.name+' '+p.value?.value).join(', ')]);
                if(rows.length===500)break;
            }
            summary=rows.length+' nodes · depth 5';
        } else {
            const {frameTree}=await request('frames');
            labels=['Frame','Origin','Document','Security context'];
            function visit({frame,childFrames},depth) {
                if(rows.length>=300)return;
                let path='—';
                try {
                    const u=new URL(frame.url);
                    if (['http:','https:'].includes(u.protocol)) path=u.pathname.slice(0,300);
                } catch {}
                rows.push([depth?frame.name||'Embedded frame':'Top level',frame.securityOrigin,path,frame.secureContextType]);
                for(const child of childFrames||[]) visit(child,depth+1);
            }
            visit(frameTree,0);
            summary=rows.length+(rows.length===1?' frame':' frames');
        }
        if (version!==toolVersion) return;
        view.summary.textContent=summary;
        view.body.replaceChildren();
        if (value!==undefined) {
            samples.push(value);
            if(samples.length>60)samples.shift();
            view.body.append(chart(samples));
        }
        view.body.append(table(labels,rows));
        view.filter();
    } catch(error) {
        if(version===toolVersion) notice(view.body,error.message);
    } finally {
        if(version===toolVersion) {
            busy=false;
            if(live&&view.realtime)monitorTimer=setTimeout(()=>readData(name,version),1000);
        }
    }
}

for(const name of dataTools) {
    const panel=byId(name+'-panel'),bar=panel.firstElementChild;
    const body=panel.lastElementChild;
    const realtime=name==='performance'||name==='memory';
    const summary=element('strong');
    const search=element('input');
    search.type='search';
    search.placeholder='Filter '+byId(name).textContent;
    search.setAttribute('aria-label',search.placeholder);
    const filter=()=>{
        const query=search.value.toLowerCase();
        for (const tr of body.querySelectorAll('tbody tr')) tr.hidden=!!query&&!tr.textContent.toLowerCase().includes(query);
    };
    search.oninput=filter;
    const refresh=element('button','small-button','Refresh');
    refresh.onclick=()=>readData(name,toolVersion);
    bar.append(refresh);
    const toggle=element('button','small-button','Pause');
    if(realtime) {
        toggle.onclick=()=>{
            live=!live;
            toggle.textContent=live?'Pause':'Resume';
            if (live) readData(name,toolVersion);
            else clearTimeout(monitorTimer);
        };
        bar.append(toggle);
    }
    if(name==='memory') {
        const collect=element('button','small-button','Collect garbage');
        collect.onclick=async()=>{
            collect.disabled=true;
            try {
                await request('collect');
                readData(name,toolVersion);
            } catch(error) { summary.textContent=error.message; }
            finally { collect.disabled=false; }
        };
        bar.append(collect);
    }
    bar.append(search,summary);
    views[name]={summary,body,realtime,toggle,filter};
}

async function activateTools(previous,next) {
    byId(next).scrollIntoView({block:'nearest',inline:'nearest'});
    if(picking&&next!=='elements')setPicker(false);
    if(previous===next)return;
    const version=++toolVersion;
    clearTimeout(monitorTimer);
    busy=false;
    live=true;
    samples=[];
    lastMetrics=null;
    if (previous==='performance') request('performance_disable').catch(()=>{});
    if (views[previous]) views[previous].body.replaceChildren();
    try {
        if((next==='console'||next==='debug')&&!logging) {
            logging=true;
            await request('runtime_enable').catch(e=>{logging=false;throw e;});
        }
        if(next==='debug'&&!debugging) {
            debugging=true;
            debugNote.textContent='Loading scripts…';
            await request('debug_enable');
            if(!pausedFrame)debugNote.textContent=sources.size?'Click a line number to break':'Waiting for page scripts';
        }
        if(next==='styles') {
            await enableCSS();
            if(!sheets.size)sheetNote.textContent='No author style sheets';
            if(!currentSheet && mode===next)readSheet(sheets.values().next().value);
        }
        if (views[next]) {
            const view=views[next];
            view.toggle.textContent='Pause';
            notice(view.body,'Reading page…');
            if(next==='performance')await request('performance_enable');
            readData(next,version);
        }
    } catch(error) {
        if(next==='debug'){debugging=false;debugNote.textContent=error.message;}
        if(next==='console'){logging=false;writeConsole(error.message,'error');}
        if(next==='styles')sheetNote.textContent=error.message;
        if(views[next])notice(views[next].body,error.message);
    }
}
window.refreshInspector=()=>{
    if(views[mode])readData(mode,toolVersion);
    readInspectorDocument();
};
readInspectorDocument();
