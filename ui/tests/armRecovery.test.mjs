import test from 'node:test'
import assert from 'node:assert/strict'
import { ArmRecovery, bodyInsideFace, faceOffset, previewLines } from '../src/armRecovery.ts'
import { faceReference } from '../src/faceFrame.ts'
import { limbs } from '../src/shoulders.ts'

const near=(a,b)=>assert.ok(Math.abs(a-b)<1e-6,a+' != '+b)
const face={time:1000,x:.5,y:.4,size:.15}
const landmark=(x,y,z=0)=>({x,y,z,visibility:.95})
function hand(x,y,aspect=1,span=.08,side='left',horizontal=false){
  const points=Array.from({length:21},()=>[x,y])
  points[0]=horizontal?[x-span/2,y]:[x,y+span/2/aspect]
  points[9]=horizontal?[x+span/2,y]:[x,y-span/2/aspect]
  return {side,points,pose:{bend:Array(5).fill([0,0,0])}}
}
function body(elbow,wrist) {
  const pts=[]
  pts[11]=landmark(.65,.52)
  pts[12]=landmark(.35,.52)
  if(elbow) pts[13]=landmark(...elbow)
  if(wrist) pts[15]=landmark(...wrist)
  pts[14]=landmark(.21,.65)
  pts[16]=landmark(.10,.57)
  return limbs(pts,640,640)
}
const recover=(r,b,h,t=1000,now=1030,pt=1000)=>r.combine(b,pt,[h],1,now,()=>t)
test('eye corners give a stable reference in portrait and landscape without irises',()=>{
  for(const ratio of [.5,1,2]){
    const p=[]
    for(const i of [33,133,362,263])p[i]=landmark(i<200?.43:.57,.4)
    p[234]=landmark(.44,.4)
    p[454]=landmark(.56,.4+.09/ratio)
    const f=faceReference(p,720,720*ratio,1000)
    near(f.x,.5)
    near(f.y,.4)
    near(f.size,.15)
    const d=faceOffset(f,hand(.56,.4+.045/ratio,ratio),ratio)
    near(d[0],.4)
    near(d[1],-.3)
    near(d[2],.1)
    p[454].z=NaN
    assert.equal(faceReference(p,720,720*ratio,1000),undefined)
  }
  assert.equal(faceReference([],640,480,0),undefined)
})
test('palm across forehead, palm on cheek and fingertip beside chin, but no distant or oversized hand',()=>{
  const brow=hand(.56,.29,1,.10,'right',true)
  assert.ok(faceOffset(face,brow,1))
  const cheek=hand(.575,.43)
  assert.ok(faceOffset(face,cheek,1))
  const chin=hand(.61,.53)
  assert.equal(faceOffset(face,chin,1),undefined)
  chin.points[8]=[.54,.477]
  assert.ok(faceOffset(face,chin,1))
  assert.equal(faceOffset(face,hand(.5,.4,1,.26),1),undefined)
  assert.equal(faceOffset(face,hand(.5,.4,1,.025),1),undefined)
  assert.equal(faceOffset(face,hand(.3,.85),1),undefined)
  const edge=hand(.64,.4)
  assert.equal(faceOffset(face,edge,1),undefined)
  assert.ok(faceOffset(face,edge,1,true))
})
test('both arms hidden, independent face-relative targets survive a short face dropout but never stale capture',()=>{
  const r=new ArmRecovery()
  r.observeFace(face,1010)
  const a=hand(.575,.40),b=hand(.45,.43,1,.07,'right')
  const out=r.combine(null,undefined,[a,b],1,1150,()=>1100)
  assert.deepEqual(out.recovered,{left:'face',right:'face'})
  assert.deepEqual(out.directions,{})
  near(out.hands[0].pose.target.offset[0],.5)
  near(out.hands[1].pose.target.offset[1],-.2)
  assert.equal(a.pose.target,undefined)
  assert.equal(recover(r,null,a,1200,1205).hands[0].pose.target,undefined)
  assert.equal(recover(r,null,a,1000,1400).hands[0].pose.target,undefined)
  r.observeFace({...face,x:.45,time:1090},1130)
  near(r.faceAt(1005).x,.5)
  near(r.faceAt(1100).x,.45)
  r.clear()
  assert.equal(r.faceAt(1090),undefined)
})
test('a reliable chain stays available, outlying wrist only replaces its own arm and remembers the prior elbow',()=>{
  const r=new ArmRecovery()
  r.observeFace(face,1010)
  const a=hand(.575,.40)
  const good=body([.72,.67],a.points[0])
  const live=recover(r,good,a)
  assert.deepEqual(live.directions,good.directions)
  assert.deepEqual(live.recovered,{})
  assert.equal(live.hands[0].pose.target.anchor,'face')
  const bad=body([.74,.68],[.79,.81])
  const missed=recover(r,bad,a,1080,1100,1070)
  assert.equal(missed.recovered.left,'face')
  assert.equal(missed.directions.left_upper_arm,undefined)
  assert.equal(missed.directions.left_lower_arm,undefined)
  assert.deepEqual(missed.hands[0].pose.target.pole,good.directions.left_upper_arm)
  assert.deepEqual(missed.directions.right_lower_arm,good.directions.right_lower_arm)
  assert.ok(bad.directions.left_lower_arm)
  const stale=recover(r,good,a,1000,1220,1210)
  assert.equal(stale.hands[0].pose.target,undefined)
})
test('without a face, use a trustworthy elbow first, then a scaled shoulder target or leave the arm alone',()=>{
  const r=new ArmRecovery(),a=hand(.8,.62)
  const elbow=body([.8,.78])
  const wrist=recover(r,elbow,a)
  assert.equal(wrist.recovered.left,'wrist')
  assert.deepEqual(wrist.directions.left_lower_arm,[0,1])
  assert.deepEqual(wrist.directions.left_upper_arm,elbow.directions.left_upper_arm)
  const s=body()
  const shoulder=recover(r,s,a)
  assert.equal(shoulder.recovered.left,'shoulder')
  near(shoulder.hands[0].pose.target.offset[0],.15/s.armSpan)
  near(shoulder.hands[0].pose.target.offset[1],-.14/s.armSpan)
  assert.equal(recover(r,s,a,1800,1810,1800).hands[0].pose.target.pole,undefined)
  assert.equal(recover(r,s,a,1300,1320,1000).hands[0].pose.target,undefined)
  assert.equal(recover(r,null,a).hands[0].pose.target,undefined)
  assert.equal(recover(r,s,hand(.02,.15)).hands[0].pose.target,undefined)
})
test('spurious shoulders inside the face cannot supply the wrist anchors',()=>{
  const b=body()
  assert.equal(bodyInsideFace(b,face,1),false)
  b.arms.left.shoulder=[.57,.40]
  b.arms.right.shoulder=[.44,.44]
  assert.equal(bodyInsideFace(b,face,1),true)
  assert.equal(bodyInsideFace(b,undefined,1),false)
})
test('a plausible head from pose can bridge missing face landmarks but cannot replace a matched face',()=>{
  const points=[]
  points[2]=landmark(.535,.31)
  points[5]=landmark(.465,.31)
  points[7]=landmark(.575,.34)
  points[8]=landmark(.425,.34)
  points[11]=landmark(.69,.52)
  points[12]=landmark(.31,.52)
  const r=new ArmRecovery(),a=hand(.57,.32)
  const b=limbs(points,640,640)
  r.observeBody(b,1000)
  near(r.faceAt(1000).size,.152)
  assert.equal(recover(r,b,a).recovered.left,'face')
  assert.equal(r.faceAt(1140),undefined)
  r.observeFace({...face,time:965},1030)
  near(r.faceAt(1000).y,face.y)
  r.clear()
  assert.equal(r.faceAt(1000),undefined)
  for(const [i,patch] of [[7,{visibility:.2}],[5,{x:.53}],[12,{x:.57}],[2,{y:.98}],[11,{y:NaN}]]){
    const changed=points.slice()
    changed[i]={...changed[i],...patch}
    assert.equal(limbs(changed,640,640)?.head,undefined)
  }
})
test('preview removes rejected segments and connects a trusted elbow to the actual wrist',()=>{
  const r=new ArmRecovery(),a=hand(.8,.62)
  const b=body([.8,.78],[.99,.98])
  const fixed=recover(r,b,a)
  const shown=previewLines(b,fixed.hands,fixed.recovered)
  assert.equal(fixed.recovered.left,'wrist')
  assert.deepEqual(shown.at(-1),[b.arms.left.elbow,a.points[0]])
  assert.ok(shown.some(line=>line[2]==='right_lower_arm'))
  r.observeFace(face,1015)
  const nearFace=recover(r,b,hand(.565,.43))
  const lines=previewLines(b,nearFace.hands,nearFace.recovered)
  assert.equal(nearFace.recovered.left,'face')
  assert.deepEqual(lines.map(l=>l[2]),['right_upper_arm','right_lower_arm'])
  assert.equal(previewLines(b,[],{}),b.lines)
  assert.equal(b.lines.length,4)
})
