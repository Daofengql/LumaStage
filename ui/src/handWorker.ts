import { HandLandmarker } from '@mediapipe/tasks-vision'
import { detectHands } from './hands'
import type { HandRegion } from './shoulders'

let tracker:HandLandmarker
let canvas:OffscreenCanvas|undefined
const tile=192
function zoom(image:ImageBitmap,regions:HandRegion[]) {
  if(!canvas || canvas.width!==tile*regions.length) {
    canvas=new OffscreenCanvas(tile*regions.length,tile)
  }
  const ctx=canvas.getContext('2d',{alpha:false})
  if(!ctx) return
  ctx.fillStyle='#000'
  ctx.fillRect(0,0,canvas.width,canvas.height)
  regions.forEach(({x,y,size},i)=>ctx.drawImage(image,x,y,size,size,tile*i,0,tile,tile))
  return canvas
}

self.onmessage=async ({data})=>{
  try {
    if(data.model) {
      tracker=await HandLandmarker.createFromOptions(data.wasm,{
        baseOptions:{modelAssetBuffer:data.model}, runningMode:'VIDEO', numHands:2,
        minHandDetectionConfidence:.5, minHandPresenceConfidence:.55, minTrackingConfidence:.5,
      })
      self.postMessage({ready:true})
    } else {
      const {image,time,regions}=data
      const cropped=regions?.length ? zoom(image,regions) : undefined
      const result=tracker.detectForVideo(cropped??image,time)
      const hands=detectHands(result,image.width,image.height,cropped ? regions : undefined)
      self.postMessage({hands,time,aspect:image.height/image.width})
    }
  } catch (err) {
    console.error(err)
    self.postMessage({error:true})
  } finally {
    data.image?.close()
  }
}
