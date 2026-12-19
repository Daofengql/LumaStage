// Reconcile independent observations in square pixels before retargeting.
// The camera knows image positions. Only the rig knows its reach and eye line.
import type { Hand, Side, XY, XYZ } from './hands'
import type { Limbs } from './shoulders'

export type FaceReference={x:number,y:number,size:number,time:number}
export type ArmTarget={anchor:'face'|'shoulder',offset:XYZ,pole?:XY}
type Measure={points:XY[]}
type Memory={time:number,upper:XY}
type Recovery='face'|'shoulder'|'wrist'

// Do not draw a rejected pose wrist over the independent hand detection.
// Without a reliable elbow there is no measured segment to draw.
export function previewLines(body:Limbs|null,hands:Hand[],recovered:Partial<Record<Side,Recovery>>) {
  if(!body || (!recovered.left && !recovered.right)) return body?.lines
  const lines=body.lines.filter(([,,name])=>{
    for(const side of ['left','right'] as const) {
      if(!recovered[side]) continue
      if(name===side+'_lower_arm' || (name===side+'_upper_arm' && recovered[side]!=='wrist')) return false
    }
    return true
  })
  for(const {side,points} of hands) {
    const elbow=body.arms[side].elbow
    if(recovered[side]==='wrist' && elbow) lines.push([elbow,points[0]])
  }
  return lines
}

function delta(a:XY,b:XY,aspect:number):XY {
  return [b[0]-a[0],(a[1]-b[1])*aspect]
}
const distance=(a:XY,b:XY,aspect:number)=>Math.hypot(...delta(a,b,aspect))
function palmSize({points:p}:Measure,aspect:number) {
  // The longer of two nearly perpendicular spans resists foreshortening.
  return Math.max(distance(p[0],p[9],aspect),distance(p[5],p[17],aspect))
}

export function faceOffset(face:FaceReference|undefined,hand:Measure,aspect:number,held=false):XYZ|undefined {
  if(!face || !(face.size>0) || !(aspect>0)) return
  const p=hand.points, scale=face.size
  const ratio=palmSize(hand,aspect)/scale
  // An oversized hand close to the lens must not snap to the face behind it.
  if(!(ratio>=(held?.21:.25) && ratio<=(held?1.39:1.24))) return
  const center:XY=[(p[0][0]+p[9][0])/2,(p[0][1]+p[9][1])/2]
  const [dx,dy]=delta([face.x,face.y],center,aspect)
  const x=dx/scale,y=dy/scale
  // A palm can run across the brow with its centre above the face. Check
  // the closest point of its centre line as well as a fingertip on a cheek.
  // The centre bound prevents one stray fingertip from pulling an arm.
  const r=Math.hypot(x,y+.08)
  const near=held?.99:.85
  if(!(r<=near+.48)) return
  if(r>near){
    const [ax,ay]=delta([face.x,face.y],p[0],aspect)
    const [vx,vy]=delta(p[0],p[9],aspect)
    const t=Math.min(1,Math.max(0,-(ax*vx+ay*vy)/Math.max(1e-9,vx*vx+vy*vy)))
    if(Math.hypot(ax+t*vx,ay+t*vy)>scale*(near-.04) && ![4,8,12,16,20].some(i=>
      distance([face.x,face.y],p[i],aspect)<scale*(near-.20))) return
  }
  // Z is a small clearance estimate, not a metric depth measurement.
  return [x,y,.10+Math.max(0,ratio-.65)*.65]
}

// In close-ups the body detector occasionally places a complete torso
// inside the visible head. Such wrists cannot be used to assign hands.
export function bodyInsideFace(body:Limbs,face:FaceReference|undefined,aspect:number) {
  if(!face) return false
  const {left,right}=body.arms
  const inside=(v?:XY)=>v && distance([face.x,face.y],v,aspect)<face.size*.84
  return !!(inside(left.shoulder) && inside(right.shoulder))
}

export class ArmRecovery {
  private recent:Partial<Record<Side,Memory>>={}
  private close:Partial<Record<Side,number>>={}
  private faces:FaceReference[]=[]
  private bodyHead?:FaceReference

