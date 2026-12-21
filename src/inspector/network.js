// The native listener sends bounded metadata only while recording.
const netRows = byId('net-rows');
const netRecord = byId('net-record');
const netFilter = byId('net-filter');
const netLog = [];
const netActive = new Map();
const netGroups = {
    All: [], HTML: ['Document'], CSS: ['Stylesheet'], JS: ['Script'],
    'Fetch/XHR': ['Fetch', 'XHR', 'Preflight', 'EventSource'],
    Images: ['Image'], Fonts: ['Font'], Media: ['Media'], WS: ['WebSocket']
};
let netType = 'All';
let netStarted = false;
let netRecording = false;
let netError = '';
let netSelection = null;
let netFrame = 0;
let netTruncated = false;

function openNetwork() {
    if (!netStarted) {
        netStarted = true;
        send('network', 'start');
    }
    drawNetwork();
}

function networkState(kind, text) {
    netError = kind === 'network-error' ? text : '';
    netRecording = text === 'start';
    netRecord.disabled = false;
    netRecord.textContent = netRecording ? 'Pause' : 'Resume';
    netRecord.classList.toggle('recording', netRecording);
    if (!netRecording) {
        for (const row of netActive.values()) {
            row.stopped = true;
            row.dirty = true;
        }
        netActive.clear();
    }
    scheduleNetwork();
}

netRecord.onclick = () => {
    netRecord.disabled = true;
    send('network', netRecording ? 'stop' : 'start');
};
byId('net-clear').onclick = () => {
    netActive.clear();
    netLog.length = 0;
    netRows.replaceChildren();
    netTruncated = false;
    selectRequest(null);
    drawNetwork();
};
byId('net-dismiss').onclick = () => selectRequest(null);
netFilter.oninput = scheduleNetwork;
for (const name of Object.keys(netGroups)) {
    const button = element('button', 'small-button', name);
    button.setAttribute('aria-pressed', String(name === netType));
    button.onclick = () => {
        netType = name;
        for (const item of byId('net-types').children) {
            item.setAttribute('aria-pressed', String(item === button));
        }
        drawNetwork();
    };
    byId('net-types').append(button);
}

function scheduleNetwork() {
    if (mode !== 'network' || netFrame) return;
    netFrame = requestAnimationFrame(() => {
        netFrame = 0;
        if (mode === 'network') drawNetwork();
    });
}

function addRequest(event) {
    const url = new URL(event.url);
    const row = {
        id: event.id, url: event.url, domain: url.host,
        file: (url.pathname.split('/').pop() || '/') + url.search,
        method: event.method, type: event.type || 'Other', cause: event.cause,
        start: event.time, dirty: true
    };
    netActive.set(row.id, row);
    netLog.push(row);
    if (netLog.length > 500) {
        netTruncated = true;
        const old = netLog.shift();
        if (netActive.get(old.id) === old) netActive.delete(old.id);
        if (netSelection === old) selectRequest(null);
        old.button?.remove();
    }
}

window.receiveNetwork = batch => {
    if (!netRecording) return;
    for (const e of batch) {
        const row = netActive.get(e.id);
        if (e.event === 'requestWillBeSent' || e.event === 'webSocketCreated') {
            // Redirects reuse the request ID. Keep the previous hop visible.
            if (row) {
                row.status = e.redirect || row.status;
                row.bytes = e.bytes;
                row.end = e.time;
                row.dirty = true;
            }
            addRequest(e);
            continue;
        }
        if (!row) continue;
        row.dirty = true;
        switch (e.event) {
            case 'requestServedFromCache': row.cached = true; break;
            case 'webSocketWillSendHandshakeRequest': row.start = e.time; break;
            case 'responseReceived':
            case 'webSocketHandshakeResponseReceived':
                row.status = e.status;
                row.reason = e.reason;
                row.type = e.type || row.type;
                row.mime = e.mime;
                row.protocol = e.protocol;
                row.cached ||= e.cached;
                row.worker = e.worker;
                row.response = e.time;
                if (row.type === 'WebSocket') row.end = e.time;
                break;
            case 'loadingFinished':
                row.bytes = e.bytes;
                row.end = e.time;
                netActive.delete(e.id);
                break;
            case 'webSocketClosed':
                row.closed = true;
                row.end ??= e.time;
                netActive.delete(e.id);
                break;
            case 'loadingFailed':
            case 'webSocketFrameError':
                row.error = e.blocked || e.error || 'Failed';
                row.end = e.time;
                netActive.delete(e.id);
                break;
        }
    }
    scheduleNetwork();
};

