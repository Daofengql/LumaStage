import PoseWorker from './poseWorker?worker&inline'
import HandWorker from './handWorker?worker&inline'
import { VisionLane, type WasmFiles } from './visionLane'
import { assignHands, bodyInsideHand, HandHistory, type Candidate } from './hands'
import type { shoulders, Limbs, HandRegion } from './shoulders'

type PoseResult={time:number,pose:ReturnType<typeof shoulders>,body:Limbs|null}
type HandResult={time:number,hands:Candidate[],aspect:number}

function usableLimbs(frame:PoseResult|undefined,hands:Pick<Candidate,'points'>[]) {
  if(!frame?.body || (!frame.pose && bodyInsideHand(frame.body,hands))) return null
  return frame.body
}

export class BodyTracker {
  private body:VisionLane<PoseResult,{full:boolean}>
  private fingers:VisionLane<HandResult,{regions?:HandRegion[]}>
  private last?:PoseResult & {expires:number}
  private tracked=new HandHistory()
  private trackingHands=false
  private width=0
  private height=0
  private resizedAt=0

  constructor(wasm:WasmFiles) {
    this.body=new VisionLane<PoseResult,{full:boolean}>(wasm,()=>new PoseWorker(),'pose_landmarker_lite.task',60,data=>{
      if(data.time>=this.resizedAt && (data.pose || data.body)) {
        this.last={...data,expires:Math.min(data.time+650,performance.now()+350)}
      }
    })
    this.fingers=new VisionLane<HandResult,{regions?:HandRegion[]}>(wasm,()=>new HandWorker(),'hand_landmarker.task',75,data=>{
      if(data.time<this.resizedAt) return
      const wrists=this.last && Math.abs(this.last.time-data.time)<180 ? usableLimbs(this.last,data.hands)?.wrists : undefined
      this.tracked.update(assignHands(data.hands,wrists??{},data.aspect),data.time,performance.now())
    })
  }
  enableHands(enabled:boolean) {
    if(enabled===this.trackingHands) return
    this.trackingHands=enabled
    if(!enabled) {
      this.fingers.stop()
      this.tracked.clear()
    }
  }
  update(image:ImageBitmap,time:number,full:boolean,hands:boolean) {
    // Crops use source pixels. Never reuse them across a stream resize,
    // even if an inference started before the resize finishes afterwards.
    if(this.width!==image.width || this.height!==image.height) {
      this.width=image.width
      this.height=image.height
      this.resizedAt=time
      this.last=undefined
      this.tracked.clear()
    }
    this.body.update(image,time,{full})
    this.enableHands(full && hands)
    if(this.trackingHands) {
      const regions=this.last && time<this.last.expires && time-this.last.time<280 && !this.body.failed
        ? usableLimbs(this.last,this.tracked.sample(time))?.handRegions : undefined
      this.fingers.update(image,time,{regions})
    }
  }
  sample(now:number,full:boolean,handsEnabled:boolean) {
    const last=!this.body.failed && this.last && now<this.last.expires ? this.last : undefined
    const pose=last?.pose??null
    const hands=full && handsEnabled && this.trackingHands && !this.fingers.failed
      ? this.tracked.sample(now) : []
    const limbs=full ? usableLimbs(last,hands) : null
    const visible=limbs?.directions
    const arms=visible?.left_lower_arm && visible?.right_lower_arm
    const legs=visible?.left_lower_leg && visible?.right_lower_leg
    const status=this.body.failed?'身体追踪未启动，请重新开启面捕':
      this.body.loading?'正在开启身体追踪…':
      !full ? (pose?'正在追踪上半身':'请让双肩进入画面'):
      !pose ? '请让肩膀和双脚进入画面':
      arms && legs ? '正在追踪全身':
      arms ? '请让双脚进入画面':
      legs ? '请让双臂进入画面':'请让双臂和双脚进入画面'
    const handStatus=!full||!handsEnabled ? '' : this.fingers.failed?'手部追踪未启动，请重新开启手部追踪':
      this.fingers.loading?'正在开启手部追踪…': hands.length===2?'正在追踪双手':
      hands.length ? (hands[0].side==='left'?'正在追踪左手':'正在追踪右手') : '请让手掌和手指清晰入镜'
    return {pose,limbs,status,hands,handStatus}
  }
  stop() {
    this.enableHands(false)
    this.body.stop()
    this.last=undefined
  }
}
