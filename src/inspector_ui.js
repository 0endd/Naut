const byId = id => document.getElementById(id);
const send = (kind, value = '') => window.ipc.postMessage(JSON.stringify([kind, value]));

const tree = byId('tree');
const results = byId('results');
const details = byId('style-content');
const requests = new Map();
const records = new Map();

let serial = 0;
let documentVersion = 0;
let selectionVersion = 0;
let searchVersion = 0;
let selected = null;
let selectedResult = null;
let mode = 'elements';
let styleMode = 'layout';
const rulesPane = byId('rules-content');

function request(op, arguments_ = {}) {
    const id = ++serial;
    return new Promise((resolve, reject) => {
        const timeout = setTimeout(() => {
            requests.delete(id);
            reject(Error('The page did not respond.'));
        }, 4500);
        requests.set(id, { resolve, reject, timeout });
        send('rpc', JSON.stringify({ id, op, ...arguments_ }));
    });
}

window.report = (kind, text) => {
    if (kind === 'network-state' || kind === 'network-error') {
        networkState(kind, text);
        return;
    }
    if (kind === 'console') {
        writeConsole(text);
        return;
    }
    if (kind !== 'rpc') return;
    const reply = JSON.parse(text);
    const task = requests.get(reply.id);
    if (!task) return;
    requests.delete(reply.id);
    clearTimeout(task.timeout);
    if (reply.error) task.reject(Error(reply.error));
    else task.resolve(reply.result);
};

function element(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
}

function notice(parent, message) {
    parent.replaceChildren(element('p', 'notice', message));
}

function nameOf(node) {
    const attrs = node.attributes || [];
    const key = attrs.findIndex((value, i) => i % 2 === 0 && value === 'id');
    const id = key < 0 ? '' : attrs[key + 1];
    return (node.localName || node.nodeName.toLowerCase()) + (id ? '#' + id.slice(0, 38) : '');
}

function labelNode(row, node) {
    const name = node.localName || node.nodeName.toLowerCase();
    if (node.nodeType === 3 || node.nodeType === 8) {
        const text = String(node.nodeValue || '').trim().replace(/\s+/g, ' ');
        const preview = text.slice(0, 140) + (text.length > 140 ? '…' : '');
        row.append(element('span', node.nodeType === 8 ? 'comment' : 'val', node.nodeType === 8 ? '<!-- ' + preview + ' -->' : JSON.stringify(preview)));
        return;
    }
    if (node.nodeType === 10) {
        row.append(element('span', 'tag', '<!DOCTYPE ' + node.nodeName + '>'));
        return;
    }
    row.append(element('span', 'tag', '<' + name));
    const attributes = node.attributes || [];
    for (let i = 0; i < Math.min(attributes.length, 14); i += 2) {
        const value = attributes[i + 1];
        row.append(
            element('span', 'attr', ' ' + attributes[i] + '='),
            element('span', 'val', JSON.stringify(value.slice(0, 130) + (value.length > 130 ? '…' : '')))
        );
    }
    if (attributes.length > 14) row.append(element('span', 'preview', ' …'));
    row.append(element('span', 'tag', '>'));
}

function meaningful(nodes) {
    return (nodes || []).filter(node => node.nodeType !== 3 || /\S/.test(node.nodeValue || ''));
}

function branch(node, parent = null, depth = 0) {
    const container = element('div', 'branch');
    const row = element('div', 'node');
    const arrow = element('span', 'twisty');
    arrow.setAttribute('aria-hidden', 'true');
    const group = element('div', 'tree-group');
    group.setAttribute('role', 'group');
    group.hidden = true;
    const children = meaningful(node.children);
    const hasChildren = children.length > 0 || !!node.childNodeCount;
    if (hasChildren) {
        arrow.innerHTML = '<svg viewBox="0 0 16 16"><path d="m6 3 5 5-5 5"/></svg>';
        arrow.dataset.twisty = '';
        row.setAttribute('aria-expanded', 'false');
    }
    const record = { node, parent, depth, row, group, children, hasChildren,
        resolved: Array.isArray(node.children) && node.children.length >= (node.childNodeCount || 0) };
    records.set(node.backendNodeId, record);
    row.dataset.node = String(node.backendNodeId);
    row.setAttribute('role', 'treeitem');
    row.setAttribute('aria-level', String(depth + 1));
    row.setAttribute('aria-selected', 'false');
    row.tabIndex = -1;
    row.style.setProperty('--depth', depth);
    row.append(arrow);
    labelNode(row, node);
    container.append(row, group);
    return container;
}

