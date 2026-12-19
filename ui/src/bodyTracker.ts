import PoseWorker from './poseWorker?worker&inline'
import HandWorker from './handWorker?worker&inline'
import { VisionLane, type WasmFiles } from './visionLane'
import { assignHands, bodyInsideHand, HandHistory, type Candidate } from './hands'
import { ArmRecovery, bodyInsideFace, faceOffset, type FaceReference } from './armRecovery'
import type { shoulders, Limbs, HandRegion } from './shoulders'

type PoseResult={time:number,pose:ReturnType<typeof shoulders>,body:Limbs|null}
type HandResult={time:number,hands:Candidate[],aspect:number}

export class BodyTracker {
  private body:VisionLane<PoseResult,{full:boolean}>
  private fingers:VisionLane<HandResult,{regions?:HandRegion[]}>
  private last?:PoseResult & {expires:number}
  private tracked=new HandHistory()
  private recovery=new ArmRecovery()
  private lastWide=-Infinity
  private trackingHands=false
  private width=0
  private height=0
  private resizedAt=0

  private usableLimbs(frame:PoseResult|undefined,hands:Pick<Candidate,'points'>[]) {
    if(!frame?.body || (!frame.pose && bodyInsideHand(frame.body,hands))) return null
    if(bodyInsideFace(frame.body,this.recovery.faceAt(frame.time),this.height/this.width)) return null
    return frame.body
  }

  constructor(wasm:WasmFiles) {
    this.body=new VisionLane<PoseResult,{full:boolean}>(wasm,()=>new PoseWorker(),'pose_landmarker_lite.task',60,data=>{
      if(data.time<this.resizedAt) return
      if(this.trackingHands) this.recovery.observeBody(data.body,data.time)
      if(data.pose || data.body) {
        this.last={...data,expires:Math.min(data.time+650,performance.now()+350)}
      }
    })
    this.fingers=new VisionLane<HandResult,{regions?:HandRegion[]}>(wasm,()=>new HandWorker(),'hand_landmarker.task',75,data=>{
      if(data.time<this.resizedAt) return
      const wrists=this.last && Math.abs(this.last.time-data.time)<180 ? this.usableLimbs(this.last,data.hands)?.wrists : undefined
      const face=this.recovery.faceAt(data.time)
      const assigned=assignHands(data.hands,wrists??{},data.aspect,h=>!!faceOffset(face,h,data.aspect))
      this.tracked.update(assigned,data.time,performance.now())
    })
  }
  enableHands(enabled:boolean) {
    if(enabled===this.trackingHands) return
    this.trackingHands=enabled
    if(!enabled) {
      this.fingers.stop()
      this.tracked.clear()
      this.recovery.clear()
      this.lastWide=-Infinity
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
      this.recovery.clear()
      this.lastWide=-Infinity
    }
    this.body.update(image,time,{full})
    this.enableHands(full && hands)
    if(this.trackingHands) {
      const hands=this.tracked.sample(time)
      // A bad pose wrist can otherwise keep cropping out the real hand.
      const wide=hands.length<2 && this.recovery.faceAt(time) && time-this.lastWide>450
      const crops=!wide && this.last && time<this.last.expires && time-this.last.time<280 && !this.body.failed
        ? this.usableLimbs(this.last,hands)?.handRegions : undefined
      // A successful wide detection must not be lost on the next frame
      // when the pose tracker is still reporting the occluded wrist.
      const regions=crops && hands.every(({points})=>crops.some(({x,y,size})=>
        [0,5,9,17].every(i=>Math.abs(points[i][0]*this.width-x-size/2)<size/2 &&
          Math.abs(points[i][1]*this.height-y-size/2)<size/2))) ? crops : undefined
      if(this.fingers.update(image,time,{regions}) && !regions) this.lastWide=time
    }
  }
  sample(now:number,full:boolean,handsEnabled:boolean,face?:FaceReference) {
    const last=!this.body.failed && this.last && now<this.last.expires ? this.last : undefined
    const enabled=full && handsEnabled && this.trackingHands && !this.fingers.failed
    const observed=enabled ? this.tracked.sample(now) : []
    if(enabled) this.recovery.observeFace(face,now)
    const limbs=full ? this.usableLimbs(last,observed) : null
    const pose=full && last?.body && !limbs ? null : last?.pose??null
    const {hands,directions,recovered}=this.recovery.combine(enabled?limbs:null,last?.time,observed,
      this.height/this.width,now,side=>this.tracked.captured(side))
    const visible=enabled ? directions : limbs?.directions??{}
    const arms=(visible.left_lower_arm||recovered.left) && (visible.right_lower_arm||recovered.right)
    const legs=visible.left_lower_leg && visible.right_lower_leg
    const status=this.body.failed?'身体追踪未启动，请重新开启面捕':
      this.body.loading?'正在开启身体追踪…':
      !full ? (pose?'正在追踪上半身':'请让双肩进入画面'):
      (recovered.left||recovered.right) ? (recovered.left && recovered.right ? '正在估算双臂位置'
        : recovered.left ? '正在估算左臂位置' : '正在估算右臂位置') :
      !pose ? '请让肩膀和双脚进入画面':
      arms && legs ? '正在追踪全身':
      arms ? '请让双脚进入画面':
      legs ? '请让双臂进入画面':'请让双臂和双脚进入画面'
    const handStatus=!full||!handsEnabled ? '' : this.fingers.failed?'手部追踪未启动，请重新开启手部追踪':
      this.fingers.loading?'正在开启手部追踪…': hands.length===2?'正在追踪双手':
      hands.length ? (hands[0].side==='left'?'正在追踪左手':'正在追踪右手') : '请让手掌和手指清晰入镜'
    return {pose,limbs,status,hands,handStatus,directions:visible,recovered}
  }
  stop() {
    this.enableHands(false)
    this.body.stop()
    this.last=undefined
  }
}
