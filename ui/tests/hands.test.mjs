import test from 'node:test'
import assert from 'node:assert/strict'
import { detectHands, assignHands, bodyInsideHand, connections, HandHistory, palmFacing } from '../src/hands.ts'
import { limbs, handRegions } from '../src/shoulders.ts'

const near=(a,b)=>assert.ok(Math.abs(a-b)<1e-5, a+' != '+b)
const hand=(curl=[],fan=0)=>{
  // A flat palm with the thumb on the index side. Angles are independent
  // of image scale and camera orientation.
  const pts=[{x:0,y:0,z:0}]
  for(let i=0;i<5;i++){
    let x=(2-i)*14,y=i ? -55 : -21,z=0
    pts.push({x,y,z})
    let a=0
    const spread=i===0 ? 1.1 : i===1 ? fan : 0
    for(let j=0;j<3;j++){
      a+=curl[i]?.[j]??0
      x+=14*Math.cos(a)*Math.sin(spread)
      y-=14*Math.cos(a)*Math.cos(spread)
      z-=14*Math.sin(a)
      pts.push({x,y,z})
    }
  }
  return pts
}
const sample=(p=hand(),opts={})=>{
  const {width=640,height=480,world=p,x=.5,y=.5,side='Left',score=.9,mirror=false}=opts
  return detectHands({
    landmarks:[p.map(v=>({x:x+(mirror?-v.x:v.x)/width,y:y+v.y/height,z:v.z/width}))],
    worldLandmarks:[world],handedness:[[{categoryName:side,score}]]
  },width,height)[0]
}
test('a hand exposes all 21 points with each finger connected to the palm',()=>{
  const h=sample()
  assert.equal(h.points.length,21)
  assert.deepEqual([...new Set(connections.flat())].sort((a,b)=>a-b),h.points.map((_,i)=>i))
  assert.deepEqual(h.pose.direction,[0,1])
  h.pose.bend.flat().forEach(v=>near(v,0))
  h.pose.spread.forEach(v=>near(v,0))
})
test('bending one finger or making a fist preserves each of the three angles',()=>{
  const curl=[.9,1.4,1.2]
  const pointing=sample(hand([curl,[],curl,curl,curl])).pose
  pointing.bend[1].forEach(v=>near(v,0))
  for(const finger of [2,3,4]) pointing.bend[finger].forEach((v,j)=>near(v,curl[j]-.06))
  const fist=sample(hand(new Array(5).fill(curl))).pose
  assert.ok(fist.bend.every(([_,b,c])=>b>1.25 && c>1.1))
  near(fist.bend[1][0],.84)
})
test('aspect, missing world points and image mirroring preserve flexion and finger spread',()=>{
  const tilted=hand([[],[.35,.7,.1]],.3).map(({x,y,z})=>({
    x:(x-y)*Math.SQRT1_2,y:(x+y)*Math.SQRT1_2,z
  }))
  for(const [width,height] of [[1280,360],[320,640],[700,700]]){
    for(const mirror of [false,true]){
      const pose=sample(tilted,{width,height,mirror,world:[]}).pose
      near(pose.direction[0],mirror?-Math.SQRT1_2:Math.SQRT1_2)
      near(pose.direction[1],Math.SQRT1_2)
      near(pose.bend[1][0],.29)
      near(pose.bend[1][1],.64)
      near(pose.spread[1],.3)
    }
  }
})
test('edge-on palms omit ambiguous direction without losing measurable fingers',()=>{
  const p=hand().map(({x,y,z})=>({x,y:z,z:y}))
  const pose=sample(p).pose
  assert.equal(pose.direction,undefined)
  assert.ok(pose.bend.flat().every(Number.isFinite))
})
test('turning a palm through a half turn does not change finger curl or invert the other side',()=>{
  for(const side of ['Right','Left']){
    for(let step=0;step<=16;step++){
      const theta=step*Math.PI/16
      const cs=Math.cos(theta),sn=Math.sin(theta)
      const rotated=hand([[],[.3,1,.4]]).map(({x,y,z})=>{
        x*=side==='Left'?-1:1
        // Positive rotation about stage Y. Detector coordinates have +Z away.
        return {x:x*cs-z*sn,y,z:z*cs+x*sn}
      })
      const c=sample(rotated,{side})
      const [h]=assignHands([c],{},.75)
      near(Math.hypot(...h.pose.palm),1)
      near(palmFacing(h.pose.palm),cs)
      near(h.pose.bend[1][1],.94)
      const [x,y,z,w]=h.pose.palm
      near(2*(x*z+y*w),sn)
      near(1-2*(x*x+z*z),1)
      const [again]=assignHands([c],{},.75)
      assert.deepEqual(again.pose.palm,h.pose.palm)
    }
  }
})
test('a confident label by the head can overcome an occluded, distant wrist',()=>{
  const c=sample()
  const wrist={left:[.05,.95]}
  assert.equal(assignHands([c],wrist,.75,()=>false).length,0)
  assert.equal(assignHands([c],wrist,.75,()=>true)[0].side,'left')
  assert.equal(assignHands([{...c,score:.67}],wrist,.75,()=>true).length,0)
})
test('tiny or nearly collinear palm widths omit twist and retain measured direction',()=>{
  const pts=hand()
  pts[17].x=pts[5].x-1
  const h=sample(pts)
  assert.deepEqual(h.pose.direction,[0,1])
  assert.equal(h.pose.palm,undefined)
  assert.equal(palmFacing(h.pose.palm),undefined)
})
test('incomplete, tiny, nonfinite or degenerate landmark sets are ignored',()=>{
  assert.equal(sample(hand().slice(0,20)),undefined)
  assert.equal(sample(hand(),{width:Infinity}),undefined)
  assert.equal(sample(hand(),{y:.04}),undefined)
  assert.equal(sample(hand().map(({x,y,z})=>({x:x*.02,y:y*.02,z}))),undefined)
  for(const edit of [
    p=>{p[8].z=NaN},p=>{p[5]=p[17]},p=>{p[8]=p[7]},p=>{p[0]=p[9]},
  ]){
    const p=hand()
    edit(p)
    assert.equal(sample(p),undefined)
  }
})
test('pose wrists anchor crossed hands even with swapped labels and changing detection order',()=>{
  const left=sample(hand(),{x:.21,side:'Right'})
  const right=sample(hand(),{x:.82,side:'Left'})
  const pose=[]
  pose[15]={x:.22,y:.5,z:0,visibility:.91}
  pose[16]={x:.81,y:.5,z:0,visibility:.85}
  const {wrists}=limbs(pose,640,480)
  for(const list of [[left,right],[right,left]]){
    const [l,r]=assignHands(list,wrists,.75)
    assert.equal(l.side,'left')
    assert.equal(l.points,left.points)
    assert.equal(r.side,'right')
    assert.equal(r.points,right.points)
  }
  pose[15].visibility=.1
  assert.equal(limbs(pose,640,480).wrists.left,undefined)
})
test('use reliable labels without pose anchors, reject distant detections and never duplicate a hand',()=>{
  const good=sample(),weak=sample(hand(),{score:.5})
  assert.deepEqual(assignHands([good,weak],{},.75).map(h=>h.side),['left'])
  assert.deepEqual(assignHands([weak],{},.75),[])
  assert.deepEqual(assignHands([good],{left:[.02,.1]},.75),[])
  assert.deepEqual(assignHands([weak],{right:[.5,.52]},.75).map(h=>h.side),['right'])
  assert.equal(assignHands([good],{left:[.52,.5],right:[.54,.5]},.75).length,1)
})
test('a hand close-up can contain a false body but not a real forearm extending outside the palm',()=>{
  const h=sample()
  const body={lines:[[h.points[3],h.points[5]],[h.points[5],h.points[14]]],wrists:{left:h.points[9]}}
  assert.equal(bodyInsideHand(body,[h]),true)
  assert.equal(bodyInsideHand(body,[sample(hand(),{x:.8}),h]),true)
  assert.equal(bodyInsideHand(body,[]),false)
  assert.equal(bodyInsideHand(body,[sample(hand(),{x:.2})]),false)
  assert.equal(bodyInsideHand({...body,wrists:{right:[.8,.4]}},[h]),false)
  body.lines.push([h.points[0],[.54,.8]])
  assert.equal(bodyInsideHand(body,[h]),false)
})
test('independent loss grace starts on receipt and cannot revive a stale sample',()=>{
  const history=new HandHistory()
  const [l,r]=assignHands([sample(),sample(hand(),{side:'Right'})],{},.75)
  history.update([l,r],0,30)
  history.update([r],120,140)
  assert.deepEqual(history.sample(235),[l,r])
  assert.deepEqual(history.sample(255),[r])
  assert.deepEqual(history.sample(360),[])
  history.update([l],450,760)
  assert.deepEqual(history.sample(930),[l])
  assert.deepEqual(history.sample(1100),[])
  history.update([l],1100,1900)
  assert.deepEqual(history.sample(1900),[])
  history.update([r],1950,1970)
  history.clear()
  assert.deepEqual(history.sample(1980),[])
})

