// SPDX-License-Identifier: MIT OR Apache-2.0
// All engine code runs in this Worker. Use FileReaderSync for immutable files;
// only the game's writable save area is materialized in MEMFS.
export function open(module, query, host) {
  const m = module.instance(), fs = m.FS
  if (m.activeSession) throw Error('Session already open')
  // Keep selected files and writable overlays scoped to one session, even
  // when a host reuses the same Emscripten instance after a failed open.
  fs.mkdirTree('/game')
  fs.mount(fs.filesystems.MEMFS, {}, '/game')
  const release = () => fs.unmount('/game')
  try {
    return start(module, host, m, fs, release)
  } catch (error) {
    release()
    throw error
  }
}

function start(module, host, m, fs, release) {
  const path = name => {
    if (name.includes('\\') || name.split('/').some(s => !s || s === '.' || s === '..'))
      throw Error('Invalid file name')
    const p = '/game/' + name
    fs.mkdirTree(p.slice(0, p.lastIndexOf('/')))
    return p
  }
  // The engine discovers AdvData case-insensitively. MEMFS is case-sensitive.
  const root = host.paths.find(name => /^advdata\/mes\/start\.mes$/i.test(name))?.split('/')[0]
  if (!root) throw Error('Missing AdvData/MES/start.mes')
  const saveDir = root + '/SAVEDATA'
  const writable = name => /^AdvData\/SAVEDATA\/[^/]+$/i.test(name)
  host.paths.forEach((name, i) => {
    if (writable(name) || name.startsWith('.shinki/')) return
    const file = host.files[i]
    const node = fs.create(path(name), 0o444)
    node.usedBytes = file.size
    node.stream_ops = {...node.stream_ops,
      read(stream, dst, at, count, position) {
        if (position >= file.size) return 0
        const length = Math.min(file.size - position, count)
        return host.readAt(i, position, dst.subarray(at, at+length))
      }
    }
  })
  const prior = new Map()
  for (const [name,bytes] of host.saves) {
    if (!writable(name)) continue
    fs.writeFile(path(saveDir + "/" + name.split("/").pop()),bytes)
    prior.set(name,bytes)
  }
  const sync = () => {
    const dir = '/game/' + saveDir
    if (!fs.analyzePath(dir).exists) return
    for (const entry of fs.readdir(dir)) {
      if (entry.startsWith('.')) continue
      const file = dir + '/' + entry
      if (!fs.isFile(fs.stat(file).mode)) continue
      const name = 'AdvData/SAVEDATA/' + entry
      const data = fs.readFile(file), old = prior.get(name)
      if (old && old.length === data.length && data.every((b,i)=>b===old[i])) continue
      host.write(name,data)
      prior.set(name,data)
    }
  }
  m.audioOffset = 0
  m.audioRate = host.sampleRate || 48000
  return module.openSession(host, {
    flush() {
      try { sync() }
      finally { if (!m.activeSession) release() }
    },
    periodic: true,
  })
}
