const { contextBridge, ipcRenderer } = require('electron')

const listen = channel => handler => ipcRenderer.on(channel, (_event, value) => handler(value))

contextBridge.exposeInMainWorld('assistant', {
  open: () => ipcRenderer.invoke('open'),
  download: () => ipcRenderer.invoke('download'),
  ask: request => ipcRenderer.invoke('ask', request),
  stop: () => ipcRenderer.invoke('stop'),
  reply: answer => ipcRenderer.send('reply', answer),
  onEvent: listen('event'),
  onProgress: listen('progress'),
  onApproval: listen('approval'),
  onQuestion: listen('question'),
  onCloseCard: listen('close-card'),
})
