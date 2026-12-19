import test from 'node:test'
import assert from 'node:assert/strict'
import { CameraFilter, NeutralSample, freshProfile, mapValue, parseProfile, rigFrame } from '../src/faceTuning.ts'

test('expression thresholds and neutral offset', () => {
  const p = freshProfile()
  Object.assign(p.tuning.eye_blink_l, {min:.22, max:.78})
  const blink = n => mapValue('eye_blink_l', n, p)
  assert.equal(blink(.1), 0)
  assert.ok(Math.abs(blink(.50)-.5)<1e-6)
  assert.equal(blink(.9), 1)
  p.neutral.eye_blink_l=.35
  assert.equal(blink(.35), 0)
  p.tuning.eye_blink_l.invert=true
  assert.equal(blink(.35), 1)
  p.tuning.eye_blink_l.enabled=false
  assert.equal(blink(.35), 0)
})

test('signed bounds, dead zone, gain, inversion and clamping', () => {
  const p = freshProfile()
  p.neutral.gaze_x=.2
  Object.assign(p.tuning.gaze_x, {min:-.3,max:.6,dead:.1,gain:2,invert:true})
  assert.equal(Math.abs(mapValue('gaze_x', .24, p)),0)
  assert.equal(mapValue('gaze_x', -.1, p),1)
  assert.equal(mapValue('gaze_x', .8, p),-1)
})

test('per-channel smoothing and side sync preserve combined rig output', () => {
  const filter = new CameraFilter()
  const p = freshProfile()
  p.tuning.smile.smooth=100
  p.syncBrows=p.syncEyes=true
  filter.process(p.neutral,p,0)
  const out=filter.process({...p.neutral,smile:1,jaw_open:1,brow_up_l:.7,eye_blink_l:1},p,100)
  assert.ok(Math.abs(out.smile-(1-Math.exp(-1)))<1e-6)
  assert.equal(out.jaw_open,1)
  assert.equal(out.eye_blink_r,1)
  assert.equal(rigFrame(out).brow_up,.7)
  assert.deepEqual(rigFrame(out).brow_sides,[.7,.7,0,0])
})

test('one second of consecutive frames is required', () => {
  const sample=new NeutralSample()
  const raw=freshProfile().neutral
  for(let i=0;i<10;i++) assert.equal(sample.add({...raw,yaw:i/10},i*100),undefined)
  assert.equal(sample.add({...raw,yaw:1},1000).yaw,.5)
  assert.throws(()=>sample.add(raw,2000))
})

test('reject corrupt saved ranges', () => {
  const p=freshProfile()
  assert.deepEqual(parseProfile(JSON.stringify(p)),p)
  p.tuning.yaw.min=0
  assert.throws(()=>parseProfile(JSON.stringify(p)))
})

test('upgrade legacy camera profiles without changing expression tuning',()=>{
  const profile=freshProfile()
  profile.tuning.smile.gain=2
  const old=structuredClone(profile)
  for(const key of ['body_roll','body_yaw']){
    delete old.tuning[key]
    delete old.neutral[key]
  }
  assert.deepEqual(parseProfile(JSON.stringify(old)),profile)
  old.neutral.body_roll=1
  assert.throws(()=>parseProfile(JSON.stringify(old)))
})

test('center only valid shoulders, keep previous zero if too few visible frames',()=>{
  const previous={...freshProfile().neutral,body_roll:.18}
  for(const n of [0,3,8,11]){
    const sample=new NeutralSample()
    let result
    for(let i=0;i<=10;i++){
      result=sample.add({...previous,yaw:.3,body_roll:i<n?-.2:0},100*i,i<n,previous)
    }
    assert.ok(Math.abs(result.yaw-.3)<1e-6)
    assert.ok(Math.abs(result.body_roll-(n>=6?-.2:.18))<1e-6)
  }
})
