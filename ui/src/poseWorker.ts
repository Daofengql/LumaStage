import { PoseLandmarker } from '@mediapipe/tasks-vision'
import { shoulders, limbs } from './shoulders'

let tracker:PoseLandmarker
self.onmessage = async ({data})=>{
  try {
    if (data.model) {
      tracker=await PoseLandmarker.createFromOptions(data.wasm,{
        baseOptions:{modelAssetBuffer:data.model}, runningMode:'VIDEO', numPoses:1,
      })
      self.postMessage({ready:true})
    } else {
      const result=tracker.detectForVideo(data.image,data.time)
      const pose=shoulders(result.landmarks[0],data.image.width,data.image.height)
      const body=data.full ? limbs(result.landmarks[0],data.image.width,data.image.height) : null
      self.postMessage({pose,body,time:data.time})
    }
  } catch (err) {
    console.error(err)
    self.postMessage({error:true})
  } finally {
    data.image?.close()
  }
}
