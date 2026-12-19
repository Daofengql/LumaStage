import PoseWorker from './poseWorker?worker&inline'
import type { shoulders, Limbs } from './shoulders'

// A separate, bounded pose queue. A missing pose must never block facial tracking.
export class BodyTracker {
  private worker?: Worker
  private busy=false
  private failed=false
  private sent=-Infinity
  private received=-Infinity
  private pose:ReturnType<typeof shoulders>=null
  private limbs:Limbs|null=null
  private timeout?:number
  private wasm:{wasmLoaderPath:string, wasmBinaryPath:string}

  constructor(wasm:{wasmLoaderPath:string, wasmBinaryPath:string}) { this.wasm=wasm }

  private fail() {
    this.stop()
    this.failed=true
  }
  private async start() {
    this.busy=true
    const worker=this.worker=new PoseWorker()
    worker.onerror=()=>{if(this.worker===worker) this.fail()}
    worker.onmessage=({data})=>{
      if (this.worker!==worker) return
      clearTimeout(this.timeout)
      if (data.error) return this.fail()
      this.busy=false
      if (data.pose || data.body) {
        this.limbs=data.body
        this.pose=data.pose
        this.received=data.time
      }
    }
    this.timeout=window.setTimeout(()=>this.fail(),20000)
    try {
      const response=await fetch('/mediapipe/pose_landmarker_lite.task')
      if (!response.ok) throw Error('pose model')
      const model=await response.arrayBuffer()
      if (this.worker===worker) worker.postMessage({wasm:this.wasm,model:new Uint8Array(model)},[model])
    } catch {
      if (this.worker===worker) this.fail()
    }
  }
  update(image:ImageBitmap,time:number,full:boolean) {
    if (this.failed) return
    if (!this.worker) {
      void this.start().catch(()=>this.fail())
    } else if (!this.busy && time-this.sent>=60) {
      this.busy=true
      this.sent=time
      this.timeout=window.setTimeout(()=>this.fail(),3000)
      try { this.worker.postMessage({image,time,full}) } catch { this.fail() }
    }
  }
  sample(now:number,full:boolean) {
    const pose=now-this.received<350 ? this.pose : null
    const limbs=full && now-this.received<350 ? this.limbs : null
    const visible=limbs?.directions
    const status=this.failed?'身体追踪未启动，请重新开启面捕':
      this.sent===-Infinity?'正在开启身体追踪…':
      full ? (pose && visible && ['left','right'].every(side=>
        visible[side+'_lower_arm'] && visible[side+'_lower_leg'])?'正在追踪全身':'请让双手和双脚进入画面'):
      pose?'正在追踪上半身':'请让双肩进入画面'
    return {pose,limbs,status}
  }
  stop() {
    this.worker?.terminate()
    this.worker=undefined
    this.failed=this.busy=false
    this.sent=this.received=-Infinity
    this.pose=null
    this.limbs=null
    clearTimeout(this.timeout)
  }
}
