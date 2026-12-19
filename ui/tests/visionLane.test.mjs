import test from 'node:test'
import assert from 'node:assert/strict'
import { setImmediate as flush } from 'node:timers/promises'
import { VisionLane } from '../src/visionLane.ts'

function setup(t) {
  const workers=[],results=[],requests=[]
  const timers=new Map()
  const spawn=()=>{
    const worker={
      messages:[], terminated:false,
      postMessage(data){this.messages.push(data)},
      send(data){this.onmessage({data})},
      terminate(){this.terminated=true},
    }
    workers.push(worker)
    return worker
  }
  const original=globalThis.window
  globalThis.window={setTimeout(fn,ms){timers.set(fn,ms); return fn}}
  t.after(()=>{if(original)globalThis.window=original; else delete globalThis.window})
  t.mock.method(globalThis,'clearTimeout',key=>timers.delete(key))
  t.mock.method(globalThis,'fetch',async (path,{signal})=>{
    requests.push({path,signal})
    return {ok:true,arrayBuffer:async()=>new ArrayBuffer(4)}
  })
  const lane=new VisionLane({},spawn,'hand_landmarker.task',75,msg=>results.push(msg))
  const update=time=>lane.update({id:time},time,{full:true})
  return {lane,workers,results,requests,timers,update}
}

test('each detector loads once, throttles frames and keeps no queue',async t=>{
  const {lane,workers,results,requests,timers,update}=setup(t)
  update(0)
  update(20)
  await flush()
  assert.equal(workers.length,1)
  assert.equal(requests[0].path,'/mediapipe/hand_landmarker.task')
  const [worker]=workers
  assert.equal(worker.messages[0].model.length,4)
  assert.ok(lane.loading)
  worker.send({ready:true})
  update(40)
  update(120)
  update(200)
  assert.equal(lane.loading,false)
  assert.equal(worker.messages.length,2)
  worker.send({time:40})
  assert.deepEqual(results,[{time:40}])
  assert.equal(worker.messages.length,2)
  update(210)
  worker.send({time:210})
  update(284)
  assert.equal(worker.messages.length,3)
  update(285)
  assert.equal(worker.messages.length,4)
  lane.stop()
  assert.ok(requests[0].signal.aborted && worker.terminated)
  assert.equal(timers.size,0)
})
test('stop during load or inference ignores old results and permits clean restart',async t=>{
  const {lane,workers,results,requests,update}=setup(t)
  update(10)
  lane.stop()
  update(20)
  await flush()
  assert.ok(requests[0].signal.aborted)
  assert.equal(workers[0].messages.length,0)
  workers[1].send({ready:true})
  update(40)
  lane.stop()
  update(45)
  await flush()
  workers[1].send({time:40})
  workers[1].onerror()
  assert.deepEqual(results,[])
  assert.equal(lane.failed,false)
  workers[2].send({ready:true})
  update(50)
  workers[2].send({time:50})
  assert.deepEqual(results,[{time:50}])
})
test('startup and inference failures stay stopped until reset',async t=>{
  const {lane,workers,update,timers}=setup(t)
  for(const failure of ['startup','timeout','error']){
    update(0)
    await flush()
    const worker=workers.at(-1)
    if(failure!=='startup'){
      worker.send({ready:true})
      update(10)
    }
    if(failure==='error')worker.send({error:true})
    else {
      assert.deepEqual([...timers.values()],[failure==='startup'?20000:3000])
      ;[...timers.keys()][0]()
    }
    assert.ok(lane.failed && worker.terminated)
    update(5000)
    assert.equal(workers.at(-1),worker)
    lane.stop()
  }
})