function showChildren(record) {
    if (record.group.childElementCount) return;
    let count = 0;
    const appendBatch = () => {
        const end = Math.min(record.children.length, count + 150);
        while (count < end) record.group.append(branch(record.children[count++], record, record.depth + 1));
        if (count < record.children.length) {
            const more = element('button', 'small-button', 'Show more nodes');
            more.onclick = () => { more.remove(); appendBatch(); };
            record.group.append(more);
        }
    };
    appendBatch();
}

async function expand(record, open = record.group.hidden) {
    if (!record.hasChildren) return;
    const openedVersion = documentVersion;
    record.group.hidden = !open;
    record.row.setAttribute('aria-expanded', String(open));
    if (!open) return;
    if (!record.resolved) {
        if (!record.pending) {
            const version = documentVersion;
            record.pending = request('children', { node: record.node.backendNodeId })
                .then(({ node }) => {
                    if (version !== documentVersion) return;
                    record.children = meaningful(node.children);
                    record.resolved = true;
                    if (!record.children.length) {
                        record.hasChildren = false;
                        record.row.removeAttribute('aria-expanded');
                        record.row.firstChild.replaceChildren();
                    }
                }).finally(() => { record.pending = null; });
        }
        try { await record.pending; }
        catch (error) { notice(record.group, error.message); return; }
    }
    if (openedVersion === documentVersion && record.resolved) showChildren(record);
}

function updateBreadcrumb(record) {
    const path = [];
    for (let step = record; step; step = step.parent) path.unshift(step);
    const crumbs = byId('crumbs');
    crumbs.replaceChildren();
    for (const step of path) {
        if (crumbs.childElementCount) crumbs.append(element('span', '', '›'));
        const button = element('button', 'small-button', nameOf(step.node));
        if (step === record) button.setAttribute('aria-current', 'true');
        button.onclick = () => {
            clearSearch();
            selectNode(step);
            step.row?.focus();
        };
        crumbs.append(button);
    }
    crumbs.scrollLeft = crumbs.scrollWidth;
}

function selectNode(record, resultButton = null) {
    const old = selected?.row;
    if (old) {
        old.tabIndex = -1;
        old.setAttribute('aria-selected', 'false');
    }
    selectedResult?.removeAttribute('aria-selected');
    selectedResult = resultButton;
    selectedResult?.setAttribute('aria-selected', 'true');
    selected = record;
    if (record.row) {
        record.row.tabIndex = 0;
        record.row.setAttribute('aria-selected', 'true');
    }
    updateBreadcrumb(record);
    loadDetails();
}

function rootsInTree() {
    return [...tree.querySelectorAll('[role=treeitem]')].filter(row => !row.closest('[hidden]'));
}

tree.onclick = event => {
    const row = event.target.closest('[data-node]');
    if (!row) return;
    const record = records.get(Number(row.dataset.node));
    selectNode(record);
    row.focus({ preventScroll: true });
    if (event.target.closest('[data-twisty]')) expand(record);
};

tree.onkeydown = async event => {
    const row = event.target.closest('[data-node]');
    const record = row && records.get(Number(row.dataset.node));
    if (!record) return;
    const rows = rootsInTree();
    const i = rows.indexOf(row);
    let focus;
    switch (event.key) {
        case 'ArrowDown': focus = rows[i + 1]; break;
        case 'ArrowUp': focus = rows[i - 1]; break;
        case 'Home': focus = rows[0]; break;
        case 'End': focus = rows.at(-1); break;
        case 'ArrowRight':
            event.preventDefault();
            if (record.group.hidden) await expand(record, true);
            else record.group.querySelector('[data-node]')?.focus();
            return;
        case 'ArrowLeft':
            if (!record.group.hidden) { event.preventDefault(); await expand(record, false); return; }
            focus = record.parent?.row;
            break;
        case 'Enter': case ' ':
            event.preventDefault();
            selectNode(record);
            return;
        default: return;
    }
    event.preventDefault();
    if (focus) {
        selectNode(records.get(Number(focus.dataset.node)));
        focus.focus();
    }
};

