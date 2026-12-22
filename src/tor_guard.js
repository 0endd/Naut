// Bro we need that security ykwim? (CDN)
(() => {
  if (window.__nautTorGuard) return
  try { Object.defineProperty(window, '__nautTorGuard', { value: true }) } catch { return }

  const define = (obj, prop, value) => {
    try { Object.defineProperty(obj, prop, { value, configurable: true, writable: true }) } catch {}
  }
  const getter = (obj, prop, read) => {
    try { Object.defineProperty(obj, prop, { get: read, configurable: true }) } catch {}
  }
  const remove = (obj, prop) => {
    try { delete obj[prop] } catch {}
    if (prop in obj) define(obj, prop, undefined)
  }
  const hide = (name) => remove(window, name)
  const guard = (obj, key, fn) => {
    try { if (obj && typeof obj[key] === 'function') obj[key] = fn(obj[key]) } catch {}
  }


  const WHITE = 0xffffffff
  const blankCanvas = (width, height) => {
    const canvas = document.createElement('canvas')
    canvas.width = width
    canvas.height = height
    try {
      const ctx = canvas.getContext('2d')
      if (ctx) { ctx.fillStyle = '#fff'; ctx.fillRect(0, 0, width, height) }
    } catch {}
    return canvas
  }
  guard(HTMLCanvasElement.prototype, 'toDataURL', (orig) => function (...args) {
    const w = Math.max(0, Math.min(16384, this.width | 0)), h = Math.max(0, Math.min(16384, this.height | 0))
    return orig.apply(blankCanvas(w, h), args)
  })
  guard(HTMLCanvasElement.prototype, 'toBlob', (orig) => function (callback, ...args) {
    const w = Math.max(0, Math.min(16384, this.width | 0)), h = Math.max(0, Math.min(16384, this.height | 0))
    return orig.call(blankCanvas(w, h), callback, ...args)
  })
  const patch2d = (proto) => {
    if (!proto) return
    guard(proto, 'getImageData', (orig) => function (sx, sy, sw, sh) {
      const w = Math.trunc(Number(sw)), h = Math.trunc(Number(sh))
      if (!(w > 0) || !(h > 0) || w * h > 67108864) return orig.apply(this, arguments)
      const out = new ImageData(w, h)
      new Uint32Array(out.data.buffer).fill(WHITE)
      return out
    })
    guard(proto, 'measureText', () => function (text) {
      const s = String(text ?? '')
      let width = 0
      for (const ch of s) width += 5 + ((ch.codePointAt(0) * 7) % 6)
      return {
        width,
        actualBoundingBoxLeft: 0,
        actualBoundingBoxRight: width,
        actualBoundingBoxAscent: 8,
        actualBoundingBoxDescent: 2,
        fontBoundingBoxAscent: 10,
        fontBoundingBoxDescent: 3,
        emHeightAscent: 8,
        emHeightDescent: 2,
        hangingBaseline: 8,
        alphabeticBaseline: 0,
        ideographicBaseline: -2,
      }
    })
  }
  patch2d(window.CanvasRenderingContext2D && CanvasRenderingContext2D.prototype)
  patch2d(window.OffscreenCanvasRenderingContext2D && OffscreenCanvasRenderingContext2D.prototype)
  guard(window.OffscreenCanvas && OffscreenCanvas.prototype, 'convertToBlob', (orig) => function (...args) {
    const blank = new OffscreenCanvas(Math.max(0, Math.min(16384, this.width | 0)), Math.max(0, Math.min(16384, this.height | 0)))
    try {
      const ctx = blank.getContext('2d')
      if (ctx) { ctx.fillStyle = '#fff'; ctx.fillRect(0, 0, blank.width, blank.height) }
    } catch {}
    return orig.apply(blank, args)
  })


  const GL_VENDOR = 37445, GL_RENDERER = 37446
  const glLimits = {
    3379: 4096, 34024: 4096, 34921: 16, 34930: 16, 35660: 16, 35661: 32,
    36347: 256, 36348: 30, 36349: 256, 36183: 4,
  }
  const fixedExtensions = [
    'ANGLE_instanced_arrays', 'EXT_blend_minmax', 'EXT_color_buffer_half_float',
    'EXT_float_blend', 'EXT_frag_depth', 'EXT_shader_texture_lod', 'EXT_sRGB',
    'EXT_texture_filter_anisotropic', 'KHR_parallel_shader_compile',
    'OES_element_index_uint', 'OES_fbo_render_mipmap', 'OES_standard_derivatives',
    'OES_texture_float', 'OES_texture_float_linear', 'OES_texture_half_float',
    'OES_texture_half_float_linear', 'OES_vertex_array_object',
    'WEBGL_color_buffer_float', 'WEBGL_compressed_texture_s3tc',
    'WEBGL_debug_shaders', 'WEBGL_depth_texture', 'WEBGL_draw_buffers',
    'WEBGL_lose_context', 'WEBGL_multi_draw',
  ]
  const fixedPrecision = (type) => ({ rangeMin: type === 5126 ? 127 : 15, rangeMax: type === 5126 ? 127 : 15, precision: type === 5126 ? 23 : 10 })
  for (const name of ['WebGLRenderingContext', 'WebGL2RenderingContext']) {
    const Ctor = window[name]
    if (!Ctor) continue
    const proto = Ctor.prototype
    guard(proto, 'getParameter', (orig) => function (param) {
      if (param === GL_VENDOR || param === GL_RENDERER) return 'Mozilla'
      if (param === 3386) return new Int32Array([4096, 4096])
      if (Object.prototype.hasOwnProperty.call(glLimits, param)) return glLimits[param]
      return orig.apply(this, arguments)
    })
    guard(proto, 'getExtension', (orig) => function (name) {
      if (String(name).toLowerCase() === 'webgl_debug_renderer_info') return null
      return orig.apply(this, arguments)
    })
    guard(proto, 'getSupportedExtensions', () => function () { return fixedExtensions.slice() })
    guard(proto, 'getShaderPrecisionFormat', () => function (shaderType, precisionType) { return fixedPrecision(precisionType) })
    guard(proto, 'readPixels', (orig) => function (x, y, width, height, format, type, pixels) {
      if (pixels && pixels.buffer) {
        try { new Uint8Array(pixels.buffer, pixels.byteOffset || 0, pixels.byteLength || pixels.length).fill(0) } catch {}
      }
      return undefined
    })
  }
  if (window.WebGL2RenderingContext && window.WebGLRenderingContext) {
    try { hide('WebGLDebugRendererInfo') } catch {}
  }


  const genericFamilies = /^(serif|sans-serif|monospace|cursive|fantasy|system-ui|ui-serif|ui-sans-serif|ui-monospace|ui-rounded|emoji|math|fangsong|-apple-system|blinkmacsystemfont)$/i
  const fontFamily = (shorthand) => {
    const m = String(shorthand).match(/(?:\d+(?:\.\d+)?(?:px|pt|em|rem|%|ex|ch|vw|vh|vmin|vmax)|(?:xx?-)?(?:small|large)|medium|smaller|larger)(?:\s*\/\s*[^\s]+)?\s+(.+)$/i)
    return m ? m[1].split(',')[0].trim().replace(/^['"]|['"]$/g, '') : ''
  }
  if (window.FontFaceSet) {
    guard(FontFaceSet.prototype, 'check', (orig) => function (font, text) {
      const family = fontFamily(font)
      if (family && !genericFamilies.test(family)) {
        let known = false
        try {
          for (const face of this) {
            if (String(face.family).replace(/^['"]|['"]$/g, '').toLowerCase() === family.toLowerCase()) { known = true; break }
          }
        } catch {}
        if (!known) return false
      }
      return orig.apply(this, arguments)
    })
  }
  //Screen, window geometry and hardware
  const round = (value, step) => Math.max(step, Math.round(value / step) * step)
  if (window.Screen) {
    const realWidth = Math.round(screen.width), realHeight = Math.round(screen.height)
    const sw = round(realWidth, 200), sh = round(realHeight, 100)
    const values = { width: sw, height: sh, availWidth: sw, availHeight: sh, colorDepth: 24, pixelDepth: 24, availLeft: 0, availTop: 0 }
    for (const [prop, value] of Object.entries(values)) getter(Screen.prototype, prop, () => value)
  }
  const realInnerWidth = window.innerWidth, realInnerHeight = window.innerHeight
  const fakeWidth = round(realInnerWidth, 200), fakeHeight = round(realInnerHeight, 100)
  getter(window, 'innerWidth', () => fakeWidth)
  getter(window, 'innerHeight', () => fakeHeight)
  getter(window, 'outerWidth', () => fakeWidth)
  getter(window, 'outerHeight', () => fakeHeight)
  getter(window, 'devicePixelRatio', () => 1)
  getter(window, 'screenX', () => 0)
  getter(window, 'screenY', () => 0)
  getter(window, 'screenLeft', () => 0)
  getter(window, 'screenTop', () => 0)
  if (window.VisualViewport) {
    getter(VisualViewport.prototype, 'width', () => fakeWidth)
    getter(VisualViewport.prototype, 'height', () => fakeHeight)
    getter(VisualViewport.prototype, 'scale', () => 1)
  }


  const nav = Navigator.prototype
  // Uniform user agent
  const UA = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/128.0.0.0 Safari/537.36'
  getter(nav, 'userAgent', () => UA)
  getter(nav, 'appVersion', () => UA.slice(8))
  getter(nav, 'appName', () => 'Netscape')
  getter(nav, 'appCodeName', () => 'Mozilla')
  getter(nav, 'product', () => 'Gecko')
  getter(nav, 'vendor', () => 'Google Inc.')
  getter(nav, 'vendorSub', () => '')
  getter(nav, 'productSub', () => '20030107')
  const brands = Object.freeze([
    { brand: 'Chromium', version: '128' },
    { brand: 'Not A(Brand', version: '24' },
    { brand: 'Google Chrome', version: '128' },
  ].map((b) => Object.freeze(b)))
  const uaData = Object.freeze({
    brands,
    mobile: false,
    platform: 'Windows',
    getHighEntropyValues: () => Promise.resolve({
      brands, mobile: false, platform: 'Windows', platformVersion: '10.0.0', architecture: 'x86',
      bitness: '64', model: '', uaFullVersion: '128.0.0.0', wow64: false,
      fullVersionList: brands.map((b) => ({ brand: b.brand, version: b.version + '.0.0.0' })),
    }),
    toJSON() { return { brands, mobile: false, platform: 'Windows' } },
  })
  getter(nav, 'userAgentData', () => uaData)
  getter(nav, 'hardwareConcurrency', () => 2)
  getter(nav, 'deviceMemory', () => 8)
  getter(nav, 'maxTouchPoints', () => 0)
  getter(nav, 'platform', () => 'Win32')
  getter(nav, 'language', () => 'en-US')
  const languages = Object.freeze(['en-US', 'en'])
  getter(nav, 'languages', () => languages)
  getter(nav, 'webdriver', () => false)
  getter(nav, 'doNotTrack', () => '1')
  getter(nav, 'globalPrivacyControl', () => true)
  const emptyList = Object.freeze({
    length: 0, item: () => null, namedItem: () => null, refresh: () => {},
    [Symbol.iterator]: function* () {},
  })
  getter(nav, 'plugins', () => emptyList)
  getter(nav, 'mimeTypes', () => emptyList)
  for (const prop of ['connection', 'mozConnection', 'webkitConnection', 'keyboard', 'usb', 'bluetooth', 'serial', 'hid', 'nfc', 'gpu']) {
    getter(nav, prop, () => undefined)
  }
  remove(nav, 'getBattery')
  define(nav, 'getGamepads', function getGamepads() { return [] })
  define(nav, 'webkitGetGamepads', function webkitGetGamepads() { return [] })
  if (window.MediaDevices) {
    define(MediaDevices.prototype, 'enumerateDevices', function enumerateDevices() { return Promise.resolve([]) })
    remove(MediaDevices.prototype, 'getDisplayMedia')
  }
  if (window.SpeechSynthesis) {
    define(SpeechSynthesis.prototype, 'getVoices', function getVoices() { return [] })
  }


  for (const name of [
    'Accelerometer', 'Gyroscope', 'Magnetometer', 'LinearAccelerationSensor', 'GravitySensor',
    'AbsoluteOrientationSensor', 'RelativeOrientationSensor', 'AmbientLightSensor', 'ProximitySensor',
    'Sensor', 'SensorErrorEvent', 'IdleDetector', 'BatteryManager',
  ]) hide(name)
  for (const name of ['DeviceMotionEvent', 'DeviceOrientationEvent']) {
    const Ctor = window[name]
    if (Ctor) define(Ctor, 'requestPermission', function requestPermission() { return Promise.resolve('denied') })
  }
  const silentEvents = new Set(['devicemotion', 'deviceorientation', 'deviceorientationabsolute'])
  guard(EventTarget.prototype, 'addEventListener', (orig) => function (type, ...rest) {
    if (silentEvents.has(String(type).toLowerCase())) return undefined
    return orig.call(this, type, ...rest)
  })


  for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection', 'RTCDataChannel', 'RTCIceTransport', 'RTCDtlsTransport', 'RTCSctpTransport']) {
    hide(name)
  }


  Date.prototype.getTimezoneOffset = function getTimezoneOffset() { return 0 }
  const days = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']
  const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
  const pad = (n, len = 2) => String(n).padStart(len, '0')
  Date.prototype.toString = function toString() {
    if (Number.isNaN(this.getTime())) return 'Invalid Date'
    return `${days[this.getUTCDay()]} ${months[this.getUTCMonth()]} ${pad(this.getUTCDate())} ${this.getUTCFullYear()} ${pad(this.getUTCHours())}:${pad(this.getUTCMinutes())}:${pad(this.getUTCSeconds())} GMT+0000 (Coordinated Universal Time)`
  }
  Date.prototype.toTimeString = function toTimeString() {
    if (Number.isNaN(this.getTime())) return 'Invalid Date'
    return `${pad(this.getUTCHours())}:${pad(this.getUTCMinutes())}:${pad(this.getUTCSeconds())} GMT+0000 (Coordinated Universal Time)`
  }
  Date.prototype.toDateString = function toDateString() {
    if (Number.isNaN(this.getTime())) return 'Invalid Date'
    return `${days[this.getUTCDay()]} ${months[this.getUTCMonth()]} ${pad(this.getUTCDate())} ${this.getUTCFullYear()}`
  }
  const IntlOrig = {}
  for (const name of ['DateTimeFormat', 'NumberFormat', 'Collator', 'PluralRules', 'RelativeTimeFormat', 'ListFormat', 'DisplayNames', 'Segmenter']) {
    const Orig = Intl[name]
    if (typeof Orig !== 'function') continue
    IntlOrig[name] = Orig
    const utc = name === 'DateTimeFormat'
    function GuardedIntl(locales, options) {
      const base = locales === undefined ? 'en-US' : locales
      return new Orig(base, utc ? Object.assign({}, options || {}, { timeZone: 'UTC' }) : options)
    }
    GuardedIntl.prototype = Orig.prototype
    for (const key of Object.getOwnPropertyNames(Orig)) {
      if (typeof Orig[key] === 'function' && !Object.prototype.hasOwnProperty.call(GuardedIntl, key)) {
        try { GuardedIntl[key] = Orig[key].bind(Orig) } catch {}
      }
    }
    try { define(Intl, name, GuardedIntl) } catch {}
  }
  const formatUTC = (date, locales, options, defaults) => {
    const DTF = Intl.DateTimeFormat
    const opts = Object.assign({}, defaults, options || {}, { timeZone: 'UTC' })
    return new DTF(locales, opts).format(date)
  }
  Date.prototype.toLocaleString = function toLocaleString(locales, options) {
    if (Number.isNaN(this.getTime())) return 'Invalid Date'
    return formatUTC(this, locales, options, {})
  }
  Date.prototype.toLocaleDateString = function toLocaleDateString(locales, options) {
    if (Number.isNaN(this.getTime())) return 'Invalid Date'
    return formatUTC(this, locales, options, { year: 'numeric', month: 'numeric', day: 'numeric' })
  }
  Date.prototype.toLocaleTimeString = function toLocaleTimeString(locales, options) {
    if (Number.isNaN(this.getTime())) return 'Invalid Date'
    return formatUTC(this, locales, options, { hour: 'numeric', minute: 'numeric', second: 'numeric' })
  }
  guard(Number.prototype, 'toLocaleString', (orig) => function (locales, options) {
    return orig.call(this, locales === undefined ? 'en-US' : locales, options)
  })
  guard(String.prototype, 'localeCompare', (orig) => function (that, locales, options) {
    return orig.call(this, that, locales === undefined ? 'en-US' : locales, options)
  })
})();
