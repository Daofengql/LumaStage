import type { FaceLandmarkerResult } from '@mediapipe/tasks-vision'
import type { FaceReference } from './armRecovery'

// Use fixed eye corners instead of the moving irises. Face depth is
// relative to the skull and is only meaningful for distances on the face.
export function faceReference(p:FaceLandmarkerResult['faceLandmarks'][number]|undefined,
  width:number,height:number,time:number):FaceReference|undefined {
  if(!p || !(width>0 && height>0)) return
  const corners=[p[33],p[133],p[362],p[263]]
  if([...corners,p[234],p[454]].some(q=>!q || ![q.x,q.y,q.z].every(Number.isFinite))) return
  const x=corners.reduce((s,q)=>s+q.x,0)/4, y=corners.reduce((s,q)=>s+q.y,0)/4
  const a=p[234], b=p[454]
  const size=Math.hypot(a.x-b.x,(a.y-b.y)*height/width,a.z-b.z)
  if(size*width<24 || size>1.25 || x<0 || x>1 || y<0 || y>1) return
  return {x,y,size,time}
}

// MediaPipe returns a column-major transform. Extract YXZ rotation;
// the rig negates pitch when it constructs its head quaternion.
export function toFaceFrame(result: FaceLandmarkerResult) {
  const m = result.facialTransformationMatrixes[0]?.data
  const categories = result.faceBlendshapes[0]?.categories
  if (!m || m.length !== 16 || !categories?.length || !m.every(Number.isFinite)) return null
  const scores = new Map(categories.map(c => [c.categoryName, c.score]))
  const score = (name: string) => Math.min(1, Math.max(0, scores.get(name) || 0))
  const pair = (name: string) => (score(name + 'Left') + score(name + 'Right')) / 2
  return {
    yaw: Math.atan2(m[8], m[10]),
    pitch: Math.atan2(m[9], Math.hypot(m[8], m[10])),
    roll: Math.atan2(m[1], m[5]),
    eye_blink_l: score('eyeBlinkLeft'),
    eye_blink_r: score('eyeBlinkRight'),
    gaze_x: (score('eyeLookOutLeft') + score('eyeLookInRight')
      - score('eyeLookInLeft') - score('eyeLookOutRight')) / 2,
    gaze_y: pair('eyeLookUp') - pair('eyeLookDown'),
    jaw_open: score('jawOpen'),
    smile: pair('mouthSmile'),
    brow_up_l: Math.max(score('browInnerUp'), score('browOuterUpLeft')),
    brow_up_r: Math.max(score('browInnerUp'), score('browOuterUpRight')),
    brow_angry_l: score('browDownLeft'),
    brow_angry_r: score('browDownRight'),
    snarl: pair('noseSneer'),
  }
}
