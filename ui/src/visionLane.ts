// One worker, at most one inference in flight and no frame backlog.
// Each detector can time out or stop without touching the camera session.
export type WasmFiles = {wasmLoaderPath:string, wasmBinaryPath:string}
export class VisionLane<T extends {time:number}, Options extends object> {
  private worker?:Worker
  private request?:AbortController
  private timeout?:number
  private busy=false
  private sent=-Infinity
  failed=false
  get loading(){return this.sent===-Infinity && !this.failed}

  private readonly wasm:WasmFiles
  private readonly spawn:()=>Worker
  private readonly file:string
  private readonly interval:number
  private readonly receive:(result:T)=>void

  constructor(wasm:WasmFiles, spawn:()=>Worker, file:string, interval:number, receive:(result:T)=>void) {
    this.wasm=wasm
    this.spawn=spawn
    this.file=file
    this.interval=interval
    this.receive=receive
  }

  private fail() {
    this.stop()
    this.failed=true
  }
  private async start() {
    this.busy=true
    const request=this.request=new AbortController()
    try {
      const worker=this.worker=this.spawn()
      worker.onerror=()=>{if(this.worker===worker) this.fail()}
      worker.onmessage=({data})=>{
        if(this.worker!==worker) return
        clearTimeout(this.timeout)
        if(data.error) return this.fail()
        this.busy=false
        if(!data.ready) this.receive(data)
      }
      this.timeout=window.setTimeout(()=>this.fail(),20000)
      const response=await fetch('/mediapipe/'+this.file,{signal:request.signal})
      if(!response.ok) throw Error('model unavailable')
      const model=await response.arrayBuffer()
      if(this.worker===worker) worker.postMessage({wasm:this.wasm,model:new Uint8Array(model)},[model])
    } catch {
      if(this.request===request) this.fail()
    }
  }
  update(image:ImageBitmap,time:number,options:Options) {
    if(this.failed) return
    if(!this.worker) {
      void this.start()
    } else if(!this.busy && time-this.sent>=this.interval) {
      this.busy=true
      this.sent=time
      this.timeout=window.setTimeout(()=>this.fail(),3000)
      // The face worker takes ownership last. Each other worker gets its own copy.
      try {
        this.worker.postMessage({...options,image,time})
        return true
      } catch { this.fail() }
    }
  }
  stop() {
    this.request?.abort()
    this.request=undefined
    this.worker?.terminate()
    this.worker=undefined
    this.failed=this.busy=false
    this.sent=-Infinity
    clearTimeout(this.timeout)
  }
}