async function readInspectorDocument() {
    const version = ++documentVersion;
    ++selectionVersion;
    clearSearch();
    selected = null;
    records.clear();
    styleData = null;
    rulesPane.replaceChildren();
    byId('crumbs').replaceChildren();
    notice(tree, 'Reading document…');
    notice(details, 'Select an element to inspect its styles.');
    try {
        await request('dom_enable');
        const { root } = await request('document');
        if (version !== documentVersion || !root) return;
        tree.replaceChildren(...meaningful(root.children).map(node => branch(node)));
        const recordsRoot = [...records.values()];
        const html = recordsRoot.find(record => record.node.localName === 'html') || recordsRoot[0];
        if (!html) { notice(tree, 'This document has no HTML nodes.'); return; }
        await expand(html, true);
        if (version !== documentVersion) return;
        const body = html.children.find(node => node.localName === 'body');
        const initial = body ? records.get(body.backendNodeId) || html : html;
        if (initial !== html) await expand(initial, true);
        if (version === documentVersion) selectNode(initial);
    } catch (error) {
        if (version === documentVersion) notice(tree, error.message);
    }
}

function clearSearch() {
    ++searchVersion;
    byId('query').value = '';
    byId('clear-search').hidden = true;
    results.hidden = true;
    results.replaceChildren();
    tree.hidden = false;
}

byId('clear-search').onclick = clearSearch;
byId('query').oninput = () => { if (!byId('query').value) clearSearch(); };
byId('search').onsubmit = async event => {
    event.preventDefault();
    const query = byId('query').value.trim();
    if (!query) { clearSearch(); return; }
    const version = ++searchVersion;
    tree.hidden = true;
    results.hidden = false;
    byId('clear-search').hidden = false;
    notice(results, 'Searching the page…');
    let search;
    try {
        const match = await request('search', { query });
        search = match.searchId;
        if (version !== searchVersion) return;
        if (!match.resultCount) { notice(results, 'No matching HTML.'); return; }
        const count = Math.min(match.resultCount, 16);
        const { nodeIds } = await request('search_results', { search, count });
        const descriptions = await Promise.allSettled(nodeIds.map(node => request('describe', { node })));
        if (version !== searchVersion) return;
        results.replaceChildren(element('p', 'notice', match.resultCount + (match.resultCount === 1 ? ' match' : ' matches') + (match.resultCount > count ? ' · first ' + count : '')));
        for (const entry of descriptions) {
            if (entry.status !== 'fulfilled') continue;
            const node = entry.value.node;
            const button = element('button', 'search-result');
            button.type = 'button';
            labelNode(button, node);
            button.onclick = () => selectNode(records.get(node.backendNodeId) || { node, parent: null }, button);
            results.append(button);
        }
    } catch (error) {
        if (version === searchVersion) notice(results, error.message);
    } finally {
        if (search) request('end_search', { search }).catch(() => {});
    }
};

let cssReady = null;
let styleData = null;

function displayDeclarations(parent, declarations, filter) {
    const authored = declarations?.some(property=>property.range);
    for (const property of declarations || []) {
        if (authored && !property.range) continue;
        if (!property.name || property.disabled || property.parsedOk === false || property.implicit) continue;
        const value = String(property.value || '');
        if (filter && !property.name.toLowerCase().includes(filter) && !value.toLowerCase().includes(filter)) continue;
        const row = element('div', 'declaration');
        row.append(element('span', 'property', property.name + ':'), element('span', 'property-value', value.slice(0, 460) + (value.length > 460 ? '…' : '') + ';'));
        parent.append(row);
    }
}

function ruleBlock(parent, title, declarations, filter, origin) {
    const item = element('div', 'rule');
    const heading = element('div');
    heading.append(element('span', 'selector', title), ' {');
    if (origin) heading.append(element('span', 'origin', origin));
    item.append(heading);
    displayDeclarations(item, declarations, filter);
    if (item.childElementCount > 1) {
        item.append('}');
        parent.append(item);
    }
}

