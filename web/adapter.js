// SPDX-License-Identifier: MIT OR Apache-2.0
export function open(module, query, host) {
  // Manager 0.6.3 passes save entries as pairs. Newer Workers pass a Map.
  const saves = host.saves instanceof Map ? host.saves : new Map(host.saves)
  return module.openPortableSession({...host, saves}, {
    userFiles: ['AdvData/SAVEDATA/'],
    audio: true,
  })
}
