type Point = { x:number, y:number, z:number, visibility?:number }

function visible(p?:Point): p is Required<Point> {
  return !!p && [p.x,p.y,p.z].every(Number.isFinite) && (p.visibility??0)>=.6 &&
    p.x>=0 && p.x<=1 && p.y>=0 && p.y<=1
}

// MediaPipe image coordinates use Y down, smaller Z closer and depth in image widths.
export function shoulders(points:Point[] | undefined, width:number, height:number) {
  const left=points?.[11], right=points?.[12]
  if (!visible(left) || !visible(right) || !(width>0 && height>0)) return null
  const aspect=height/width
  const dx=left.x-right.x, dy=(right.y-left.y)*aspect
  // With the whole person framed, shoulders can span less than 9% of the image.
  const hipL=points?.[23], hipR=points?.[24]
  const bothHips=visible(hipL) && visible(hipR)
  if (dx<(bothHips ? .035 : .09)) return null
  const slope=Math.atan2(dy,dx)
  const body_yaw=Math.atan2(left.z-right.z, Math.hypot(dx,dy))
  let body_roll=slope
  let axis:number[][] | undefined
  // A sideways lean can leave the shoulders level. Ignore inferred hips outside the crop.
  if (bothHips && hipL.x>hipR.x) {
    const sx=(left.x+right.x)/2, sy=(left.y+right.y)/2
    const hx=(hipL.x+hipR.x)/2, hy=(hipL.y+hipR.y)/2
    const length=(hy-sy)*aspect
    if (length>dx*.4) {
      const lean=Math.atan2(hx-sx,length)
      const confidence=Math.min(hipL.visibility,hipR.visibility)
      const weight=Math.min(.8,Math.max(0,(confidence-.6)*3.2))
      body_roll=slope+(lean-slope)*weight
      axis=[[sx,sy],[hx,hy]]
    }
  }
  return { body_roll, body_yaw, line:[[left.x,left.y],[right.x,right.y]], axis }
}

// Landmarks refer to anatomical left/right, independent of the mirrored preview.
const segments = [
  ['left_upper_arm',11,13], ['left_lower_arm',13,15],
  ['right_upper_arm',12,14], ['right_lower_arm',14,16],
  ['left_upper_leg',23,25], ['left_lower_leg',25,27], ['left_foot',27,31],
  ['right_upper_leg',24,26], ['right_lower_leg',26,28], ['right_foot',28,32],
] as const
type XY = [number,number]
export type HipOrigin = { x:number,y:number,scale:number }
export type HandRegion={x:number,y:number,size:number}
export type ArmPoints={shoulder?:XY,elbow?:XY}
export type Limbs = {
  handRegions?:HandRegion[]
  arms:Record<'left'|'right',ArmPoints>
  armSpan?:number
  head?:{x:number,y:number,size:number}
  directions:Record<string,XY>, lines:[XY,XY,string?][], center?:HipOrigin, wrists:{left?:XY,right?:XY}
}

// The body model sometimes retains a good head outline when a hand
// obscures a face. Require consistent eyes, ears and shoulder geometry
// before using it as a lower-priority reference for a hand position.
function poseHead(points:Point[],width:number,ratio:number) {
  const [l,r,a,b,sl,sr]=[2,5,7,8,11,12].map(i=>points[i])
  if(![l,r,a,b,sl,sr].every(p=>visible(p) && p.visibility>=.75)) return
  const span=(p:Point,q:Point)=>Math.hypot(p.x-q.x,(p.y-q.y)*ratio)
  const eyes=span(l,r), ears=span(a,b), shoulders=span(sl,sr)
  if(!(l.x>r.x && a.x>b.x && sl.x>sr.x && ears*width>=16 &&
    eyes>.25*ears && eyes<.68*ears && ears>.18*shoulders && ears<.62*shoulders)) return
  const x=(l.x+r.x)/2,y=(l.y+r.y)/2
  const drop=((sl.y+sr.y)/2-y)*ratio
  if(drop<.6*ears || drop>2.7*ears || Math.abs(x-(sl.x+sr.x)/2)>.72*shoulders) return
  return {x,y,size:(ears+eyes*2.2)/2}
}

export function limbs(points:Point[]|undefined,width:number,height:number):Limbs|null {
  if (!points || !(width>0 && height>0)) return null
  const directions:Record<string,XY>={}
  const lines:Limbs['lines']=[]
  const ratio=height/width
  for(const [name,start,end] of segments){
    const a=points[start], b=points[end]
    if (!visible(a) || !visible(b)) continue
    const x=b.x-a.x, y=(a.y-b.y)*ratio
    const length=Math.hypot(x,y)
    // At less than a few pixels the angle changes wildly between frames.
    if (length*width<5 || length<.01) continue
    directions[name]=[x/length,y/length]
    lines.push([[a.x,a.y],[b.x,b.y],name])
  }
  const l=points[23],r=points[24],sl=points[11],sr=points[12]
  let center:HipOrigin|undefined
  if(visible(l)&&visible(r)){
    lines.push([[l.x,l.y],[r.x,r.y]])
    if(visible(sl)&&visible(sr)){
      const x=(l.x+r.x)/2, y=(l.y+r.y)*ratio/2
      const torso=Math.hypot(x-(sl.x+sr.x)/2,y-(sl.y+sr.y)*ratio/2)
      if(torso>.09) center={x,y,scale:1/torso}
    }
  }
  const xy=(p?:Point):XY|undefined=>visible(p)?[p.x,p.y]:undefined
  const wrists={left:xy(points[15]),right:xy(points[16])}
  const arms={
    left:{shoulder:xy(sl),elbow:xy(points[13])},
    right:{shoulder:xy(sr),elbow:xy(points[14])},
  }
  // Projected arm reach, in image widths. Prefer a visible torso over
  // shoulder separation, which contracts sharply in a side view.
  const armSpan=center ? 1.12/center.scale : visible(sl)&&visible(sr)&&sl.x-sr.x>.07
    ? 1.55*Math.hypot(sl.x-sr.x,(sl.y-sr.y)*ratio) : undefined
  const regions=center && wrists.left && wrists.right
    ? handRegions(wrists.left,wrists.right,width/center.scale,width,height) : undefined
  return lines.length || wrists.left || wrists.right || (armSpan && arms.left.shoulder)
    ? {directions,lines,center,wrists,arms,armSpan,handRegions:regions,head:poseHead(points,width,ratio)} : null
}

// The palm detector resizes its input to a small square. In a full-length
// shot, pack two square wrist views into the same inference. Merge close
// wrists so a crossing hand never appears in two copies of the image.
export function handRegions(left:XY,right:XY,torso:number,width:number,height:number):HandRegion[]|undefined {
  const size=Math.max(80,1.22*torso)
  if(!(size<Math.max(width,height)*.45)) return
  const [lx,ly]=[left[0]*width,left[1]*height]
  const [rx,ry]=[right[0]*width,right[1]*height]
  const box=(x:number,y:number,size:number)=>({x:x-size/2,y:y-size/2,size})
  const distance=Math.max(Math.abs(lx-rx),Math.abs(ly-ry))
  return distance<size
    ? [box((lx+rx)/2,(ly+ry)/2,size+distance)]
    : [box(lx,ly,size),box(rx,ry,size)]
}

export function hipOffset(origin?:HipOrigin,now?:HipOrigin):XY|undefined {
  if(!origin||!now) return
  const delta=(v:number)=>Math.max(-2,Math.min(2,v*origin.scale))
  return [delta(now.x-origin.x),delta(origin.y-now.y)]
}