function renderRules(details, data, filter) {
        ruleBlock(details, 'element.style', data.inlineStyle?.cssProperties, filter, 'inline');
        ruleBlock(details, 'Presentational attributes', data.attributesStyle?.cssProperties, filter, '');
        for (const match of [...(data.matchedCSSRules || [])].reverse()) {
            const rule = match.rule;
            const selectors = rule.selectorList?.selectors || [];
            const matching = match.matchingSelectors?.map(index => selectors[index]?.text).filter(Boolean);
            ruleBlock(details, matching?.length ? matching.join(', ') : rule.selectorList?.text || 'Rule',
                rule.style?.cssProperties, filter, rule.origin === 'user-agent' ? 'browser' : '');
        }
        for (const inherited of data.inherited || []) {
            for (const match of [...(inherited.matchedCSSRules || [])].reverse()) {
                const inheritedProps = match.rule.style?.cssProperties?.filter(property =>
                    /^(color|font|line-height|visibility|text-|white-space|letter-spacing|word-spacing|direction|cursor|--)/.test(property.name)
                );
                ruleBlock(details, match.rule.selectorList?.text || 'Rule', inheritedProps, filter, 'inherited');
            }
        }
}

function renderDetails() {
    if (!styleData) return;
    const filter = byId('filter').value.trim().toLowerCase();
    rulesPane.replaceChildren();
    if (styleData.rules) renderRules(rulesPane, styleData.rules, filter);
    if (!rulesPane.childElementCount) notice(rulesPane, filter ? 'No matching declarations.' : 'No matching styles.');
    details.replaceChildren();
    if (styleMode === 'changes') {
        showChanges(details);
    } else if (styleMode === 'computed') {
        const block = element('div', 'rule');
        displayDeclarations(block, styleData.computedStyle?.toSorted((a, b) => a.name.localeCompare(b.name)), filter);
        if (block.childElementCount) details.append(block);
    } else {
        const model = styleData.model;
        const css = Object.fromEntries((styleData.computedStyle || []).map(p => [p.name, p.value]));
        for (const [title, kind, properties] of [
            ['Flexbox','flex',['flex-direction','flex-wrap','column-gap','row-gap','align-items','justify-content']],
            ['Grid','grid',['grid-template-columns','grid-template-rows','column-gap','row-gap']]
        ]) {
            const section = element('details', 'layout-info');
            const active = css.display?.includes(kind);
            section.open = !!active;
            section.append(element('summary','',title + (active ? ' · ' + css.display : '')));
            if (active) displayDeclarations(section, properties.map(name=>({name,value:css[name]})), '');
            else section.append(element('p','notice','Select a ' + kind + ' container to see its layout.'));
            details.append(section);
        }
        if (model) {
            const format = number => Math.round(number * 10) / 10 + ' px';
            const area = quad => {
                const xs = [quad[0], quad[2], quad[4], quad[6]];
                const ys = [quad[1], quad[3], quad[5], quad[7]];
                return format(Math.max(...xs) - Math.min(...xs)) + ' × ' + format(Math.max(...ys) - Math.min(...ys));
            };
            const margin = element('div', 'layout-card', 'Margin box · ' + area(model.margin));
            const border = element('div', 'border', 'Border box · ' + area(model.border));
            const padding = element('div', 'padding', 'Padding box · ' + area(model.padding));
            padding.append(element('div', 'content', 'Content · ' + area(model.content)));
            border.append(padding);
            margin.append(border);
            const box = element('details', 'layout-info');
            box.open = true;
            box.append(element('summary','','Box Model'),margin);
            details.append(box);
        } else details.append(element('p','notice','No visible layout box.'));
    }
    if (!details.childElementCount) notice(details, filter ? 'No matching declarations.' : 'No information for this element.');
}

async function loadDetails() {
    const version = ++selectionVersion;
    styleData = null;
    rulesPane.replaceChildren();
    if (selected?.node.nodeType !== 1) {
        notice(details, 'Select an HTML element to inspect its styles.');
        return;
    }
    const backend = selected.node.backendNodeId;
    notice(details, 'Reading element…');
    try {
        await enableCSS();
        const { nodeIds: [node] } = await request('frontend', { node: backend });
        if (version !== selectionVersion) return;
        if (!node) throw Error('This element is no longer in the document. Refresh the inspector.');
        const [rules, computed, box] = await Promise.all([
            request('styles',{node}).catch(()=>null),
            request('computed',{node}).catch(()=>({})),
            request('box_model',{node:backend}).catch(()=>({}))
        ]);
        if (version !== selectionVersion) return;
        styleData = {rules, computedStyle:computed.computedStyle, model:box.model};
        renderDetails();
    } catch (error) {
        if (version === selectionVersion) notice(details, error.message);
    }
}