function formatSize(bytes) {
    if (bytes == null) return '—';
    if (bytes < 1024) return bytes + ' B';
    if (bytes < 1048576) return (bytes / 1024).toFixed(1) + ' KB';
    if (bytes < 1073741824) return (bytes / 1048576).toFixed(2) + ' MB';
    if (bytes < 1099511627776) return (bytes / 1073741824).toFixed(2) + ' GB';
    return (bytes / 1099511627776).toFixed(2) + ' TB';
}
function elapsed(start, end) {
    if (start == null || end == null) return '—';
    const ms = Math.max(0, (end - start) * 1000);
    return ms >= 1000 ? (ms / 1000).toFixed(2) + ' s' : Math.round(ms) + ' ms';
}
function requestStatus(row) {
    return row.error ? 'Failed' : row.status || (row.stopped ? 'Paused' : row.closed ? 'Closed' : row.end ? 'Done' : '…');
}
function selectRequest(row) {
    netSelection?.button?.setAttribute('aria-pressed', 'false');
    netSelection = row;
    row?.button?.setAttribute('aria-pressed', 'true');
    byId('net-detail').hidden = !row;
    byId('net-info').replaceChildren();
    if (row) showRequest(row);
}
function showRequest(row) {
    const info = byId('net-info');
    const summary = element('dl');
    const fields = [
        ['URL', row.url], ['Method', row.method],
        ['Status', row.error || [requestStatus(row), row.reason].filter(Boolean).join(' ')],
        ['Type', row.type], ['Content type', row.mime], ['Protocol', row.protocol],
        ['Initiator', row.cause], ['Source', row.worker ? 'Service worker' : row.cached ? 'Cache' : 'Network'],
        ['Transferred', formatSize(row.bytes)], ['To response', elapsed(row.start, row.response)],
        [row.type === 'WebSocket' ? 'Handshake' : 'Total time', elapsed(row.start, row.end)]
    ];
    for (const [name, value] of fields) {
        if (value && value !== '—') summary.append(element('dt', '', name), element('dd', '', value));
    }
    info.replaceChildren(summary);
}

function updateRequest(row) {
    if (!row.button) {
        const button = row.button = element('button', 'net-grid net-row');
        button.setAttribute('aria-pressed', 'false');
        button.title = row.url;
        button.onclick = () => selectRequest(row === netSelection ? null : row);
        for (let i = 0; i < 8; i++) button.append(element('span'));
        button.lastChild.append(element('i'));
        netRows.append(button);
    }
    const size = row.cached ? 'Cached' : formatSize(row.bytes);
    const status = requestStatus(row);
    const cells = [status, row.method, row.domain, row.file, row.type, size, elapsed(row.start, row.end)];
    const button = row.button;
    button.dataset.result = row.error || row.status >= 400 ? 'error' : row.status >= 300 ? 'redirect' : row.status ? 'ok' : '';
    button.firstChild.title = row.error || row.reason || '';
    cells.forEach((text, i) => {
        if (button.children[i].textContent !== String(text)) button.children[i].textContent = text;
    });
    row.search = [row.url, ...cells, row.error, row.mime].join(' ').toLowerCase();
    if (row === netSelection) showRequest(row);
    row.dirty = false;
}

function drawNetwork() {
    const query = netFilter.value.trim().toLowerCase();
    const types = netGroups[netType];
    let count = 0, size = 0, start = Infinity, end = 0;
    for (const row of netLog) {
        if (row.dirty) updateRequest(row);
        const visible = (!query || row.search.includes(query)) && (!types.length || types.includes(row.type));
        if (row.button.hidden === visible) row.button.hidden = !visible;
        if (!visible) {
            if (row === netSelection) selectRequest(null);
            continue;
        }
        count++;
        size += row.bytes || 0;
        if (row.start != null) {
            start = Math.min(start, row.start);
            end = Math.max(end, row.end || row.response || row.start);
        }
    }
    const span = Math.max(0.001, end - start);
    for (const row of netLog) {
        if (row.button.hidden || row.start == null) continue;
        const bar = row.button.lastChild.firstChild;
        const offset = Math.min(99, (row.start - start) / span * 100).toFixed(2) + '%';
        const width = ((row.end || row.response || row.start) - row.start) / span * 100;
        if (bar.style.left !== offset) bar.style.left = offset;
        bar.style.width = Math.max(0, width).toFixed(2) + '%';
    }
    const empty = byId('net-empty');
    empty.hidden = count > 0;
    empty.textContent = netError || (netLog.length ? 'No matching requests.' : netRecording
        ? 'Reload the page or interact with it to see requests.' : netRecord.disabled ? 'Starting…' : 'Recording paused.');
    const summary = (count === netLog.length ? '' : count + ' of ') + netLog.length +
        (netLog.length === 1 ? ' request' : ' requests') + (netTruncated ? ' (latest 500)' : '');
    byId('net-total').textContent = summary + '  ·  ' + formatSize(size) + ' transferred' +
        (count && Number.isFinite(start) ? '  ·  ' + elapsed(start, end) : '');
}
