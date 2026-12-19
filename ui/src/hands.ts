// Only this adapter needs MediaPipe landmark ordering. The rig receives
// anatomical flexion angles and a direction in the output camera plane.
import type { HandRegion, Limbs } from './shoulders'
type Point = { x:number, y:number, z:number }
type XY = [number, number]
type XYZ = [number, number, number]
type Side = 'left' | 'right'
export type Wrists = Partial<Record<Side, XY>>
type HandPose = { direction?:XY, bend:XYZ[], spread:number[] }
export type Hand = { side:Side, points:XY[], pose:HandPose }
export type Candidate = { label?:Side, score:number, points:XY[], pose:HandPose }
type Detection = {
  landmarks:Point[][], worldLandmarks:Point[][],
  handedness:{categoryName:string, score:number}[][]
}

export const handColors={left:'#ffad78',right:'#c0a2ff'} as const
export const connections = [
  [0,1],[1,2],[2,3],[3,4],
  [0,5],[5,6],[6,7],[7,8],
  [5,9],[9,10],[10,11],[11,12],
  [9,13],[13,14],[14,15],[15,16],
  [13,17],[17,18],[18,19],[19,20],[17,0],
] as const

const clamp = (x:number,min:number,max:number) => Math.min(max,Math.max(min,x))
const finite = (p:Point) => p && [p.x,p.y,p.z].every(Number.isFinite)
const dot = (a:XYZ,b:XYZ) => a[0]*b[0]+a[1]*b[1]+a[2]*b[2]
const length = (v:XYZ) => Math.hypot(...v)
const unit = (v:XYZ):XYZ => {
  const d=length(v)
  return Number.isFinite(d) && d>1e-7 ? [v[0]/d,v[1]/d,v[2]/d] : [0,0,0]
}
const angle = (a:XYZ,b:XYZ) => Math.acos(clamp(dot(a,b),-1,1))
const flex = (angle:number) => clamp(angle-0.06,0,2.1)

function measure(points:Point[],world:Point[]|undefined,width:number,height:number):HandPose|null {
  if(points.length!==21 || !points.every(finite) ||
    ![width,height].every(v=>Number.isFinite(v) && v>0)) return null
  const wrist=points[0]
  if ([wrist,points[5],points[9],points[13],points[17]].some(p=>p.x<0||p.x>1||p.y<0||p.y>1)) return null
  const dx=(points[9].x-wrist.x)*width, dy=(wrist.y-points[9].y)*height
  const d=Math.hypot(dx,dy)
  const span=Math.hypot((points[5].x-points[17].x)*width,(points[5].y-points[17].y)*height)
  if (Math.max(d,span)<7) return null
  // Metric landmarks are local to the hand. If absent, normalized z is
  // measured in image widths. Neither representation is a scene position.
  const p=world?.length===21 && world.every(finite)
    ? world : points.map(q=>({...q,y:q.y*height/width}))
  const vector=(a:number,b:number):XYZ=>[p[b].x-p[a].x,p[b].y-p[a].y,p[b].z-p[a].z]
  const along=unit(vector(0,9)), edge=vector(17,5)
  const offset=dot(edge,along)
  const across=unit([edge[0]-along[0]*offset,edge[1]-along[1]*offset,edge[2]-along[2]*offset])
  if(!length(along)||!length(across)) return null
  const bend:XYZ[]=[], spread:number[]=[]
  for(let root=1;root<21;root+=4) {
    const [a,b,c]=[0,1,2].map(i=>unit(vector(root+i,root+i+1)))
    if(!length(a)||!length(b)||!length(c)) return null
    const x=dot(a,across), y=dot(a,along)
    // Separate sideways spreading from curling. Suppress unstable splay
    // when a closed finger points almost normal to the palm.
    const flat=Math.hypot(x,y)
    const thumb=root===1
    const base=thumb ? clamp(1.05-angle(a,along),0,0.78) : flex(Math.acos(clamp(flat,0,1)))
    const fan=thumb||y<=0 ? 0 : clamp(Math.atan2(x,y),-0.55,0.55)*clamp((flat-.25)/.5,0,1)
    bend.push([base,flex(angle(a,b)),flex(angle(b,c))])
    spread.push(fan)
  }
  return {direction:d>=Math.max(6,span*.3)?[dx/d,dy/d]:undefined,bend,spread}
}