function enableCSS() {
    cssReady ??= request('css_enable').catch(error => { cssReady = null; throw error; });
    return cssReady;
}

byId('filter').oninput = renderDetails;
const styleTabs = [...document.querySelectorAll('[data-style]')];
function selectStyle(button) {
    styleMode = button.dataset.style;
    for (const item of styleTabs) {
        item.setAttribute('aria-selected', String(item === button));
        item.tabIndex = item === button ? 0 : -1;
    }
    details.setAttribute('aria-labelledby', button.id);
    renderDetails();
}
for (const button of styleTabs) {
    button.onclick = () => selectStyle(button);
    button.onkeydown = event => {
        if (!['ArrowLeft', 'ArrowRight'].includes(event.key)) return;
        event.preventDefault();
        const direction = event.key === 'ArrowRight' ? 1 : -1;
        const next = styleTabs[(styleTabs.indexOf(button) + direction + styleTabs.length) % styleTabs.length];
        selectStyle(next);
        next.focus();
    };
}

function writeConsole(text, level='log') {
    const output = byId('output');
    const row = element('div', '', text);
    row.dataset.level = level;
    output.append(row);
    filterLog(row);
    while (output.childElementCount > 160) output.firstElementChild.remove();
    output.scrollTop = output.scrollHeight;
}

const mainTabs = [...document.querySelectorAll('.main-tabs button')];
function selectMode(next) {
    const previous = mode;
    mode = next;
    for (const button of mainTabs) {
        const active = button.id === mode;
        button.setAttribute('aria-selected', String(active));
        button.tabIndex = active ? 0 : -1;
        byId(button.getAttribute('aria-controls')).hidden = !active;
    }
    byId('refresh').hidden = mode !== 'elements';
    if (mode === 'console') byId('expression').focus();
    if (mode === 'network') openNetwork();
    activateTools(previous, next);
}

for (const button of mainTabs) {
    button.onclick = () => selectMode(button.id);
    button.onkeydown = event => {
        if (!['ArrowLeft', 'ArrowRight'].includes(event.key)) return;
        event.preventDefault();
        const step = event.key === 'ArrowRight' ? 1 : -1;
        const next = mainTabs[(mainTabs.indexOf(button) + step + mainTabs.length) % mainTabs.length];
        selectMode(next.id);
        next.focus();
    };
}
byId('refresh').onclick = readInspectorDocument;
byId('close').onclick = () => send('close');
byId('clear-console').onclick = () => {
    byId('output').replaceChildren();
    request('clear_console').catch(()=>{});
};
byId('evaluate').onsubmit = event => {
    event.preventDefault();
    const input = byId('expression');
    if (!input.value.trim()) return;
    writeConsole('› ' + input.value);
    send('eval', input.value);
    input.select();
};

const splitter = byId('splitter');
let drag = null;
let resizeFrame = null;
function resizeTo(height) { send('resize', String(Math.round(height))); }
splitter.onpointerdown = event => {
    if (event.button !== 0) return;
    splitter.setPointerCapture(event.pointerId);
    drag = { start: event.screenY, height: innerHeight, current: innerHeight };
    document.body.classList.add('resizing');
};
splitter.onpointermove = event => {
    if (!drag) return;
    drag.current = drag.height + drag.start - event.screenY;
    if (resizeFrame === null) resizeFrame = requestAnimationFrame(() => {
        resizeFrame = null;
        if (drag) resizeTo(drag.current);
    });
};
splitter.onlostpointercapture = () => {
    if (drag) resizeTo(drag.current);
    drag = null;
    if (resizeFrame !== null) cancelAnimationFrame(resizeFrame);
    resizeFrame = null;
    document.body.classList.remove('resizing');
};
splitter.onkeydown = event => {
    if (!['ArrowUp', 'ArrowDown'].includes(event.key)) return;
    event.preventDefault();
    resizeTo(innerHeight + (event.key === 'ArrowUp' ? 24 : -24));
};