test('nearby wrists share a square, distant hands use separate squares, close-ups use the full frame',()=>{
  const [nearby]=handRegions([.5,.4],[.55,.5],120,640,480)
  near(nearby.x+nearby.size/2,.525*640)
  near(nearby.y+nearby.size/2,.45*480)
  assert.equal(handRegions([.3,.5],[.7,.5],110,640,480).length,2)
  assert.equal(handRegions([.2,.5],[.8,.5],300,640,480),undefined)
  const points=[]
  for(const i of [11,12,15,16,23,24]) points[i]={x:i%2?.7:.3,y:i<13?.25:.5,z:0,visibility:.9}
  assert.equal(limbs(points,640,480).handRegions.length,2)
  points[15].visibility=.1
  assert.equal(limbs(points,640,480).handRegions,undefined)
  points[15].visibility=.9
  points[23].visibility=.1
  assert.equal(limbs(points,640,480).handRegions,undefined)
})

test('crop coordinates and depth convert back to camera pixels for preview, matching and angles',()=>{
  const width=1280,height=720
  const points=hand([[],[.55,.65,.25]],.23)
  for(const wrists of [[[.5,.45],[.52,.5]],[[.2,.55],[.8,.65]],[[.85,.5],[.15,.45]]]){
    const regions=handRegions(...wrists,210,width,height)
    const landmarks=wrists.map(([x,y],index)=>{
      const tile=regions.length===1?0:index
      const box=regions[tile]
      return points.map(p=>({
        x:((x*width+p.x-box.x)/box.size+tile)/regions.length,
        y:(y*height+p.y-box.y)/box.size,
        z:p.z/(regions.length*box.size)
      }))
    })
    const result={landmarks,worldLandmarks:[],handedness:[]}
    const detections=detectHands(result,width,height,regions)
    assert.equal(detections.length,2)
    for(let i=0;i<2;i++){
      const [x,y]=wrists[i]
      const expected=sample(points,{width,height,x,y,world:[]})
      const actual=detections[i]
      actual.points.flat().forEach((v,j)=>near(v,expected.points.flat()[j]))
      actual.pose.bend.flat().forEach((v,j)=>near(v,expected.pose.bend.flat()[j]))
      actual.pose.spread.forEach((v,j)=>near(v,expected.pose.spread[j]))
    }
    if(regions.length===2) {
      // Never connect fingers across a tile seam.
      result.landmarks[0][8].x=.62
      assert.equal(detectHands(result,width,height,regions).length,1)
    }
  }
})
