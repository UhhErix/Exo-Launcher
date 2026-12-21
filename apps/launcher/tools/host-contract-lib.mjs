function balanced(text, open) {
  const pairs = { '{': '}', '(': ')', '[': ']' }
  const stack = []
  for (let i = open; i < text.length; i++) {
    const ch = text[i]
    if (ch === '/' && text[i + 1] === '/') {
      i = text.indexOf('\n', i)
      if (i < 0) return null
      continue
    }
    if (ch === '/' && text[i + 1] === '*') {
      i = text.indexOf('*/', i) + 1
      if (i <= 0) return null
      continue
    }
    if (ch === '"' || ch === "'") {
      for (i++; i < text.length && text[i] !== ch; i++) if (text[i] === '\\') i++
      continue
    }
    if (pairs[ch]) stack.push(pairs[ch])
    else if (ch === stack[stack.length - 1]) {
      stack.pop()
      if (!stack.length) return text.slice(open + 1, i)
    }
  }
  return null
}

function splitTop(body) {
  const out = []
  let depth = 0
  let current = ''
  for (let i = 0; i < body.length; i++) {
    const ch = body[i]
    if (ch === '/' && body[i + 1] === '/') {
      const end = body.indexOf('\n', i)
      i = end < 0 ? body.length : end
      continue
    }
    if (ch === '/' && body[i + 1] === '*') {
      const end = body.indexOf('*/', i)
      i = end < 0 ? body.length : end + 1
      continue
    }
    if (ch === '"' || ch === "'") {
      const start = i
      for (i++; i < body.length && body[i] !== ch; i++) if (body[i] === '\\') i++
      current += body.slice(start, i + 1)
      continue
    }
    if ('({['.includes(ch)) depth++
    else if (')}]'.includes(ch)) depth--
    if (ch === ',' && depth === 0) {
      out.push(current)
      current = ''
    } else {
      current += ch
    }
  }
  out.push(current)
  return out.map(s => s.replace(/\/\/[^\n]*/g, '').trim()).filter(Boolean)
}

const camel = name => name[0].toLowerCase() + name.slice(1)

export function anonFields(body) {
  return splitTop(body).map(member => {
    const named = /^@?([A-Za-z_]\w*)\s*=(?!=)/.exec(member)
    if (named) return camel(named[1])
    const last = /([A-Za-z_]\w*)\s*$/.exec(member)
    return last ? camel(last[1]) : null
  })
}

export function dispatchArms(cs) {
  const start = cs.search(/object\?\s+result\s*=\s*method\s+switch\s*\{/)
  if (start < 0) throw Error('Review the contract check: WebHostBridge.cs has no `object? result = method switch { ... }` dispatcher.')
  const body = balanced(cs, cs.indexOf('{', start))
  if (body === null) throw Error('Review the contract check: the dispatcher switch does not close.')
  const arms = new Map()
  for (const arm of splitTop(body)) {
    const m = /^((?:"[^"]+"\s*(?:or\s*)?)+)\s*=>\s*([\s\S]+)$/.exec(arm)
    if (!m) continue
    for (const [, label] of m[1].matchAll(/"([^"]+)"/g)) arms.set(label, m[2].trim())
  }
  return arms
}

export function realHandler(expression) {
  return !!expression && !/^(throw\b|null\b|default\b|new\s*\{\s*\})/.test(expression)
}

export function isStub(expression) {
  const e = (expression ?? '').replace(/\s+/g, ' ').replace(/\.ConfigureAwait\([^)]*\)$/, '').replace(/^await /, '').trim()
  return /^(\(object\)\s*)?(true|false)$/.test(e)
    || /^(Value)?Task\.CompletedTask$/.test(e)
    || /^(Value)?Task\.FromResult\(\s*(true|false|null|"[^"]*")?\s*\)$/.test(e)
    || /^new \{ ok = (true|false) \}$/.test(e)
    || /^new \{ ok = (true|false), (message|error) = "[^"]*" \}$/.test(e)
}

export function eventEmitters(cs, event) {
  const name = event.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const out = []
  const sends = `(?:PostSessionEvent\\(\\s*\\w+\\s*,\\s*"${name}"\\s*,|\\w*Event\\(\\s*"${name}"\\s*,|Invoke\\(\\s*"${name}"\\s*,|Publish\\(\\s*"${name}"\\s*,|\\.Add\\(\\(\\s*"${name}"\\s*,|@event\\s*=\\s*"${name}"\\s*,\\s*data\\s*=)\\s*`
  for (const m of cs.matchAll(new RegExp(sends, 'g'))) {
    const at = m.index + m[0].length
    const rest = cs.slice(at)
    const inline = /^new\s*\{/.exec(rest)
    if (inline) {
      out.push(anonFields(balanced(cs, at + inline[0].length - 1) ?? ''))
      continue
    }
    const call = /^([A-Za-z_]\w*)\(/.exec(rest)
    const decl = call && new RegExp(`object\\??\\s+${call[1]}\\s*\\([^)]*\\)\\s*=>\\s*new\\s*\\{`).exec(cs)
    out.push(decl ? anonFields(balanced(cs, decl.index + decl[0].length - 1) ?? '') : null)
  }
  for (const m of cs.matchAll(new RegExp(`new\\s*\\{(?=\\s*@event\\s*=\\s*"${name}"\\s*,(?!\\s*data\\s*=))`, 'g'))) {
    out.push(anonFields(balanced(cs, m.index + m[0].length - 1) ?? '').filter(field => field !== 'event'))
  }
  return out
}
