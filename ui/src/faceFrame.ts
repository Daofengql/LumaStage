import type { FaceLandmarkerResult } from '@mediapipe/tasks-vision'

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
