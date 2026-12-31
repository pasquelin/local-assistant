const { contextBridge, ipcRenderer } = require('electron')

contextBridge.exposeInMainWorld('assistant', {
  onCard: show => ipcRenderer.once('card', (_event, card) => show(card)),
  reply: content => ipcRenderer.send('reply', content),
})