  clear(){
    this.recent={}
    this.close={}
    this.faces=[]
    this.bodyHead=undefined
  }

  observeBody(body:Limbs|null,time:number) {
    this.bodyHead=body?.head && {...body.head,time}
  }

  observeFace(face:FaceReference|undefined,now:number) {
    if(face) this.faces.push(face)
    while(this.faces.length && (this.faces.length>16 || now-this.faces[0].time>480)) this.faces.shift()
  }

  // Match by capture time. A delayed hand result must not be paired with
  // a new head position after the wearer turns or steps out of frame.
  faceAt(time:number) {
    let nearest:FaceReference|undefined,dt=185
    for(const f of this.faces){
      const age=Math.abs(time-f.time)
      if(age<dt){ nearest=f;dt=age }
    }
    if(nearest) return nearest
    const head=this.bodyHead
    return head && Math.abs(time-head.time)<125 ? head : undefined
  }

  combine(limbs:Limbs|null,poseTime:number|undefined,hands:Hand[],aspect:number,
    now:number,captured:(side:Side)=>number|undefined) {
    const directions={...limbs?.directions}
    const recovered:Partial<Record<Side,Recovery>>={}
    const output=hands.map(h=>({...h,pose:{...h.pose}}))
    for(const side of ['left','right'] as const){
      const hand=output.find(h=>h.side===side)
      const upper=side+'_upper_arm',lower=side+'_lower_arm'
      const u=directions[upper],l=directions[lower]
      const arm=limbs?.arms[side],span=limbs?.armSpan
      const shoulder=arm?.shoulder,elbow=arm?.elbow,wrist=limbs?.wrists[side]
      const time=captured(side)
      const fresh=time!==undefined && now>=time && now-time<=390
      const paired=fresh && poseTime!==undefined && Math.abs(time-poseTime)<190
      const point=hand?.points[0]
      const validUpper=u && shoulder && elbow && (!span || distance(shoulder,elbow,aspect)<span*.8)
      const validLower=l && elbow && wrist && (!span || distance(elbow,wrist,aspect)<span*.78)
      const mismatch=paired && point && hand && wrist &&
        distance(wrist,point,aspect)>Math.max(.024,(span??0)*.17,palmSize(hand,aspect)*.85)
      if(validUpper && !mismatch && poseTime!==undefined) this.recent[side]={time:poseTime,upper:u}
      if(!hand || !point || !fresh || (poseTime!==undefined && poseTime-time>=190 && validUpper && validLower)) continue

      const face=this.faceAt(time)
      const near=faceOffset(face,hand,aspect,time-(this.close[side]??-Infinity)<320)
      if(near) this.close[side]=time
      else if(face) delete this.close[side]
      const prior=this.recent[side]
      const pole=validUpper && paired && !mismatch ? u : prior && Math.abs(time-prior.time)<700 ? prior.upper : undefined

      // Keep a coherent shoulder-elbow-wrist measurement. A face-relative
      // palm target is still useful when proportions make those directions
      // miss the face on the avatar. The rig decides whether to correct it.
      if(near && face && now-face.time<390) {
        hand.pose.target={anchor:'face',offset:near,pole}
        if(validUpper && validLower && !mismatch && paired) continue
        recovered[side]='face'
      } else if(validUpper && validLower && !mismatch) {
        continue
      } else if(paired && validUpper && elbow) {
        // A usable elbow fixes the upper arm. Only replace the noisy wrist.
        const v=delta(elbow,point,aspect),d=Math.hypot(...v)
        if(d>=.01 && (!span || d<=span*.78)){
          directions[lower]=[v[0]/d,v[1]/d]
          recovered[side]='wrist'
          continue
        }
      }
      if(!recovered[side] && paired && shoulder && span && span>.07) {
        const [x,y]=delta(shoulder,point,aspect)
        const reach=Math.hypot(x,y)/span
        if(reach>.045 && reach<1.32){
          hand.pose.target={anchor:'shoulder',offset:[x/span,y/span,0],pole}
          recovered[side]='shoulder'
        }
      }
      if(recovered[side]){
        delete directions[upper]
        delete directions[lower]
      }
    }
    return {directions,hands:output,recovered}
  }
}
