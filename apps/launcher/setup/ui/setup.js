'use strict'
;(() => {
  const webview = window.chrome && window.chrome.webview
  const send = (type, extra = {}) => {
    if (webview) webview.postMessage(JSON.stringify({ type, ...extra }))
  }

  const PREVIEW = {
    mode: 'install',
    updating: false,
    desktop: true,
    version: '0.0.0',
    path: '%LOCALAPPDATA%\\ExoLauncher\\app',
    reduceMotion: null,
  }

  const ICONS = {
    minus: [['path', { d: 'M5 12h14' }]],
    close: [['path', { d: 'M18 6L6 18M6 6l12 12' }]],
    chevronDown: [['path', { d: 'm6 9l6 6l6-6' }]],
    check: [['path', { d: 'M20 6L9 17l-5-5' }]],
    alert: [
      ['circle', { cx: '12', cy: '12', r: '10' }],
      ['path', { d: 'M12 8v4m0 4h.01' }],
    ],
  }

  function iconSvg(name, size, className = '') {
    const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg')
    svg.setAttribute('width', String(size))
    svg.setAttribute('height', String(size))
    svg.setAttribute('viewBox', '0 0 24 24')
    svg.setAttribute('fill', 'none')
    svg.setAttribute('stroke', 'currentColor')
    svg.setAttribute('stroke-width', size <= 16 ? '1.8' : '1.75')
    svg.setAttribute('stroke-linecap', 'round')
    svg.setAttribute('stroke-linejoin', 'round')
    svg.setAttribute('aria-hidden', 'true')
    if (className) svg.setAttribute('class', className)
    for (const [tag, attrs] of ICONS[name]) {
      const shape = document.createElementNS('http://www.w3.org/2000/svg', tag)
      for (const [k, v] of Object.entries(attrs)) shape.setAttribute(k, v)
      svg.appendChild(shape)
    }
    return svg
  }

  const motion = window.matchMedia('(prefers-reduced-motion: reduce)')
  let chosenMotion = null
  const applyMotion = () => {
    document.documentElement.dataset.exoMotion = (chosenMotion ?? motion.matches) ? 'reduce' : 'full'
  }
  applyMotion()
  motion.addEventListener('change', applyMotion)

  function wholePercent(value) {
    if (typeof value !== 'number' || !Number.isFinite(value)) return null
    const share = Math.min(1, Math.max(0, value))
    return Math.min(share < 1 ? 99 : 100, Math.floor(share * 100 + 1e-9))
  }

  let state = webview ? null : PREVIEW
  let screen = 'start'
  let desktop = true
  let optionsOpen = false
  let progress = { value: null, status: '', step: undefined }
  let problem = ''
  let shownSent = false

  const root = document.getElementById('root')

  function el(tag, props = {}, children = []) {
    const node = document.createElement(tag)
    for (const [key, val] of Object.entries(props)) {
      if (val === undefined || val === null || val === false) continue
      if (key === 'className') node.className = val
      else if (key === 'textContent') node.textContent = val
      else if (key.startsWith('on') && typeof val === 'function') node.addEventListener(key.slice(2).toLowerCase(), val)
      else if (key === 'dataset') Object.assign(node.dataset, val)
      else if (val === true) node.setAttribute(key, '')
      else node.setAttribute(key, String(val))
    }
    for (const child of children) {
      if (child === null || child === undefined || child === false) continue
      node.append(typeof child === 'string' ? document.createTextNode(child) : child)
    }
    return node
  }

  function mark() {
    return el('img', { className: 'exo-setup-mark', src: 'logo.svg', alt: '', draggable: 'false' })
  }

  function startWork(wantDesktop) {
    screen = 'working'
    render()
    if (state.mode === 'uninstall') send('uninstall')
    else send('install', { desktop: wantDesktop })
  }

  function renderChrome(busy) {
    const minBtn = el('button', {
      type: 'button',
      className: 'exo-winbtn',
      'aria-label': 'Minimize',
      onClick: () => send('minimize'),
    }, [iconSvg('minus', 14)])
    const closeBtn = el('button', {
      type: 'button',
      className: 'exo-winbtn is-close',
      'aria-label': 'Close',
      disabled: busy,
      onClick: () => send('close'),
    }, [iconSvg('close', 14)])
    return el('header', {
      className: 'exo-setup-bar',
      onPointerDown: (event) => {
        if (!event.target.closest('button')) send('drag')
      },
    }, [el('span', { className: 'exo-setup-bar-actions' }, [minBtn, closeBtn])])
  }

  function renderStart() {
    if (state.mode === 'uninstall') {
      return el('section', { className: 'exo-setup-screen' }, [
        mark(),
        el('h1', { textContent: 'Uninstall Exo Launcher?' }),
        el('p', { textContent: 'Your games, settings and accounts stay on this PC.' }),
        el('div', { className: 'exo-dialog-actions exo-setup-ask' }, [
          el('button', { type: 'button', className: 'exo-set-btn', 'data-autofocus': true, textContent: 'Cancel', onClick: () => send('close') }),
          el('button', { type: 'button', className: 'exo-set-btn is-danger', textContent: 'Uninstall', onClick: () => startWork(false) }),
        ]),
      ])
    }
    const switchBtn = el('button', {
      type: 'button',
      role: 'switch',
      className: 'exo-switch',
      'aria-checked': String(desktop),
      'aria-labelledby': 'exo-setup-desktop',
      disabled: !optionsOpen,
      onClick: () => {
        desktop = !desktop
        render(false)
      },
    }, [el('span', { className: 'exo-switch-thumb' })])
    return el('section', { className: 'exo-setup-screen' }, [
      mark(),
      el('h1', { textContent: 'Exo Launcher' }),
      el('p', { textContent: state.updating ? `Update to ${state.version}` : `Version ${state.version}` }),
      el('div', { className: 'exo-setup-actions' }, [
        el('button', {
          type: 'button',
          className: 'exo-set-btn is-primary exo-setup-cta',
          'data-autofocus': true,
          textContent: state.updating ? 'Update' : 'Install',
          onClick: () => startWork(desktop),
        }),
        el('button', {
          type: 'button',
          className: 'exo-set-btn is-ghost exo-setup-more',
          'aria-expanded': String(optionsOpen),
          onClick: () => {
            optionsOpen = !optionsOpen
            render(false)
          },
        }, ['Options', iconSvg('chevronDown', 14, 'exo-setup-chevron')]),
      ]),
      el('div', {
        className: 'exo-setup-options',
        dataset: { open: String(optionsOpen) },
        'aria-hidden': String(!optionsOpen),
      }, [
        el('div', { className: 'exo-setup-options-inner' }, [
          el('div', { className: 'exo-setup-row' }, [
            el('span', { id: 'exo-setup-desktop', textContent: 'Desktop shortcut' }),
            switchBtn,
          ]),
          el('div', { className: 'exo-setup-path', textContent: state.path }),
        ]),
      ]),
    ])
  }

  function renderWorking() {
    const title = progress.step === 'parts'
      ? "Getting Exo's parts ready"
      : state.mode === 'uninstall'
        ? 'Uninstalling'
        : state.mode === 'update'
          ? 'Updating Exo'
          : `${state.updating ? 'Updating to' : 'Installing'} ${state.version}`
    const value = state.mode === 'uninstall' ? null : progress.value
    const pct = wholePercent(value)
    const known = pct !== null
    const bar = el('span', {
      role: 'progressbar',
      'aria-label': title,
      'aria-valuemin': known ? '0' : undefined,
      'aria-valuemax': known ? '100' : undefined,
      'aria-valuenow': known ? String(pct) : undefined,
      className: `exo-progress${known ? '' : ' is-unknown'}`,
    }, [
      el('span', { className: 'exo-progress-track' }, [
        el('span', { className: 'exo-progress-fill' }),
      ]),
    ])
    bar.style.setProperty('--exo-progress', String(known ? Math.min(1, Math.max(0, value)) : 0))
    const statusChildren = [progress.status || 'Starting']
    if (known) {
      statusChildren.push(el('span', { 'aria-hidden': 'true' }, [
        ' \u00b7 ',
        el('span', { className: 'exo-percent' }, [el('span', { textContent: `${pct}%` })]),
      ]))
    }
    return el('section', { className: 'exo-setup-screen', 'aria-busy': 'true' }, [
      mark(),
      el('h1', { textContent: title }),
      bar,
      el('p', { className: 'exo-setup-status', 'aria-live': 'polite' }, statusChildren),
    ])
  }

  function renderDone() {
    if (state.mode === 'update') {
      return el('section', { className: 'exo-setup-screen' }, [
        el('span', { className: 'exo-setup-badge is-good' }, [iconSvg('check', 28)]),
        el('h1', { textContent: 'Exo is updated' }),
      ])
    }
    const removed = state.mode === 'uninstall'
    const actions = removed
      ? [el('button', { type: 'button', className: 'exo-set-btn is-primary exo-setup-cta', 'data-autofocus': true, textContent: 'Close', onClick: () => send('close') })]
      : [
          el('button', { type: 'button', className: 'exo-set-btn is-primary exo-setup-cta', 'data-autofocus': true, textContent: 'Launch Exo', onClick: () => send('launch') }),
          el('button', { type: 'button', className: 'exo-set-btn is-ghost', textContent: 'Close', onClick: () => send('close') }),
        ]
    return el('section', { className: 'exo-setup-screen' }, [
      el('span', { className: 'exo-setup-badge is-good' }, [iconSvg('check', 28)]),
      el('h1', { textContent: removed ? 'Exo Launcher was removed' : state.updating ? `Updated to ${state.version}` : 'Installed' }),
      el('div', { className: 'exo-setup-actions' }, actions),
    ])
  }

  function renderFailed() {
    const verb = state.mode === 'uninstall' ? 'Not uninstalled' : (state.mode === 'update' || state.updating) ? 'Not updated' : 'Not installed'
    return el('section', { className: 'exo-setup-screen' }, [
      el('span', { className: 'exo-setup-badge is-bad' }, [iconSvg('alert', 28)]),
      el('h1', { textContent: verb }),
      el('p', { className: 'exo-setup-problem', textContent: problem }),
      el('div', { className: 'exo-setup-actions' }, [
        el('button', { type: 'button', className: 'exo-set-btn is-primary exo-setup-cta', 'data-autofocus': true, textContent: 'Close', onClick: () => send('close') }),
      ]),
    ])
  }

  function updateWorkingInPlace() {
    const bar = root.querySelector('.exo-progress')
    const status = root.querySelector('.exo-setup-status')
    const h1 = root.querySelector('.exo-setup-screen h1')
    if (!bar || !status || !h1) return false
    const title = progress.step === 'parts'
      ? "Getting Exo's parts ready"
      : state.mode === 'uninstall'
        ? 'Uninstalling'
        : state.mode === 'update'
          ? 'Updating Exo'
          : `${state.updating ? 'Updating to' : 'Installing'} ${state.version}`
    h1.textContent = title
    const value = state.mode === 'uninstall' ? null : progress.value
    const pct = wholePercent(value)
    const known = pct !== null
    bar.classList.toggle('is-unknown', !known)
    bar.setAttribute('aria-label', title)
    if (known) {
      bar.setAttribute('aria-valuemin', '0')
      bar.setAttribute('aria-valuemax', '100')
      bar.setAttribute('aria-valuenow', String(pct))
      bar.style.setProperty('--exo-progress', String(Math.min(1, Math.max(0, value))))
    } else {
      bar.removeAttribute('aria-valuemin')
      bar.removeAttribute('aria-valuemax')
      bar.removeAttribute('aria-valuenow')
      bar.style.setProperty('--exo-progress', '0')
    }
    status.replaceChildren(progress.status || 'Starting')
    if (known) {
      status.append(el('span', { 'aria-hidden': 'true' }, [
        ' \u00b7 ',
        el('span', { className: 'exo-percent' }, [el('span', { textContent: `${pct}%` })]),
      ]))
    }
    return true
  }

  function render(focusAuto = true) {
    if (!state) return
    const view = screen === 'start' ? renderStart()
      : screen === 'working' ? renderWorking()
      : screen === 'done' ? renderDone()
      : renderFailed()
    root.replaceChildren(el('main', { className: 'exo-setup' }, [renderChrome(screen === 'working'), view]))
    if (focusAuto) {
      const target = root.querySelector('[data-autofocus]')
      if (target) target.focus()
    }
    if (!shownSent) {
      shownSent = true
      requestAnimationFrame(() => requestAnimationFrame(() => send('shown')))
    }
  }

  if (webview) {
    webview.addEventListener('message', (event) => {
      const message = event.data
      if (!message || typeof message !== 'object') return
      if (message.type === 'state') {
        state = message
        desktop = Boolean(message.desktop)
        chosenMotion = message.reduceMotion
        applyMotion()
        if (message.mode === 'update' && screen === 'start') screen = 'working'
        render()
      } else if (message.type === 'progress') {
        progress = { value: message.value, status: message.status, step: message.step }
        if (screen === 'working' && updateWorkingInPlace()) return
        render()
      } else if (message.type === 'done') {
        progress = { ...progress, value: 1 }
        screen = 'done'
        render()
      } else if (message.type === 'failed') {
        problem = message.message || ''
        screen = 'failed'
        render()
      }
    })
    send('hello')
  } else {
    render()
  }
})()
