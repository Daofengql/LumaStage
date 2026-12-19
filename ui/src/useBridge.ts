import { reactive } from 'vue'
import type { AppState, Preset } from './types'
declare global {
  interface Window {
    ipc?: { postMessage:(text:string)=>void }
    __stageSync?:(patch:Partial<AppState>)=>void
  }
}
// A second running instance must never receive this console's camera preview.
export const previewChannel='lumastage-preview-'+(new URLSearchParams(location.search).get('instance')??'local')
export const state = reactive<AppState>({render_size:[0,0],catalog:[],loading:false,notice:'',visible:false,fps:0})
export const send = (type:string, extra:Record<string,unknown>={}) =>
  window.ipc?.postMessage(JSON.stringify({type,...extra}))
export function set<K extends keyof Preset>(key:K,value:Preset[K]){
  if(state.preset) state.preset[key]=value
  send('set',{key,value})
}
export function init(){
  window.__stageSync = patch => Object.assign(state, patch)
  send('ready')
}
