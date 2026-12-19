import test from 'node:test'
import assert from 'node:assert/strict'
import { shoulders, limbs, hipOffset } from '../src/shoulders.ts'

const frame = (left={},right={})=>{
  const landmarks=[]
  landmarks[11]={x:.75,y:.5,z:0,visibility:.95,...left}
  landmarks[12]={x:.25,y:.5,z:0,visibility:.95,...right}
  return shoulders(landmarks,800,400)
}

test('shoulder slope uses image aspect and depth points away from camera',()=>{
  const neutral=frame()
  assert.equal(neutral.body_roll,0)
  assert.equal(neutral.body_yaw,0)
  assert.equal(frame({y:.25},{y:.75}).body_roll,Math.atan(.5))
  assert.equal(frame({y:.75},{y:.25}).body_roll,-Math.atan(.5))
  assert.equal(frame({z:.25}).body_yaw,Math.atan(.5))
  assert.equal(frame({z:-.25}).body_yaw,-Math.atan(.5))
})

test('reject missing, unreliable and degenerate shoulder pairs',()=>{
  assert.equal(shoulders(undefined,640,480),null)
  for(const l of [{x:1.1},{x:.28},{x:.12},{y:-.2},{z:NaN},{visibility:.4}]){
    assert.equal(frame(l),null)
  }
  assert.equal(frame({},{visibility:0}),null)
})

test('visible hips detect lean with level shoulders, loss falls back to shoulders',()=>{
  const landmarks=[]
  const point=(x,y)=>({x,y,z:0,visibility:.95})
  landmarks[11]=point(.65,.2)
  landmarks[12]=point(.35,.2)
  landmarks[23]=point(.7,.8)
  landmarks[24]=point(.5,.8)
  const pose=shoulders(landmarks,800,400)
  assert.ok(Math.abs(pose.body_roll-.8*Math.atan(1/3))<1e-6)
  assert.deepEqual(pose.axis,[[.5,.2],[.6,.8]])
  for (const bad of [{visibility:.1},{y:1.2},{x:NaN}]) {
    landmarks[24]={...point(.5,.8),...bad}
    const fallback=shoulders(landmarks,800,400)
    assert.equal(fallback.body_roll,0)
    assert.equal(fallback.axis,undefined)
  }
})

test('missing hip confidence falls back to shoulder tilt without producing invalid angles',()=>{
  const points=[]
  for (const i of [11,12,23,24]) points[i]={x:i%2?.65:.35,y:i<20?.2:.8,z:0}
  points[11].visibility=points[12].visibility=.95
  points[11].y=.25
  const pose=shoulders(points,640,480)
  assert.ok(Math.abs(pose.body_roll-Math.atan(-.125))<1e-6)
})

test('full body uses anatomical sides in image space, even without face and shoulders',()=>{
  const p=[]
  const point=(x,y)=>({x,y,z:0,visibility:.9})
  p[23]=point(.6,.55)
  p[25]=point(.7,.75)
  p[27]=point(.7,.95)
  p[31]=point(.8,.95)
  p[16]=point(.15,.2)
  p[14]=point(.15,.4)
  const {directions:d}=limbs(p,800,400)
  assert.ok(Math.abs(d.left_upper_leg[0]-Math.SQRT1_2)<1e-6)
  assert.ok(Math.abs(d.left_upper_leg[1]+Math.SQRT1_2)<1e-6)
  assert.deepEqual(d.left_lower_leg,[0,-1])
  assert.deepEqual(d.left_foot,[1,0])
  assert.deepEqual(d.right_lower_arm,[0,1])
  p[25].visibility=.2
  p[16].y=.401
  assert.deepEqual(Object.keys(limbs(p,800,400).directions),['left_foot'])
  assert.equal(limbs(undefined,800,400),null)
})

test('optional hip origin uses torso scale, ignores missing hips and bounds displacement',()=>{
  const p=[]
  for (const i of [11,12,23,24]) p[i]={x:i%2?.6:.4,y:i<20?.25:.5,z:0,visibility:.9}
  const {center}=limbs(p,800,400)
  assert.equal(hipOffset(undefined,center),undefined)
  assert.equal(hipOffset(center,undefined),undefined)
  assert.deepEqual(hipOffset(center,center),[0,0])
  assert.deepEqual(hipOffset(center,{x:.625,y:.125}),[1,1])
  assert.deepEqual(hipOffset(center,{x:1,y:.75}),[2,-2])
})

test('allow a small shoulder span for a distant full-body shot with visible hips',()=>{
  const p=[]
  for(const i of [11,12,23,24])p[i]={x:i%2?.53:.47,y:i<20?.32:.59,z:0,visibility:.93}
  assert.ok(shoulders(p,640,480).axis)
  p[23].visibility=0
  assert.equal(shoulders(p,640,480),null)
})