// Reverse the square crops before any pixel thresholds, wrist matching,
// or preview drawing. World points already use hand-local metric units.
function restore(points:Point[],regions:HandRegion[],width:number,height:number) {
  if(points.length!==21 || !points.every(finite)) return []
  const tile=Math.floor(points[0].x*regions.length)
  const box=regions[tile]
  if(!box || points.some(p=>Math.floor(p.x*regions.length)!==tile)) return []
  return points.map(p=>({
    x:(box.x+(p.x*regions.length-tile)*box.size)/width,
    y:(box.y+p.y*box.size)/height,
    z:p.z*regions.length*box.size/width,
  }))
}

export function detectHands(result:Detection,width:number,height:number,regions?:HandRegion[]):Candidate[] {
  const candidates:Candidate[]=[]
  for(const [i,raw] of result.landmarks.slice(0,2).entries()){
    const points=regions ? restore(raw,regions,width,height) : raw
    const pose=measure(points,result.worldLandmarks[i],width,height)
    if(!pose) continue
    const category=result.handedness[i]?.[0]
    const name=category?.categoryName.toLowerCase()
    const label=name==='left'||name==='right'?name:undefined
    candidates.push({label,score:category?.score??0,points:points.map(p=>[p.x,p.y]),pose})
  }
  return candidates
}

// The pose detector can fit an entire miniature skeleton to an isolated
// hand. When no reliable shoulder line exists, discard that fit before it
// can steer the hips, anchor the wrong hand or feed a new wrist crop.
export function bodyInsideHand(body:Limbs,hands:Pick<Hand,'points'>[]):boolean {
  if(!body.lines.length) return false
  return hands.some(({points})=>{
    let x0=1, x1=0, y0=1, y1=0
    for(const [x,y] of points){
      x0=Math.min(x0,x)
      x1=Math.max(x1,x)
      y0=Math.min(y0,y)
      y1=Math.max(y1,y)
    }
    const padX=(x1-x0)*.1, padY=(y1-y0)*.1
    const inside=([x,y]:XY)=>x>=x0-padX && x<=x1+padX && y>=y0-padY && y<=y1+padY
    return body.lines.every(([a,b])=>inside(a)&&inside(b)) &&
      Object.values(body.wrists).every(p=>!p||inside(p))
  })
}

// Pose wrists are anatomical anchors even when hands cross. With no
// usable anchor, fall back to the SDK label. Never drive a side twice.
export function assignHands(candidates:Candidate[], wrists:Wrists, aspect:number):Hand[] {
  const sides=['left','right'] as const
  const options = candidates.map(c=>sides.map(side=>{
    const point=wrists[side]
    const match=c.label===side
    if(!point) return match && c.score>=.65 ? .35+c.score*.1 : 0
    const [x,y]=c.points[0]
    const distance=([a,b]:XY)=>Math.hypot(x-a,(y-b)*aspect)
    const dist=distance(point)
    // Close to the lens, the pose model can put an occluded wrist a palm
    // length away. Scale the gate with this hand, not the avatar.
    const radius=Math.max(.17,Math.min(.33,1.5*distance(c.points[9])))
    if(dist>radius) return 0
    return 1.1-.55*dist/radius+(match && c.score>=.65 ? .1 : 0)
  }))
  let best=0
  let result:Hand[]=[]
  for(let l=-1;l<candidates.length;l++) for(let r=-1;r<candidates.length;r++) {
    if(l>=0 && l===r) continue
    const total=(options[l]?.[0]??0)+(options[r]?.[1]??0)
    if(total<=best) continue
    best=total
    result=[]
    for(const [side,i] of [l,r].entries()) {
      if(!options[i]?.[side]) continue
      const {points,pose}=candidates[i]
      result.push({side:sides[side],points,pose})
    }
  }
  return result
}

// Age each side separately. A slow inference should not consume the entire
// dropout grace period, but a stalled worker must not replay an old pose.
export class HandHistory {
  private samples=new Map<Side,{hand:Hand,expires:number}>()

  update(hands:Hand[],captured:number,received:number) {
    const latency=received-captured
    if(latency<0 || latency>=650) return
    const expires=Math.min(captured+650,received+clamp(1.4*latency,220,380))
    for(const hand of hands) this.samples.set(hand.side,{hand,expires})
  }

  sample(now:number) {
    const hands:Hand[]=[]
    for(const [side,{hand,expires}] of this.samples) {
      if(now<expires) hands.push(hand)
      else this.samples.delete(side)
    }
    return hands
  }

  clear(){ this.samples.clear() }
}
